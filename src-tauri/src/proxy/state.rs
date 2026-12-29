//! 运行期共享状态，以及根据一次请求的结果更新 Key 和平台。

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::breaker::{BreakerRegistry, InboundKind};
use super::failure::Kind;
use super::lanes::Lanes;
use super::select::{self, Candidate, Last};
use super::stop::{self, Stop};
use crate::error::{AppError, AppResult};
use crate::store::choice::{self, Only};
use crate::store::config::{self, Settings};
use crate::store::records::{self, RequestRecord};
use crate::store::{keys, model_list, platforms, tokens, DbPool};

pub struct ProxyState {
    pub pool: DbPool,
    pub breakers: BreakerRegistry,
    /// 有变化时通知界面刷新
    notify: Arc<dyn Fn() + Send + Sync>,
    client: RwLock<reqwest::Client>,
    /// 轮流时用：上次试的是哪把
    pub last_tried: Mutex<Last>,
    /// 上次成功的是哪把（界面显示“正在用”）
    last_ok: Mutex<Option<i64>>,
    header_timeout: Mutex<Option<Duration>>,
    /// 每把 Key 正在进行几个请求
    pub lanes: Arc<Lanes>,
    queue_time: Mutex<Duration>,
    /// 拉列表和检查默认模型一次只做一件，免得同一个平台测两遍
    pub model_job: tokio::sync::Mutex<()>,
}

pub fn build_client(s: &Settings) -> AppResult<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        // 每次读都重新计时，不会打断长回答
        .read_timeout(Duration::from_secs(300))
        // 不跟随跳转：避免把 Key 带到别的网站
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();
    if s.proxy_enabled && !s.proxy_url.is_empty() {
        let p = reqwest::Proxy::all(&s.proxy_url)
            .map_err(|_| AppError::Msg("代理地址不对，例子：http://127.0.0.1:7890".into()))?
            .no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"));
        b = b.proxy(p);
    }
    b.build().map_err(|e| AppError::Msg(format!("网络组件启动失败：{e}")))
}

impl ProxyState {
    pub fn new(pool: DbPool, notify: Arc<dyn Fn() + Send + Sync>) -> AppResult<Self> {
        let s = config::settings(&*pool.get()?)?;
        Ok(Self {
            // 旧的代理地址万一坏了，也先让软件能打开
            client: RwLock::new(build_client(&s).or_else(|_| build_client(&Settings { proxy_enabled: false, ..s }))?),
            pool,
            notify,
            breakers: BreakerRegistry::new(),
            last_tried: Mutex::default(),
            last_ok: Mutex::new(None),
            header_timeout: Mutex::new(None),
            lanes: Arc::default(),
            queue_time: Mutex::new(Duration::from_secs(120)),
            model_job: Default::default(),
        })
    }

    pub fn client(&self) -> reqwest::Client {
        self.client.read().unwrap().clone()
    }
    /// 出网代理改了之后换一个，不用重启服务。
    pub fn set_client(&self, c: reqwest::Client) {
        *self.client.write().unwrap() = c;
    }
    pub fn changed(&self) {
        (self.notify)();
    }

    /// 等平台开始回应的最长时间。非流式要等整段写完才回应，给得长一些。
    pub fn header_timeout(&self, stream: bool) -> Duration {
        self.header_timeout.lock().unwrap().unwrap_or(Duration::from_secs(if stream { 90 } else { 300 }))
    }
    #[cfg(test)]
    pub fn set_header_timeout(&self, d: Duration) {
        *self.header_timeout.lock().unwrap() = Some(d);
    }

    /// 能用的 Key 都满了时，最多排队等这么久。
    pub fn queue_time(&self) -> Duration {
        *self.queue_time.lock().unwrap()
    }
    #[cfg(test)]
    pub fn set_queue_time(&self, d: Duration) {
        *self.queue_time.lock().unwrap() = d;
    }

    /// 按现在的用法排先后。
    pub fn order(&self, c: &Connection, list: Vec<Candidate>) -> AppResult<Vec<Candidate>> {
        Ok(select::order(list, &choice::strategy(c)?, &self.last_tried.lock().unwrap()))
    }

    /// 换一种用法。切到单独用时，选中现在正在用的平台。
    pub fn set_strategy(&self, to: &str) -> AppResult<()> {
        let using = self.current()?.map(|x| x.platform.id);
        choice::set(&*self.pool.get()?, to, using)?;
        self.changed();
        Ok(())
    }

    /// 单独用时，换成只用这个平台或这把 Key。
    pub fn choose(&self, to: Only) -> AppResult<()> {
        choice::choose(&*self.pool.get()?, to)?;
        self.changed();
        Ok(())
    }

    /// 单独用的那个停了没有。
    pub fn stopped(&self) -> AppResult<Option<Stop>> {
        stop::now(self, &*self.pool.get()?)
    }

    /// 正在用哪把。轮流用时是上次成功且现在还能用的；快到期的，和另外两种用法，看接下来会用谁。
    pub fn current(&self) -> AppResult<Option<Candidate>> {
        let c = self.pool.get()?;
        let now = crate::store::now_ms();
        let usable: Vec<Candidate> = self
            .order(&c, select::load(&c)?)?
            .into_iter()
            .filter(|x| x.key.usable(now) && self.breakers.remaining(x.platform.id, Instant::now()).is_zero())
            .collect();
        let Some(first) = usable.first() else { return Ok(None) };
        let last = if choice::strategy(&c)? == "rotate" { *self.last_ok.lock().unwrap() } else { None };
        Ok(Some(usable.iter().find(|x| Some(x.key.id) == last && x.soon == first.soon).unwrap_or(first).clone()))
    }

    /// 平台正常回答了。
    pub fn succeeded(&self, x: &Candidate, model: &str, started: i64, inbound: InboundKind, permit: bool) {
        self.breakers.record_success(x.platform.id, permit, inbound);
        *self.last_ok.lock().unwrap() = Some(x.key.id);
        let save = || -> AppResult<()> {
            let c = self.pool.get()?;
            keys::mark_ok(&c, &x.key, started)?;
            if model == x.platform.model {
                model_list::default_works(&c, x.platform.id, model)?;
            }
            Ok(())
        };
        log_err(save());
        self.changed();
    }

    /// 没成功：按原因更新这把 Key 或这个平台。`text` 只留遮过 Key 的一小段。
    pub fn failed(&self, x: &Candidate, model: &str, kind: Kind, text: &str, inbound: InboundKind, permit: bool) {
        let id = x.platform.id;
        match kind {
            Kind::Server | Kind::Timeout | Kind::Network => {
                self.breakers.record_failure(id, permit, Instant::now(), inbound);
            }
            _ => self.breakers.record_neutral(id, permit),
        }
        let text = self.clean(text, x);
        let save = || -> AppResult<()> {
            let c = self.pool.get()?;
            match kind {
                Kind::RateLimit { retry_after_ms } => keys::mark_rate_limited(&c, &x.key, retry_after_ms, &text)?,
                Kind::Quota { retry_after_ms } => keys::mark_quota(&c, &x.key, retry_after_ms, &text)?,
                Kind::Invalid => keys::mark_invalid(&c, &x.key, &text)?,
                Kind::Forbidden => keys::mark_forbidden(&c, &x.key, &text)?,
                // 提示“检查默认模型”，所以只有默认模型不存在时才记
                Kind::ModelMissing if model == x.platform.model => {
                    platforms::set_last_error(&c, id, "model_missing")?;
                }
                _ => {}
            }
            Ok(())
        };
        log_err(save());
        tracing::info!(平台 = %x.platform.name, 备注 = %x.key.label, 原因 = kind.code(), "这次没成功");
        self.changed();
    }

    /// 测试用掉的 Token 也算进总数，但不写请求记录。
    pub fn count_tokens(&self, n: i64) {
        log_err(self.pool.get().map_err(Into::into).and_then(|c| tokens::add(&c, n)));
    }

    /// 去掉文字里的完整 Key（这把 Key、本地 Key、长得像 Key 的）。
    pub fn clean(&self, text: &str, x: &Candidate) -> String {
        let local = self.pool.get().ok().and_then(|c| config::local_key(&c).ok()).unwrap_or_default();
        crate::secret::redact(text, &[x.key.api_key.clone(), local])
    }
}

fn log_err(r: AppResult<()>) {
    if let Err(e) = r {
        tracing::warn!("保存状态失败：{e}");
    }
}

/// 一次请求的记录。结束（包括软件中途关掉连接）时自动写进数据库，不会漏记或重复记。
pub struct Rec {
    st: Arc<ProxyState>,
    started: Instant,
    pub r: RequestRecord,
}

impl Rec {
    pub fn new(st: Arc<ProxyState>, model: &str) -> Self {
        let r = RequestRecord {
            ts: crate::store::now_ms(),
            model: crate::secret::redact(&crate::secret::short(model, 100), &[]),
            result: "cancelled".into(),
            ..Default::default()
        };
        Self { st, started: Instant::now(), r }
    }
}

impl Drop for Rec {
    fn drop(&mut self) {
        self.r.duration_ms = self.started.elapsed().as_millis() as i64;
        let save = || -> AppResult<()> {
            let mut c = self.st.pool.get()?;
            records::insert(&mut c, &self.r)?;
            // 别的软件第一次用成功：“连接别的软件”页变绿
            if self.r.result == "ok" && config::get_value(&c, config::CONNECTED)?.is_none() {
                config::set_value(&c, config::CONNECTED, "1")?;
            }
            Ok(())
        };
        log_err(save());
        self.st.changed();
    }
}
