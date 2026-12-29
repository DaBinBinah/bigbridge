//! 端到端测试：真的启动大桥的本地服务，后面接本地假平台。不用任何真实 Key。
//!
//! 假平台按收到的 Key 决定怎么回，并记下收到的每个请求（Key、请求头、请求体），
//! 方便检查“换没换”“同一把试了几次”“本地 Key 有没有漏出去”。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::Response;
use axum::Router;
use futures::StreamExt;
use serde_json::{json, Value};

use crate::store::platforms::{NewPlatform, PlatformPatch};
use crate::proxy::forward::ProxyState;
use crate::proxy::server::{start_proxy, ProxyHandle};
use crate::store::{self, config, keys, model_list, platforms, records, DbPool};

/// 有效期、Token 统计、自动测试。
mod more;
/// 平台的模型列表和默认模型。
mod model;
/// 选 Key 的顺序：先用这个 → 快到期的 → 按设置来。
mod pick;

// ---------- 假平台 ----------

#[derive(Clone)]
enum Reply {
    /// 状态码、额外响应头、响应体。
    Plain(u16, Vec<(&'static str, String)>, String),
    /// 依次发出的 SSE 片段；最后是否异常断开。
    Stream(Vec<String>, bool),
    /// 收到请求后一直不回（用来测超时）。
    Hang,
}

#[derive(Clone, Debug)]
struct Seen {
    key: String,
    path: String,
    headers: HeaderMap,
    body: Value,
}

#[derive(Default)]
struct FakeInner {
    /// 每把 Key 的脚本：依次使用，最后一条重复使用。
    scripts: Mutex<HashMap<String, VecDeque<Reply>>>,
    seen: Mutex<Vec<Seen>>,
}

#[derive(Clone)]
struct Fake {
    url: String,
    inner: Arc<FakeInner>,
}

async fn fake_handler(
    State(inner): State<Arc<FakeInner>>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let key = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim_start_matches("Bearer ").to_string())
        .unwrap_or_default();
    inner.seen.lock().unwrap().push(Seen {
        key: key.clone(),
        path: uri.path().to_string(),
        headers,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    });
    let reply = {
        let mut scripts = inner.scripts.lock().unwrap();
        // 也可以按路径写脚本，例如“/v1/models”
        let by_path = scripts.contains_key(uri.path());
        let q = scripts.entry(if by_path { uri.path().to_string() } else { key }).or_default();
        if q.len() > 1 {
            q.pop_front()
        } else {
            q.front().cloned()
        }
    }
    .unwrap_or_else(|| ok("默认"));
    match reply {
        Reply::Plain(status, extra, body) => {
            let mut r = Response::new(Body::from(body));
            *r.status_mut() = StatusCode::from_u16(status).unwrap();
            r.headers_mut()
                .insert("content-type", HeaderValue::from_static("application/json"));
            for (k, v) in extra {
                r.headers_mut().insert(k, HeaderValue::from_str(&v).unwrap());
            }
            r
        }
        Reply::Stream(parts, broken) => {
            let mut items: Vec<Result<Bytes, std::io::Error>> =
                parts.into_iter().map(|p| Ok(Bytes::from(p))).collect();
            if broken {
                items.push(Err(std::io::Error::other("断开")));
            }
            let s = futures::stream::iter(items).then(|item| async move {
                tokio::time::sleep(Duration::from_millis(15)).await;
                item
            });
            let mut r = Response::new(Body::from_stream(s));
            r.headers_mut()
                .insert("content-type", HeaderValue::from_static("text/event-stream"));
            r
        }
        Reply::Hang => {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Response::new(Body::empty())
        }
    }
}

impl Fake {
    async fn start() -> Self {
        let inner = Arc::new(FakeInner::default());
        let app = Router::new().fallback(fake_handler).with_state(inner.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        Self { url, inner }
    }
    fn script(&self, key: &str, replies: Vec<Reply>) -> &Self {
        self.inner
            .scripts
            .lock()
            .unwrap()
            .insert(key.into(), replies.into());
        self
    }
    fn seen(&self) -> Vec<Seen> {
        self.inner.seen.lock().unwrap().clone()
    }
    fn keys_used(&self) -> Vec<String> {
        self.seen().into_iter().map(|s| s.key).collect()
    }
}

fn ok(text: &str) -> Reply {
    Reply::Plain(
        200,
        vec![],
        json!({"id":"x","object":"chat.completion","model":"up","choices":[{"index":0,
            "message":{"role":"assistant","content":text},"finish_reason":"stop"}]})
        .to_string(),
    )
}
fn err(status: u16, body: Value) -> Reply {
    Reply::Plain(status, vec![], body.to_string())
}
fn err_retry(status: u16, secs: u64, body: Value) -> Reply {
    Reply::Plain(status, vec![("retry-after", secs.to_string())], body.to_string())
}
fn delta(text: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"id":"x","choices":[{"index":0,"delta":{"content":text}}]})
    )
}
const STOP: &str = "data: {\"id\":\"x\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n";
const DONE: &str = "data: [DONE]\n\n";

// ---------- 大桥测试台 ----------

struct Bed {
    dir: tempfile::TempDir,
    pool: DbPool,
    state: Arc<ProxyState>,
    handle: Option<ProxyHandle>,
    client: reqwest::Client,
    local_key: String,
}

impl Bed {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::open(dir).await
    }

    /// 用同一个数据目录重新打开，等于重启软件。
    async fn open(dir: tempfile::TempDir) -> Self {
        let pool = store::open(&dir.path().join("bigbridge.db")).unwrap();
        let local_key = config::local_key(&pool.get().unwrap()).unwrap();
        let state = Arc::new(ProxyState::new(pool.clone(), Arc::new(|| {})).unwrap());
        let handle = start_proxy(state.clone(), 0).await.unwrap();
        Self {
            dir,
            pool,
            state,
            handle: Some(handle),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            local_key,
        }
    }

    async fn restart(mut self) -> Self {
        self.handle.take().unwrap().stop().await;
        let Self { dir, pool, state, .. } = self;
        drop(state);
        drop(pool);
        Self::open(dir).await
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.handle.as_ref().unwrap().port)
    }

    fn platform(&self, name: &str, fake: &Fake, model: &str, keys: &[&str]) -> i64 {
        self.platform_as(name, fake, "openai", model, keys)
    }

    fn platform_as(&self, name: &str, fake: &Fake, format: &str, model: &str, keys: &[&str]) -> i64 {
        let mut conn = self.pool.get().unwrap();
        let id = platforms::create(
            &conn,
            &NewPlatform {
                name: name.into(),
                api_url: fake.url.clone(),
                format: format.into(),
                model: model.into(),
                ..Default::default()
            },
        )
        .unwrap();
        if !keys.is_empty() {
            keys::add_many(&mut conn, id, &keys.join("\n"), "zh").unwrap();
        }
        id
    }

    fn strategy(&self, s: &str) {
        let c = self.pool.get().unwrap();
        config::set_value(&c, "strategy", s).unwrap();
    }

    fn key(&self, raw: &str) -> keys::PlatformKey {
        let c = self.pool.get().unwrap();
        keys::list_all(&c)
            .unwrap()
            .into_iter()
            .find(|k| k.api_key == raw)
            .unwrap()
    }

    /// 让某把 Key 的休息时间立刻到期。
    fn expire_cooldown(&self, raw: &str) {
        let c = self.pool.get().unwrap();
        c.execute(
            "UPDATE platform_keys SET cooldown_until = 1 WHERE api_key = ?1",
            [raw],
        )
        .unwrap();
    }

    fn records(&self) -> Vec<records::RequestRecord> {
        records::list_recent(&self.pool.get().unwrap()).unwrap()
    }

    /// 流式记录在流结束后才写，稍等一下。
    async fn wait_records(&self, n: usize) -> Vec<records::RequestRecord> {
        for _ in 0..100 {
            if self.records().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.records()
    }

    async fn post(&self, path: &str, body: Value) -> (u16, HeaderMap, String) {
        let r = self
            .client
            .post(self.url(path))
            .header("authorization", format!("Bearer {}", self.local_key))
            .json(&body)
            .send()
            .await
            .unwrap();
        let (s, h) = (r.status().as_u16(), r.headers().clone());
        (s, h, r.text().await.unwrap_or_default())
    }

    async fn chat(&self, model: &str) -> (u16, String) {
        let (s, _, t) = self
            .post(
                "/v1/chat/completions",
                json!({"model":model,"messages":[{"role":"user","content":"你好秘密内容"}]}),
            )
            .await;
        (s, t)
    }

    /// 流式请求，返回（状态码，收到的全部文字，读的过程有没有出错）。
    async fn chat_stream(&self, path: &str, body: Value) -> (u16, String, bool) {
        let r = self
            .client
            .post(self.url(path))
            .header("x-api-key", &self.local_key)
            .json(&body)
            .send()
            .await
            .unwrap();
        let s = r.status().as_u16();
        let mut out = Vec::new();
        let mut broken = false;
        let mut st = r.bytes_stream();
        while let Some(i) = st.next().await {
            match i {
                Ok(b) => out.extend_from_slice(&b),
                Err(_) => {
                    broken = true;
                    break;
                }
            }
        }
        (s, String::from_utf8(out).unwrap(), broken)
    }
}

fn stream_body() -> Value {
    json!({"model":"auto","stream":true,"messages":[{"role":"user","content":"hi"}]})
}

fn rate_limited() -> Value {
    json!({"error":{"message":"Rate limit reached","type":"tokens","code":"rate_limit_exceeded"}})
}

// ---------- 第 8 节逐条 ----------

#[tokio::test]
async fn t01_first_key_429_second_ok_user_only_sees_success() {
    let f = Fake::start().await;
    f.script("sk-aaaa-first-0001", vec![err(429, rate_limited())])
        .script("sk-bbbb-second-0002", vec![ok("成功了")]);
    let bed = Bed::new().await;
    bed.platform("智谱 GLM", &f, "glm", &["sk-aaaa-first-0001", "sk-bbbb-second-0002"]);

    let (status, text) = bed.chat("auto").await;
    assert_eq!(status, 200);
    assert!(text.contains("成功了") && !text.to_lowercase().contains("rate limit"));
    assert_eq!(f.keys_used(), ["sk-aaaa-first-0001", "sk-bbbb-second-0002"]);
    // auto 换成了平台的默认模型
    assert!(f.seen().iter().all(|s| s.body["model"] == "glm"));

    let k = bed.key("sk-aaaa-first-0001");
    let rest = k.cooldown_until.unwrap() - chrono::Utc::now().timestamp_millis();
    assert!((55_000..=60_000).contains(&rest), "默认休息 60 秒，实际 {rest}ms");

    let rec = &bed.records()[0];
    assert_eq!((rec.result.as_str(), rec.key_label.as_str()), ("ok", "小号"));
    assert_eq!(rec.switches.len(), 1);
    assert_eq!(rec.switches[0].key_label, "主号");
    assert_eq!(rec.switches[0].reason, "rate_limit");
}

#[tokio::test]
async fn t02_401_switches_and_never_uses_that_key_again() {
    let f = Fake::start().await;
    f.script(
        "gsk_bad_key_00001",
        vec![err(401, json!({"error":{"message":"Invalid API Key","code":"invalid_api_key"}}))],
    );
    let bed = Bed::new().await;
    bed.platform("Groq", &f, "llama", &["gsk_bad_key_00001", "gsk_good_key_0002"]);
    for _ in 0..4 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    let bad = f.keys_used().iter().filter(|k| *k == "gsk_bad_key_00001").count();
    assert_eq!(bad, 1, "失效的 Key 只会碰一次");
    assert_eq!(bed.key("gsk_bad_key_00001").status, "invalid");
}

#[tokio::test]
async fn t03_gemini_400_invalid_key_switches_but_plain_400_does_not() {
    let f = Fake::start().await;
    f.script(
        "AIza-bad-000000001",
        vec![err(
            400,
            json!([{"error":{"code":400,"message":"Please pass a valid API key","status":"INVALID_ARGUMENT"}}]),
        )],
    );
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("Google Gemini", &f, "gemini", &["AIza-bad-000000001", "AIza-good-00000002"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(bed.key("AIza-bad-000000001").status, "invalid");

    // 普通 400：直接返回，不换
    f.script(
        "AIza-good-00000002",
        vec![err(400, json!({"error":{"message":"max_tokens is too large","type":"invalid_request_error"}}))],
    );
    {
        let mut c = bed.pool.get().unwrap();
        let id = bed.key("AIza-good-00000002").platform_id;
        keys::add_many(&mut c, id, "AIza-third-0000003", "zh").unwrap();
    }
    let before = f.seen().len();
    let (status, text) = bed.chat("auto").await;
    assert_eq!(status, 400);
    assert!(text.contains("max_tokens is too large"));
    assert_eq!(f.seen().len(), before + 1, "普通 400 不能换下一把");
    assert_eq!(bed.key("AIza-good-00000002").status, "ok");
    for code in [413u16, 422] {
        f.script("AIza-good-00000002", vec![err(code, json!({"error":{"message":"too big"}}))]);
        let before = f.seen().len();
        assert_eq!(bed.chat("auto").await.0, code);
        assert_eq!(f.seen().len(), before + 1);
    }
}

#[tokio::test]
async fn t04_402_or_quota_text_switches_and_rests_one_hour() {
    for (i, reply) in [
        err(402, json!({"error":{"message":"This request requires more credits","code":402}})),
        err(429, json!({"error":{"code":"1113","message":"余额不足或无可用资源包,请充值。"}})),
        err(403, json!({"error":{"message":"insufficient balance"}})),
        err(400, json!({"error":{"message":"You exceeded your current quota","code":"insufficient_quota"}})),
    ]
    .into_iter()
    .enumerate()
    {
        let f = Fake::start().await;
        f.script("sk-empty-00000001", vec![reply]);
        let bed = Bed::new().await;
        bed.platform("OpenRouter", &f, "m", &["sk-empty-00000001", "sk-full-000000002"]);
        assert_eq!(bed.chat("auto").await.0, 200, "第 {i} 种");
        let k = bed.key("sk-empty-00000001");
        assert_eq!((k.status.as_str(), k.status_reason.as_str()), ("cooling", "quota"), "第 {i} 种");
        let rest = k.cooldown_until.unwrap() - chrono::Utc::now().timestamp_millis();
        assert!((3_590_000..=3_600_000).contains(&rest), "第 {i} 种休息 {rest}ms");
    }
}

#[tokio::test]
async fn t05_retry_after_is_honored_and_key_comes_back() {
    let f = Fake::start().await;
    f.script("sk-one-0000000001", vec![err_retry(429, 1, rate_limited()), ok("回来了")]);
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &["sk-one-0000000001", "sk-two-0000000002"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(f.keys_used(), ["sk-one-0000000001", "sk-two-0000000002", "sk-two-0000000002"]);
    // Retry-After: 1，到点自动恢复并回到前面，不用人管
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (_, text) = bed.chat("auto").await;
    assert!(text.contains("回来了"));
    let k = bed.key("sk-one-0000000001");
    assert_eq!((k.status.as_str(), k.cooldown_streak), ("ok", 0));
}

#[tokio::test]
async fn t05b_retry_after_capped_at_24h_and_backoff_doubles_to_30min() {
    let f = Fake::start().await;
    f.script("sk-long-000000001", vec![err_retry(429, 999_999, rate_limited())])
        .script("sk-dbl-0000000002", vec![err(429, rate_limited())]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-long-000000001", "sk-dbl-0000000002"]);
    let mut waits = vec![];
    for _ in 0..7 {
        bed.expire_cooldown("sk-dbl-0000000002");
        let now = chrono::Utc::now().timestamp_millis();
        assert_eq!(bed.chat("auto").await.0, 503);
        let w = bed.key("sk-dbl-0000000002").cooldown_until.unwrap() - now;
        waits.push((w as f64 / 1000.0).round() as i64);
    }
    assert_eq!(waits, [60, 120, 240, 480, 960, 1800, 1800]);
    let k = bed.key("sk-long-000000001");
    let rest = k.cooldown_until.unwrap() - chrono::Utc::now().timestamp_millis();
    assert!((86_390_000..=86_400_000).contains(&rest));
}

#[tokio::test]
async fn t06_one_key_limited_does_not_affect_sibling() {
    let f = Fake::start().await;
    f.script("sk-lim-0000000001", vec![err(429, rate_limited())]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-lim-0000000001", "sk-fine-000000002"]);
    for _ in 0..6 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    let used = f.keys_used();
    assert_eq!(used.iter().filter(|k| *k == "sk-lim-0000000001").count(), 1);
    assert_eq!(used.iter().filter(|k| *k == "sk-fine-000000002").count(), 6);
    assert_eq!(bed.key("sk-fine-000000002").status, "ok");
}

#[tokio::test]
async fn t07_missing_model_switches_platform_not_key() {
    for reply in [
        err(404, json!({"error":{"message":"The model `x` does not exist","code":"model_not_found"}})),
        err(400, json!({"code":20012,"message":"Model does not exist. Please check it carefully.","data":null})),
        err(400, json!({"error":{"message":"Invalid model id: x","request_id":"1"}})),
        err(410, json!({"title":"Gone","status":410,"detail":"The model 'x' has reached its end of life"})),
    ] {
        let (a, b) = (Fake::start().await, Fake::start().await);
        a.script("sk-a1-00000000001", vec![reply.clone()])
            .script("sk-a2-00000000002", vec![reply]);
        let bed = Bed::new().await;
        let id = bed.platform("甲", &a, "x", &["sk-a1-00000000001", "sk-a2-00000000002"]);
        bed.platform("乙", &b, "y", &["sk-b1-00000000001"]);
        assert_eq!(bed.chat("auto").await.0, 200);
        assert_eq!(a.seen().len(), 1, "同平台第二把 Key 不用再试");
        assert_eq!(b.seen()[0].body["model"], "y");
        assert_ne!(bed.key("sk-a1-00000000001").status, "invalid");
        assert!(bed.key("sk-a1-00000000001").cooldown_until.is_none());
        let ep = platforms::get(&bed.pool.get().unwrap(), id).unwrap();
        assert_eq!(ep.last_error, "model_missing");
        assert_eq!(bed.records()[0].switches[0].reason, "model_missing");
    }
}

#[tokio::test]
async fn t08_all_unavailable_returns_503_with_retry_after_and_stops() {
    let f = Fake::start().await;
    let keys = ["sk-x1-00000000001", "sk-x2-00000000002", "sk-x3-00000000003"];
    for (i, k) in keys.iter().enumerate() {
        f.script(k, vec![err_retry(429, 100 + i as u64 * 50, rate_limited())]);
    }
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &keys);
    for round in 0..2 {
        let (s, h, text) = bed
            .post("/v1/chat/completions", json!({"model":"auto","messages":[]}))
            .await;
        assert_eq!(s, 503);
        assert!(text.contains("所有 Key 都在休息，最早"), "{text}");
        assert!(text.contains("后恢复"));
        let ra: u64 = h["retry-after"].to_str().unwrap().parse().unwrap();
        assert!((95..=100).contains(&ra), "Retry-After = {ra}");
        assert_eq!(f.seen().len(), 3, "第 {round} 轮：每把 Key 最多试一次，休息中不再碰");
    }
}

#[tokio::test]
async fn t08b_all_invalid_or_empty_has_clear_message() {
    let f = Fake::start().await;
    f.script("sk-bad-0000000001", vec![err(401, json!({"error":"nope"}))]);
    let bed = Bed::new().await;
    let (s, text) = bed.chat("auto").await;
    assert_eq!(s, 503);
    assert!(text.contains("还没有"), "{text}");
    bed.platform("甲", &f, "m", &["sk-bad-0000000001"]);
    for _ in 0..2 {
        let (s, text) = bed.chat("auto").await;
        assert_eq!(s, 503);
        assert!(text.contains("失效"), "{text}");
    }
    assert_eq!(f.seen().len(), 1);
}

#[tokio::test]
async fn t09_stream_broken_midway_is_not_repeated() {
    let f = Fake::start().await;
    f.script(
        "sk-s1-00000000001",
        vec![Reply::Stream(vec![delta("第一段"), delta("第二段")], true)],
    )
    .script(
        "sk-s2-00000000002",
        vec![Reply::Stream(vec![delta("另一把的回答"), STOP.into(), DONE.into()], false)],
    );
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-s1-00000000001", "sk-s2-00000000002"]);
    let (s, text, broken) = bed.chat_stream("/v1/chat/completions", stream_body()).await;
    assert_eq!(s, 200);
    assert_eq!(text.matches("第一段").count(), 1);
    assert_eq!(text.matches("第二段").count(), 1);
    assert!(!text.contains("另一把的回答"), "已经发出内容后不能换");
    assert!(text.contains("\"error\""), "要告诉用户断开了：{text}");
    assert!(broken, "不能假装正常结束");
    assert!(!text.contains("[DONE]"));
    assert_eq!(f.seen().len(), 1);
    let recs = bed.wait_records(1).await;
    assert_eq!(recs[0].result, "interrupted");
}

#[tokio::test]
async fn t09b_stream_error_before_first_content_switches_silently() {
    for first in [
        // 200 里夹带错误（OpenRouter 常见）
        Reply::Stream(
            vec![
                ": OPENROUTER PROCESSING\n\n".into(),
                "data: {\"error\":{\"code\":429,\"message\":\"Rate limit exceeded\"},\"choices\":[]}\n\n".into(),
            ],
            false,
        ),
        // 只来了一个空的开头就断
        Reply::Stream(
            vec!["data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n".into()],
            true,
        ),
        // 什么都没说就结束
        Reply::Stream(vec![], false),
    ] {
        let (a, b) = (Fake::start().await, Fake::start().await);
        a.script("sk-s1-00000000001", vec![first]);
        b.script(
            "sk-s2-00000000002",
            vec![Reply::Stream(vec![delta("好的"), STOP.into(), DONE.into()], false)],
        );
        let bed = Bed::new().await;
        bed.platform("甲", &a, "m", &["sk-s1-00000000001"]);
        bed.platform("乙", &b, "m", &["sk-s2-00000000002"]);
        let (s, text, broken) = bed.chat_stream("/v1/chat/completions", stream_body()).await;
        assert_eq!((s, broken), (200, false));
        assert!(text.contains("好的") && text.contains("[DONE]"));
        assert!(!text.contains("error") && !text.contains("PROCESSING"), "{text}");
        assert_eq!(text.matches("好的").count(), 1);
    }
}

#[tokio::test]
async fn t10_rotate_order_goes_across_platforms() {
    let (a, b) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &a, "m", &["sk-a1-00000000001", "sk-a2-00000000002"]);
    bed.platform("乙", &b, "m", &["sk-b1-00000000001"]);
    for _ in 0..6 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    let order: Vec<(String, String)> = bed
        .records()
        .into_iter()
        .rev()
        .map(|r| (r.platform, r.key_label))
        .collect();
    let want = [("甲", "主号"), ("乙", "主号"), ("甲", "小号")];
    for (i, got) in order.iter().enumerate() {
        assert_eq!((got.0.as_str(), got.1.as_str()), want[i % 3], "第 {i} 次");
    }
}

/// 接着聊：带上前面聊过的内容。
fn talk(first: &str, turns: usize) -> Value {
    let mut m = vec![json!({"role":"user","content":first})];
    for i in 1..turns {
        m.push(json!({"role":"assistant","content":format!("答{i}")}));
        m.push(json!({"role":"user","content":format!("再问{i}")}));
    }
    json!({"model":"auto","messages":m})
}

#[tokio::test]
async fn t10c_same_talk_keeps_its_key() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    let (a, b, c) = ("sk-a-00000000001", "sk-b-00000000002", "sk-c-00000000003");
    f.script(b, vec![ok("一"), ok("一"), err(429, rate_limited())]);
    bed.platform("甲", &f, "m", &[a, b, c]);
    let say = async |first: &str, turns| {
        assert_eq!(bed.post("/v1/chat/completions", talk(first, turns)).await.0, 200);
        f.keys_used().last().unwrap().clone()
    };
    assert_eq!(say("第一段", 1).await, a);
    assert_eq!(say("第二段", 1).await, b, "新对话换下一把");
    for n in 2..5 {
        assert_eq!(say("第一段", n).await, a, "接着聊的还用原来那把");
    }
    assert_eq!(say("第二段", 2).await, b);
    assert_eq!(say("第三段", 1).await, c, "中间接着聊了几次，也不会跳过谁");
    // 原来那把限流了就换，换过去以后就一直用新的，不来回跳
    let moved = say("第二段", 3).await;
    assert_ne!(moved, b);
    bed.expire_cooldown(b);
    assert_eq!(say("第二段", 4).await, moved);
    // 用 Claude 接口接着聊也认得
    let mut body = talk("第一段", 3);
    body["max_tokens"] = json!(16);
    assert_eq!(bed.post("/v1/messages", body).await.0, 200);
    assert_eq!(f.keys_used().last().unwrap(), a);
}

#[tokio::test]
async fn t10b_drain_sticks_to_front_and_returns_after_recovery() {
    let f = Fake::start().await;
    f.script("sk-1st-0000000001", vec![ok("一"), ok("一"), err(429, rate_limited()), ok("一")]);
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &["sk-1st-0000000001", "sk-2nd-0000000002"]);
    for _ in 0..4 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    assert_eq!(
        f.keys_used(),
        ["sk-1st-0000000001", "sk-1st-0000000001", "sk-1st-0000000001", "sk-2nd-0000000002", "sk-2nd-0000000002"]
    );
    bed.expire_cooldown("sk-1st-0000000001");
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(f.keys_used().last().unwrap(), "sk-1st-0000000001", "恢复后回到前面");
}

#[tokio::test]
async fn t11_local_key_required_and_never_sent_upstream() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-real-000000001"]);
    assert!(bed.local_key.starts_with("bb-") && bed.local_key.len() >= 30);
    let body = json!({"model":"auto","messages":[]});
    // 没有 Key、错的 Key、拿平台 Key 冒充，都拒绝
    for auth in [None, Some("Bearer bb-wrong"), Some("Bearer sk-real-000000001"), Some("")] {
        for path in ["/v1/chat/completions", "/v1/messages", "/v1/responses", "/v1/messages/count_tokens"] {
            let mut r = bed.client.post(bed.url(path)).json(&body);
            if let Some(a) = auth {
                r = r.header("authorization", a);
            }
            assert_eq!(r.send().await.unwrap().status(), 401, "{path} {auth:?}");
        }
    }
    let r = bed.client.get(bed.url("/v1/models")).send().await.unwrap();
    assert_eq!(r.status(), 401);
    assert!(f.seen().is_empty(), "没通过检查的请求不能碰到平台");

    // 正确的 Key，用尽各种位置带上去，平台那边都不能看到
    let r = bed
        .client
        .post(format!("{}?key={}", bed.url("/v1/chat/completions"), bed.local_key))
        .header("authorization", format!("Bearer {}", bed.local_key))
        .header("x-api-key", &bed.local_key)
        .header("x-goog-api-key", &bed.local_key)
        .header("api-key", &bed.local_key)
        .header("cookie", format!("k={}", bed.local_key))
        .header("x-custom", &bed.local_key)
        .header("user-agent", format!("App {}", bed.local_key))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let seen = &f.seen()[0];
    let dump = format!("{:?} {} {}", seen.headers, seen.path, seen.body);
    assert!(!dump.contains(&bed.local_key), "本地 Key 漏给平台了：{dump}");
    assert_eq!(seen.key, "sk-real-000000001");
    // x-api-key 也认
    let r = bed.client.get(bed.url("/v1/models")).header("x-api-key", &bed.local_key).send().await.unwrap();
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn t12_full_key_never_in_records_errors_or_replies() {
    let f = Fake::start().await;
    let k1 = "sk-supersecret-AAAA1111BBBB2222";
    let k2 = "zz.plainsecret.CCCC3333DDDD4444";
    f.script(k1, vec![err(401, json!({"error":{"message":format!("Incorrect API key provided: {k1}")}}))])
        .script(k2, vec![err(400, json!({"error":{"message":format!("bad thing with {k2} inside")}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[k1, k2]);
    let (s, text) = bed.chat("auto").await;
    assert_eq!(s, 400);
    assert!(!text.contains(k1) && !text.contains(k2), "{text}");
    assert!(text.contains("bad thing with"));

    // 除了存 Key 的那一列，整个数据库里都搜不到完整 Key，也搜不到聊天内容
    let c = bed.pool.get().unwrap();
    let mut dump = String::new();
    let tables: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for t in tables {
        let mut st = c.prepare(&format!("SELECT * FROM {t}")).unwrap();
        let names: Vec<String> = st.column_names().iter().map(|s| s.to_string()).collect();
        let mut rows = st.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            for (i, n) in names.iter().enumerate() {
                if t == "platform_keys" && n == "api_key" {
                    continue;
                }
                dump.push_str(&format!("{t}.{n}={:?}\n", r.get_ref(i).unwrap()));
            }
        }
    }
    let hex = |s: &str| format!("{:?}", s.as_bytes());
    for secret in [k1, k2, "你好秘密内容"] {
        assert!(!dump.contains(secret));
        let h = hex(secret);
        assert!(!dump.contains(&h[1..h.len() - 1]), "数据库其他地方出现了不该有的内容");
    }
    // 内部结构打印出来也不能带完整 Key（日志就是这么来的）
    let dbg = format!("{:?}", keys::list_all(&c).unwrap());
    assert!(!dbg.contains(k1) && !dbg.contains(k2));
}

#[tokio::test]
async fn t13_status_survives_restart() {
    let f = Fake::start().await;
    f.script("sk-cool-000000001", vec![err_retry(429, 3000, rate_limited())])
        .script("sk-dead-000000002", vec![err(401, json!({"error":"bad"}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-cool-000000001", "sk-dead-000000002", "sk-good-000000003"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(f.seen().len(), 3);
    let local = bed.local_key.clone();

    let bed = bed.restart().await;
    assert_eq!(bed.local_key, local, "本地 Key 重启后不变");
    assert_eq!(bed.key("sk-dead-000000002").status, "invalid");
    assert_eq!(bed.key("sk-cool-000000001").status, "cooling");
    for _ in 0..3 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    assert!(f.keys_used()[3..].iter().all(|k| k == "sk-good-000000003"));
}

// ---------- 其他规则 ----------

#[tokio::test]
async fn specific_model_only_goes_to_platforms_that_have_it() {
    let (a, b) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &a, "model-a", &["sk-a1-00000000001"]);
    let id = bed.platform("乙", &b, "model-b", &["sk-b1-00000000001"]);
    {
        let c = bed.pool.get().unwrap();
        model_list::set_listed(&c, id, vec!["model-b".into(), "Special-X".into()]).unwrap();
    }
    for _ in 0..3 {
        assert_eq!(bed.chat("special-x").await.0, 200);
    }
    assert!(a.seen().is_empty());
    assert_eq!(b.seen()[0].body["model"], "Special-X", "用平台自己的写法");

    let (s, text) = bed.chat("no-such-model").await;
    assert_eq!(s, 404);
    assert!(text.contains("没有平台提供模型") && text.contains("no-such-model"), "{text}");
    assert_eq!(a.seen().len() + b.seen().len(), 3, "不能偷偷换模型");
}

#[tokio::test]
async fn models_list_starts_with_auto_and_skips_disabled_platforms() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "model-a", &["sk-a1-00000000001"]);
    bed.platform("乙", &f, "MODEL-A", &["sk-b1-00000000001"]);
    let off = bed.platform("丙", &f, "model-c", &["sk-c1-00000000001"]);
    platforms::update(
        &bed.pool.get().unwrap(),
        off,
        &PlatformPatch { enabled: Some(false), ..Default::default() },
    )
    .unwrap();
    for anthropic in [false, true] {
        let mut r = bed.client.get(bed.url("/v1/models")).header("x-api-key", &bed.local_key);
        if anthropic {
            r = r.header("anthropic-version", "2023-06-01");
        }
        let v: Value = r.send().await.unwrap().json().await.unwrap();
        let ids: Vec<&str> = v["data"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["auto", "model-a"]);
    }
}

#[tokio::test]
async fn server_error_and_dead_platform_switch_platform_without_blaming_key() {
    let (a, b) = (Fake::start().await, Fake::start().await);
    a.script("sk-a1-00000000001", vec![err(503, json!({"error":"busy"}))])
        .script("sk-a2-00000000002", vec![err(503, json!({"error":"busy"}))]);
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &a, "m", &["sk-a1-00000000001", "sk-a2-00000000002"]);
    bed.platform("连不上", &Fake { url: "http://127.0.0.1:9/v1".into(), inner: Default::default() }, "m", &["sk-d1-00000000001"]);
    bed.platform("乙", &b, "m", &["sk-b1-00000000001"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(a.seen().len(), 1, "平台故障不用再试它的第二把 Key");
    let r = &bed.records()[0];
    let why: Vec<&str> = r.switches.iter().map(|s| s.reason.as_str()).collect();
    assert_eq!(why, ["server_error", "network"]);
    for k in ["sk-a1-00000000001", "sk-d1-00000000001"] {
        let k = bed.key(k);
        assert_eq!((k.status.as_str(), k.cooldown_until), ("unknown", None), "故障记在平台上，不记在 Key 上");
    }
    // 连续故障后熔断，之后直接跳过这个平台
    for _ in 0..5 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    let n = a.seen().len();
    assert_eq!(n, 4, "连续 4 次故障后先不碰它");
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(a.seen().len(), n);
}

#[tokio::test]
async fn other_403_rests_ten_minutes() {
    let f = Fake::start().await;
    f.script("sk-no-00000000001", vec![err(403, json!({"error":{"message":"Access denied for this region"}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-no-00000000001", "sk-yes-0000000002"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    let k = bed.key("sk-no-00000000001");
    assert_eq!((k.status.as_str(), k.status_reason.as_str()), ("cooling", "forbidden"));
    assert!(k.last_error.contains("Access denied"));
    let rest = k.cooldown_until.unwrap() - chrono::Utc::now().timestamp_millis();
    assert!((590_000..=600_000).contains(&rest));
}

#[tokio::test]
async fn claude_client_works_with_openai_platform_and_switches() {
    let f = Fake::start().await;
    f.script("sk-c1-00000000001", vec![err(429, rate_limited())]).script(
        "sk-c2-00000000002",
        vec![Reply::Stream(vec![delta("桥"), delta("通了"), STOP.into(), DONE.into()], false)],
    );
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-c1-00000000001", "sk-c2-00000000002"]);
    let body = json!({"model":"auto","max_tokens":10,"stream":true,"messages":[{"role":"user","content":"hi"}]});
    // 有人会把带 /v1 的地址填进用 Claude 接口的软件，多一段 /v1 也要能用
    let (s, text, broken) = bed.chat_stream("/v1/v1/messages", body).await;
    assert_eq!((s, broken), (200, false));
    assert_eq!(text.matches("event: message_start").count(), 1);
    assert_eq!(text.matches("event: message_stop").count(), 1);
    assert!(text.contains("桥") && text.contains("通了"));
    assert_eq!(f.seen()[1].path, "/v1/chat/completions");

    // 中途断开：Claude 格式也要报错，不能补一个正常结尾
    f.script("sk-c2-00000000002", vec![Reply::Stream(vec![delta("半句")], true)]);
    let (_, text, broken) = bed.chat_stream("/v1/messages", stream_body()).await;
    assert!(broken && text.contains("event: error") && !text.contains("message_stop"), "{text}");
}

#[tokio::test]
async fn responses_client_works_with_openai_platform() {
    let f = Fake::start().await;
    f.script("sk-r1-00000000001", vec![ok("回答")]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-r1-00000000001"]);
    let (s, _, text) = bed.post("/v1/responses", json!({"model":"auto","input":"hi"})).await;
    assert_eq!(s, 200);
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["object"], "response");
    assert!(text.contains("回答"));
}

#[tokio::test]
async fn chinese_split_across_chunks_is_not_garbled() {
    let f = Fake::start().await;
    let whole = delta("大桥一直都在");
    let bytes = whole.as_bytes();
    let cut = whole.find('桥').unwrap() + 1; // 从汉字中间切开
    let bed = Bed::new().await;
    // 用原始字节的假平台：Stream 只收字符串，所以这里单独起一个
    let (p1, p2) = (Bytes::copy_from_slice(&bytes[..cut]), Bytes::copy_from_slice(&bytes[cut..]));
    let app = Router::new().fallback(move || {
        let (p1, p2) = (p1.clone(), p2.clone());
        async move {
            let s = futures::stream::iter([p1, p2, Bytes::from(STOP), Bytes::from(DONE)]).then(|b| async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok::<_, std::io::Error>(b)
            });
            let mut r = Response::new(Body::from_stream(s));
            r.headers_mut().insert("content-type", HeaderValue::from_static("text/event-stream"));
            r
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let fake = Fake { url: format!("http://{}/v1", l.local_addr().unwrap()), inner: f.inner.clone() };
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    bed.platform("甲", &fake, "m", &["sk-u1-00000000001"]);
    for path in ["/v1/chat/completions", "/v1/messages", "/v1/responses"] {
        let body = json!({"model":"auto","stream":true,"max_tokens":9,"input":"hi","messages":[{"role":"user","content":"hi"}]});
        let (_, text, broken) = bed.chat_stream(path, body).await;
        assert!(!broken && text.contains("大桥一直都在") && !text.contains('\u{fffd}'), "{path}: {text}");
    }
}

#[tokio::test]
async fn hung_platform_times_out_and_switches() {
    let (a, b) = (Fake::start().await, Fake::start().await);
    a.script("sk-h1-00000000001", vec![Reply::Hang]);
    let bed = Bed::new().await;
    bed.state.set_header_timeout(Duration::from_millis(200));
    bed.platform("甲", &a, "m", &["sk-h1-00000000001"]);
    bed.platform("乙", &b, "m", &["sk-h2-00000000002"]);
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(bed.records()[0].switches[0].reason, "timeout");
}

#[tokio::test]
async fn unknown_path_and_bad_json_are_answered_locally() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-p1-00000000001"]);
    assert_eq!(bed.post("/v1/whatever", json!({})).await.0, 404);
    let r = bed
        .client
        .post(bed.url("/v1/chat/completions"))
        .header("x-api-key", &bed.local_key)
        .body("not json")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    assert!(f.seen().is_empty());
}

#[tokio::test]
async fn occupied_port_reports_clearly() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let bed = Bed::new().await;
    let e = start_proxy(bed.state.clone(), port).await.err().unwrap().to_string();
    assert!(e.contains(&port.to_string()) && e.contains("占用"), "{e}");
}

#[tokio::test]
async fn paid_platform_key_is_not_retried_when_client_gives_up() {
    // 客户端中途关掉连接后，大桥也要停止读平台，别白白浪费额度
    let f = Fake::start().await;
    let parts: Vec<String> = (0..200).map(|i| delta(&format!("片段{i}"))).collect();
    f.script("sk-g1-00000000001", vec![Reply::Stream(parts, false)]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-g1-00000000001"]);
    let r = bed
        .client
        .post(bed.url("/v1/chat/completions"))
        .header("x-api-key", &bed.local_key)
        .json(&stream_body())
        .send()
        .await
        .unwrap();
    let mut s = r.bytes_stream();
    s.next().await.unwrap().unwrap();
    drop(s);
    let recs = bed.wait_records(1).await;
    assert_eq!(recs[0].result, "cancelled");
    assert!(recs[0].duration_ms < 2500, "应当很快停下，实际 {}ms", recs[0].duration_ms);
    assert_eq!(f.seen().len(), 1);
}

#[tokio::test]
async fn stop_ends_running_answer_and_frees_port() {
    let f = Fake::start().await;
    let parts: Vec<String> = (0..400).map(|i| delta(&format!("片段{i}"))).collect();
    f.script("sk-st-00000000001", vec![Reply::Stream(parts, false)]);
    let mut bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-st-00000000001"]);
    let r = bed.client.post(bed.url("/v1/chat/completions")).header("x-api-key", &bed.local_key).json(&stream_body()).send().await.unwrap();
    let h = bed.handle.take().unwrap();
    let port = h.port;
    let t = std::time::Instant::now();
    h.stop().await;
    assert!(t.elapsed() < Duration::from_millis(1500), "停止要快");
    let mut out = String::new();
    let mut s = r.bytes_stream();
    while let Some(Ok(b)) = s.next().await {
        out.push_str(&String::from_utf8_lossy(&b));
    }
    assert!(out.contains("大桥已停止"));
    assert_eq!(bed.wait_records(1).await[0].result, "interrupted");
    bed.handle = Some(start_proxy(bed.state.clone(), port).await.expect("端口应当已经释放"));
}

#[tokio::test]
async fn manual_test_updates_key_status() {
    let f = Fake::start().await;
    let bad = err(401, json!({"error":{"message":"Invalid API Key"}}));
    f.script("sk-mt-00000000001", vec![bad, ok("hi"), err(503, json!({"error":"busy"})), err(429, rate_limited())]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-mt-00000000001"]);
    let id = bed.key("sk-mt-00000000001").id;
    let test = || crate::proxy::forward::test_key(&bed.state, id);
    assert_eq!(test().await.unwrap(), "invalid");
    assert_eq!(bed.key("sk-mt-00000000001").status, "invalid");
    assert_eq!(bed.chat("auto").await.0, 503);
    assert_eq!(f.seen().len(), 1, "失效后不自动使用");
    // 重新测试通过就恢复
    assert_eq!(test().await.unwrap(), "ok");
    assert_eq!(bed.key("sk-mt-00000000001").status, "ok");
    // 平台故障不怪 Key
    assert_eq!(test().await.unwrap(), "server_error");
    assert_eq!(bed.key("sk-mt-00000000001").status, "ok");
    assert_eq!(test().await.unwrap(), "rate_limit");
    assert_eq!(bed.key("sk-mt-00000000001").status, "cooling");
    assert_eq!(f.seen()[0].body["max_tokens"], 16);
    assert!(bed.records().iter().all(|r| r.result != "ok"), "测试不算进请求记录");
}

#[tokio::test]
async fn converted_request_uses_fields_every_platform_accepts() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-cv-00000000001"]);
    let body = json!({"model":"auto","max_tokens":10,"messages":[{"role":"user","content":"hi"}]});
    assert_eq!(bed.post("/v1/messages", body).await.0, 200);
    assert_eq!(bed.post("/v1/responses", json!({"model":"auto","max_output_tokens":10,"input":"hi"})).await.0, 200);
    for s in f.seen() {
        assert_eq!(s.body["max_tokens"], 10);
        assert!(s.body.get("max_completion_tokens").is_none() && s.body.get("stream_options").is_none());
    }
}

#[tokio::test]
async fn claude_platform_serves_only_claude_clients() {
    let f = Fake::start().await;
    let reply = json!({"id":"m","type":"message","role":"assistant","content":[{"type":"text","text":"原样"}],"stop_reason":"end_turn"});
    f.script("ck-only-000000001", vec![Reply::Plain(200, vec![], reply.to_string())]);
    let bed = Bed::new().await;
    bed.platform_as("克", &f, "claude", "c", &["ck-only-000000001"]);
    let (s, _, text) = bed.post("/v1/messages", json!({"model":"auto","max_tokens":9,"messages":[]})).await;
    assert_eq!((s, text.contains("原样")), (200, true));
    let seen = &f.seen()[0];
    assert_eq!(seen.path, "/v1/messages");
    assert_eq!(seen.headers["x-api-key"], "ck-only-000000001");
    assert_eq!(seen.headers["anthropic-version"], "2023-06-01");
    let (s, text) = bed.chat("auto").await;
    assert_eq!(s, 503);
    assert!(text.contains("Claude 格式"), "{text}");
}

#[tokio::test]
async fn many_requests_at_once_share_keys_safely() {
    let f = Fake::start().await;
    f.script("sk-p1-00000000001", vec![err(429, rate_limited())]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &["sk-p1-00000000001", "sk-p2-00000000002", "sk-p3-00000000003"]);
    let all = futures::future::join_all((0..30).map(|_| bed.chat("auto"))).await;
    assert!(all.iter().all(|(s, _)| *s == 200));
    assert_eq!(bed.key("sk-p1-00000000001").cooldown_streak, 1, "同时撞上限流只算一次");
    let used = f.keys_used();
    let n = |k: &str| used.iter().filter(|u| *u == k).count();
    assert!(n("sk-p2-00000000002") >= 8 && n("sk-p3-00000000003") >= 8, "两把好的都要用到");
}

#[tokio::test]
async fn full_key_never_in_logs() {
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let sink = Sink::default();
    let w = sink.clone();
    // 比正式版更啰嗦的级别，把网络组件的日志也一起查
    let sub = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(move || w.clone()).finish();
    // 用全局的：只在本线程生效的写法，和其他测试一起跑时会漏收
    tracing::subscriber::set_global_default(sub).unwrap();

    let f = Fake::start().await;
    let (k1, k2) = ("sk-logsecret-AAAA1111BBBB2222", "sk-logsecret-CCCC3333DDDD4444");
    f.script(k1, vec![err(401, json!({"error":{"message":format!("Incorrect API key provided: {k1}")}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[k1, k2]);
    assert_eq!(bed.chat("auto").await.0, 200);
    let log = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("这次没成功") && log.contains("invalid"), "应当有日志：{log}");
    for secret in [k1, k2, bed.local_key.as_str(), "你好秘密内容"] {
        let hit = log.lines().find(|l| l.contains(secret));
        assert!(hit.is_none(), "日志里出现了不该有的内容：{hit:?}");
    }
}
