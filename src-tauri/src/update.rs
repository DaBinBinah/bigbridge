//! 在线更新。查、下载、验证签名和安装都用 Tauri 官方的 updater，这里只管什么时候做、做到哪一步了。
//!
//! 查更新只请求一个固定网址，不带 Key、平台和使用数据。自动查只会让“更新”按钮出现；
//! 下载和安装都要用户点。

use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Error, Update, UpdaterBuilder, UpdaterExt};
use tokio_util::sync::CancellationToken;

use crate::app::App;
use crate::error::{msg, AppError, AppResult};
use crate::store::{config, now_ms};

/// 重新打开前，最多等正在进行的请求这么久
pub const WAIT: Duration = Duration::from_secs(30);
const FIRST_CHECK: Duration = Duration::from_secs(10);
const EVERY_MS: i64 = 24 * 3600 * 1000;
/// 刚更新完的第一次打开要显示窗口，哪怕上次是开机时悄悄启动的
const JUST_UPDATED: &str = "justUpdated";

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// 有新版本，等用户点
    Found,
    Downloading,
    /// 下好了，也验证过签名，等用户点“重新打开”
    Ready,
    Installing,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    version: String,
    notes: String,
    /// 一共多少字节；不知道就是空的
    size: Option<u64>,
    got: u64,
    phase: Phase,
    /// 没成功的原因代号，文字在界面里
    reason: &'static str,
}

pub struct Job {
    pub view: View,
    update: Update,
    package: Vec<u8>,
    stop: CancellationToken,
}

/// 按设置准备好查更新的工具：网络代理和别的请求一样，连不上不会一直等。
pub fn builder<R: Runtime>(app: &AppHandle<R>) -> AppResult<UpdaterBuilder> {
    let b = app.updater_builder().configure_client(|c| c.connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30)));
    let s = app.state::<App>().settings()?;
    match s.proxy_url.parse() {
        Ok(url) if s.proxy_enabled => Ok(b.proxy(url)),
        _ => Ok(b),
    }
}

/// 启动 10 秒后查一次，之后每 24 小时一次。查不到只写日志，不打扰用户。
pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        let mut last = None;
        loop {
            if due(last, now_ms()) {
                last = Some(now_ms());
                let r = match builder(&app) {
                    Ok(b) => app.state::<App>().check_update(b).await,
                    Err(e) => Err(e),
                };
                match r {
                    Ok(true) => tracing::info!("有新版本"),
                    Ok(false) => tracing::info!("已经是最新版"),
                    Err(e) => tracing::warn!("{e}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

/// 按钟表时间算，电脑睡着的时间也算进去。
fn due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|t| (now - t).abs() >= EVERY_MS)
}

/// 是不是更新后第一次打开。看过就清掉。
pub fn just_updated(app: &App) -> bool {
    let take = || -> AppResult<bool> {
        let c = app.st.pool.get()?;
        let yes = config::get_value(&c, JUST_UPDATED)?.as_deref() == Some("1");
        if yes {
            config::set_value(&c, JUST_UPDATED, "")?;
        }
        Ok(yes)
    };
    take().unwrap_or(false)
}

fn reason(e: &Error) -> &'static str {
    match e {
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion => "signature",
        Error::Reqwest(_) | Error::Network(_) => "network",
        Error::Io(_) | Error::TempDirNotOnSameMountPoint | Error::TempDirNotFound | Error::FailedToDetermineExtractPath => "disk",
        _ => "other",
    }
}

impl App {
    fn job<T>(&self, f: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.update.lock().unwrap().as_mut().map(f)
    }

    /// 查一次。返回有没有新版本。
    pub async fn check_update(&self, b: UpdaterBuilder) -> AppResult<bool> {
        let busy = |p| matches!(p, Phase::Downloading | Phase::Ready | Phase::Installing);
        if self.job(|j| busy(j.view.phase)) == Some(true) {
            return Ok(true);
        }
        let found = async { b.build()?.check().await }.await;
        let found = match found {
            Ok(u) => u,
            // 有新版本，但这次没有给这个系统打包
            Err(Error::TargetNotFound(_) | Error::TargetsNotFound(_)) => None,
            Err(e) => return msg(format!("查更新没成功：{e}")),
        };
        let yes = found.is_some();
        {
            let mut now = self.update.lock().unwrap();
            // 查的时候用户已经点了下载，就不动它
            if now.as_ref().is_some_and(|j| busy(j.view.phase)) {
                return Ok(true);
            }
            *now = found.map(new_job);
        }
        self.st.changed();
        Ok(yes)
    }

    /// 下载并验证签名。做到哪一步、为什么没成功，都写在 `update` 里。
    pub async fn download_update(&self) {
        let start = self.job(|j| {
            if !matches!(j.view.phase, Phase::Found | Phase::Failed) {
                return None;
            }
            (j.view.phase, j.view.got, j.view.reason) = (Phase::Downloading, 0, "");
            j.stop = CancellationToken::new();
            Some((j.update.clone(), j.stop.clone()))
        });
        let Some(Some((update, stop))) = start else { return };
        self.st.changed();
        let mut told = Instant::now();
        let on_chunk = |n: usize, total: Option<u64>| {
            self.job(|j| {
                j.view.got += n as u64;
                j.view.size = total.or(j.view.size);
            });
            if told.elapsed() > Duration::from_millis(200) {
                told = Instant::now();
                self.st.changed();
            }
        };
        let done = tokio::select! {
            biased;
            _ = stop.cancelled() => None,
            r = update.download(on_chunk, || {}) => Some(r),
        };
        self.job(|j| match done {
            None => (j.view.phase, j.view.got) = (Phase::Found, 0),
            Some(Ok(package)) => (j.view.phase, j.package) = (Phase::Ready, package),
            Some(Err(e)) => {
                tracing::warn!("新版本没有下载成功：{e}");
                (j.view.phase, j.view.reason) = (Phase::Failed, reason(&e));
            }
        });
        self.st.changed();
    }

    pub fn cancel_update(&self) {
        self.job(|j| j.stop.cancel());
    }

    /// 不再接新请求，等正在进行的结束，再安装。装好了返回 true，接着就该重新打开。
    /// Windows 上安装程序一启动，软件就会自己退出，不会返回。
    pub async fn install_update(&self, wait: Duration) -> bool {
        let start = self.job(|j| {
            (j.view.phase == Phase::Ready).then(|| {
                j.view.phase = Phase::Installing;
                (j.update.clone(), std::mem::take(&mut j.package))
            })
        });
        let Some(Some((update, package))) = start else { return false };
        // 等请求结束可能要一会儿，先让小窗变成“正在重新打开”
        self.st.changed();
        let was_running = self.status().running;
        self.finish(wait).await;
        self.mark(true);
        let r = tokio::task::spawn_blocking(move || update.install(package)).await;
        let why = match r {
            Ok(Ok(())) => return true,
            Ok(Err(e)) => {
                tracing::warn!("新版本没有装上：{e}");
                reason(&e)
            }
            Err(e) => {
                tracing::error!("安装时出错：{e}");
                "other"
            }
        };
        // 没装上：旧版接着用
        self.mark(false);
        self.job(|j| (j.view.phase, j.view.reason) = (Phase::Failed, why));
        if was_running {
            if let Err(e) = self.start().await {
                tracing::warn!("{e}");
            }
        }
        self.st.changed();
        false
    }

    fn mark(&self, on: bool) {
        let save = self.st.pool.get().map_err(AppError::from).and_then(|c| config::set_value(&c, JUST_UPDATED, if on { "1" } else { "" }));
        if let Err(e) = save {
            tracing::warn!("{e}");
        }
    }
}

fn new_job(update: Update) -> Job {
    // 大小是我们自己加在版本文件里的，和网址、签名放在一起
    let mine = update.raw_json["platforms"].as_object().and_then(|all| all.values().find(|p| p["signature"] == update.signature.as_str()));
    let view = View {
        version: update.version.clone(),
        notes: update.body.clone().unwrap_or_default(),
        size: mine.and_then(|p| p["size"].as_u64()).filter(|n| *n > 0),
        got: 0,
        phase: Phase::Found,
        reason: "",
    };
    Job { view, update, package: vec![], stop: CancellationToken::new() }
}

#[cfg(test)]
mod tests;
