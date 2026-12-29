//! 软件运行时的状态：本地服务的开关，以及界面需要的全部数据。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::AppResult;
use crate::proxy::forward::ProxyState;
use crate::proxy::server::{start_proxy, ProxyHandle};
use crate::proxy::stop::Stop;
use crate::secret::mask;
use crate::store::config::{self, Settings, SettingsPatch};
use crate::store::records::{self, TodayCounts};
use crate::store::tokens::{self, Totals};
use crate::store::{choice, keys, model_list, now_ms, platforms};

pub struct App {
    pub st: Arc<ProxyState>,
    server: tokio::sync::Mutex<Option<ProxyHandle>>,
    status: Mutex<Status>,
    /// 新版本：没有、等用户点、正在下载、下好了
    pub update: Mutex<Option<crate::update::Job>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub running: bool,
    /// 没启动成功的原因，如端口被占用
    pub error: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyView {
    id: i64,
    label: String,
    masked: String,
    enabled: bool,
    status: String,
    reason: String,
    cooldown_until: Option<i64>,
    last_error: String,
    last_used_at: Option<i64>,
    expiry: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformView {
    #[serde(flatten)]
    platform: platforms::Platform,
    models: Vec<model_list::ModelView>,
    /// 平台自己给出过列表
    listed: bool,
    /// 平台出错正在休息，到这个时间恢复
    rest_until: Option<i64>,
    keys: Vec<KeyView>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Current {
    pub platform: String,
    pub key_label: String,
    key_id: i64,
}

/// 界面需要的全部数据。里面没有任何完整 Key。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    platforms: Vec<PlatformView>,
    status: Status,
    current: Option<Current>,
    /// 单独用时选中的平台或 Key
    only: Option<choice::Only>,
    /// 单独用的那个不能用了，已经停下
    stopped: Option<Stop>,
    /// 软件自己改了用法，主页要提示一次
    notice: Option<choice::Notice>,
    settings: Settings,
    today: TodayCounts,
    tokens: Totals,
    /// 有没有别的软件用大桥成功过
    connected: bool,
    address: String,
    local_key: String,
    version: &'static str,
    update: Option<crate::update::View>,
}

impl App {
    pub fn new(st: Arc<ProxyState>) -> Self {
        Self { st, server: Default::default(), status: Default::default(), update: Default::default() }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    fn set_status(&self, running: bool, error: String) {
        *self.status.lock().unwrap() = Status { running, error };
        self.st.changed();
    }
    pub fn settings(&self) -> AppResult<Settings> {
        config::settings(&*self.st.pool.get()?)
    }
    pub fn address(&self) -> AppResult<String> {
        Ok(format!("http://127.0.0.1:{}/v1", self.settings()?.port))
    }

    pub async fn start(&self) -> AppResult<()> {
        let mut server = self.server.lock().await;
        if server.is_some() {
            return Ok(());
        }
        let port = self.settings()?.port;
        match start_proxy(self.st.clone(), port).await {
            Ok(h) => {
                *server = Some(h);
                self.set_status(true, String::new());
                Ok(())
            }
            Err(e) => {
                self.set_status(false, e.to_string());
                Err(e)
            }
        }
    }

    pub async fn stop(&self) {
        let mut server = self.server.lock().await;
        if let Some(h) = server.take() {
            h.stop().await;
        }
        self.set_status(false, String::new());
    }

    /// 不再接新请求，等正在进行的说完（最多等这么久）再停。
    pub async fn finish(&self, wait: Duration) {
        let mut server = self.server.lock().await;
        if let Some(h) = server.take() {
            if !h.finish(wait).await {
                tracing::warn!("等了 {} 秒还有请求没结束，先停掉了", wait.as_secs());
            }
        }
        self.set_status(false, String::new());
    }

    /// 保存设置。换端口时先确认新端口能用，不行就什么都不改。
    pub async fn save_settings(&self, p: SettingsPatch) -> AppResult<()> {
        let mut server = self.server.lock().await;
        let old = self.settings()?;
        let new_port = p.port.filter(|n| *n != old.port);
        // 正在运行，或上次是因为端口打不开才没启动：换端口后直接启动
        let wants_run = server.is_some() || !self.status().error.is_empty();
        let next = match new_port {
            Some(n) if n >= 1024 && wants_run => Some(start_proxy(self.st.clone(), n).await?),
            _ => None,
        };
        let saved = config::save_settings(&*self.st.pool.get()?, &p);
        let new = match saved {
            Ok(s) => s,
            Err(e) => {
                if let Some(h) = next {
                    h.retire();
                }
                return Err(e);
            }
        };
        if (new.proxy_enabled, &new.proxy_url) != (old.proxy_enabled, &old.proxy_url) {
            self.st.set_client(crate::proxy::forward::build_client(&new)?);
        }
        if let Some(h) = next {
            if let Some(old) = server.replace(h) {
                old.retire();
            }
            self.set_status(true, String::new());
        }
        self.st.changed();
        Ok(())
    }

    pub fn current(&self) -> Option<Current> {
        let x = self.st.current().ok().flatten()?;
        Some(Current { platform: x.platform.name, key_label: x.key.label, key_id: x.key.id })
    }

    /// 正在用谁、停了没有。休息到点后会自己变。
    pub fn glance(&self) -> (Option<Current>, Option<Stop>) {
        (self.current(), self.st.stopped().ok().flatten())
    }

    pub fn snapshot(&self) -> AppResult<Snapshot> {
        let (current, stopped) = self.glance();
        let c = self.st.pool.get()?;
        let mut all = keys::list_all(&c)?;
        let platforms = platforms::list(&c)?
            .into_iter()
            .map(|platform| {
                let rest = self.st.breakers.remaining(platform.id, Instant::now()).as_millis() as i64;
                let (mine, others) = std::mem::take(&mut all).into_iter().partition(|k| k.platform_id == platform.id);
                all = others;
                let mine: Vec<keys::PlatformKey> = mine;
                PlatformView {
                    models: platform.model_views(),
                    listed: !platform.listed.is_empty(),
                    rest_until: (rest > 0).then(|| now_ms() + rest),
                    platform,
                    keys: mine.into_iter().map(key_view).collect(),
                }
            })
            .collect();
        let settings = config::settings(&c)?;
        Ok(Snapshot {
            platforms,
            status: self.status(),
            current,
            only: choice::only(&c)?,
            stopped,
            notice: choice::notice(&c)?,
            today: records::today(&c)?,
            tokens: tokens::totals(&c)?,
            connected: config::get_value(&c, config::CONNECTED)?.is_some(),
            address: format!("http://127.0.0.1:{}/v1", settings.port),
            local_key: mask(&config::local_key(&c)?),
            settings,
            version: env!("CARGO_PKG_VERSION"),
            update: self.update.lock().unwrap().as_ref().map(|j| j.view.clone()),
        })
    }
}

fn key_view(k: keys::PlatformKey) -> KeyView {
    KeyView {
        id: k.id,
        label: k.label,
        masked: mask(&k.api_key),
        enabled: k.enabled,
        status: k.status,
        reason: k.status_reason,
        cooldown_until: k.cooldown_until,
        last_error: k.last_error,
        last_used_at: k.last_used_at,
        expiry: k.expiry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_pool;

    fn app() -> (tempfile::TempDir, App) {
        let (d, pool) = test_pool();
        (d, App::new(Arc::new(ProxyState::new(pool, Arc::new(|| {})).unwrap())))
    }
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }
    fn port(n: u16) -> SettingsPatch {
        SettingsPatch { port: Some(n), ..Default::default() }
    }
    async fn healthy(n: u16) -> bool {
        reqwest::Client::builder().no_proxy().build().unwrap().get(format!("http://127.0.0.1:{n}/health")).send().await.is_ok()
    }

    #[tokio::test]
    async fn busy_port_is_reported_and_changing_port_recovers() {
        let (_d, app) = app();
        let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let busy_port = busy.local_addr().unwrap().port();
        app.save_settings(port(busy_port)).await.unwrap();
        assert!(app.start().await.is_err());
        assert!(!app.status().running && app.status().error.contains("占用"));
        // 换一个能用的端口就自动启动
        let good = free_port();
        app.save_settings(port(good)).await.unwrap();
        assert!(app.status().running && app.status().error.is_empty());
        assert!(healthy(good).await);
        // 运行中想换到被占用的端口：不改，原来的继续用
        assert!(app.save_settings(port(busy_port)).await.is_err());
        assert_eq!(app.settings().unwrap().port, good);
        assert!(healthy(good).await);
        app.stop().await;
        assert!(!app.status().running && !healthy(good).await);
        // 用户自己暂停后换端口，不会偷偷启动
        app.save_settings(port(free_port())).await.unwrap();
        assert!(!app.status().running);
    }

    #[tokio::test]
    async fn snapshot_has_no_full_key() {
        let (_d, app) = app();
        let local = {
            let mut c = app.st.pool.get().unwrap();
            let id = platforms::create(
                &c,
                &platforms::NewPlatform { name: "甲".into(), api_url: "https://a.com/v1".into(), model: "m".into(), ..Default::default() },
            )
            .unwrap();
            keys::add_many(&mut c, id, "sk-abcdefghijklmnop9f2c", "zh").unwrap();
            config::local_key(&c).unwrap()
        };
        let s = serde_json::to_value(app.snapshot().unwrap()).unwrap();
        let text = s.to_string();
        assert!(!text.contains("sk-abcdefghijklmnop9f2c") && !text.contains(&local));
        assert_eq!(s["platforms"][0]["keys"][0]["masked"], "sk-a…9f2c");
        assert_eq!(s["platforms"][0]["apiUrl"], "https://a.com/v1");
        assert_eq!(s["platforms"][0]["models"], serde_json::json!([{ "name": "m", "manual": true, "untested": false }]));
        assert_eq!((&s["platforms"][0]["listed"], &s["platforms"][0]["modelNote"]), (&serde_json::json!(false), &serde_json::Value::Null));
        assert_eq!(s["current"]["keyLabel"], "主号");
        assert_eq!(s["address"], "http://127.0.0.1:8866/v1");
        // “单独用”的写法和界面约定一致
        assert!(s["only"].is_null() && s["stopped"].is_null() && s["notice"].is_null());
        app.st.set_strategy("one").unwrap();
        let (p, k) = (s["platforms"][0]["id"].clone(), s["platforms"][0]["keys"][0]["id"].clone());
        let look = || serde_json::to_value(app.snapshot().unwrap()).unwrap();
        assert_eq!((&look()["settings"]["strategy"], &look()["only"]), (&serde_json::json!("one"), &serde_json::json!({ "platform": p })));
        app.st.choose(serde_json::from_value(serde_json::json!({ "key": k })).unwrap()).unwrap();
        assert_eq!(look()["only"], serde_json::json!({ "key": k }));
        keys::update(&app.st.pool.get().unwrap(), k.as_i64().unwrap(), None, Some(false)).unwrap();
        assert_eq!(look()["stopped"], serde_json::json!({ "name": "甲 主号", "reason": "off", "until": null }));
        platforms::delete(&app.st.pool.get().unwrap(), p.as_i64().unwrap()).unwrap();
        assert_eq!(look()["notice"], serde_json::json!({ "kind": "deleted", "name": "甲", "strategy": "rotate" }));
    }
}
