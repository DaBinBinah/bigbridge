//! 处理一次请求：排队试 Key，成功就回给用户，不成功就按原因换下一把。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::StreamExt;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::breaker::InboundKind;
use super::failure::{self, Kind};
use super::lanes::Seat;
use super::select::{self, Candidate};
use super::state::Rec;
pub use super::state::{build_client, ProxyState};
use super::stop;
use super::stream::{self, Broken, Ending, Mode, Opened};
use super::tokens::{self, Meter};
use super::upstream_url::join_upstream_url;
use crate::error::{msg, AppResult};
use crate::store::records::SwitchStep;
use crate::store::{choice, config, keys, now_ms, platforms};
use crate::transform::claude_openai::{claude_request_to_openai, openai_response_to_claude};
use crate::transform::responses_chat::{chat_response_to_responses, responses_request_to_chat, ResponsesStreamConverter};
use crate::transform::streaming::StreamConverter;

/// 用户的软件用哪种接口来的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Chat,
    Claude,
    Responses,
}

impl Api {
    fn kind(self) -> InboundKind {
        if self == Api::Claude { InboundKind::Claude } else { InboundKind::OpenAi }
    }
    /// Claude 格式的平台只能给用 Claude 接口的软件用。
    fn fits(self, claude_platform: bool) -> bool {
        self == Api::Claude || !claude_platform
    }
}

pub fn error_reply(status: u16, text: &str) -> Response {
    let kind = match status {
        401 => "authentication_error",
        404 => "not_found_error",
        400..=499 => "invalid_request_error",
        _ => "api_error",
    };
    // 这个写法 OpenAI 和 Claude 两类软件都认
    let body = json!({"type":"error","error":{"type":kind,"message":text}});
    (StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY), Json(body)).into_response()
}

/// 一次尝试的失败。
pub struct Fail {
    pub kind: Kind,
    pub status: u16,
    body: Bytes,
}

impl Fail {
    pub fn new(kind: Kind) -> Self {
        Self { kind, status: 502, body: Bytes::new() }
    }
    fn from_reply(status: u16, headers: &HeaderMap, body: Bytes) -> Self {
        Self { kind: failure::classify(status, headers, &body), status, body }
    }
    pub fn text(&self) -> String {
        failure::message_of(&self.body)
    }
    /// 平台明确说没有这个模型
    pub fn no_such_model(&self) -> bool {
        self.kind == Kind::ModelMissing && failure::names_no_model(&self.body)
    }
    /// 没成功但平台也报了用量
    pub fn tokens(&self) -> i64 {
        serde_json::from_slice(&self.body).map_or(0, |v| tokens::reported(&v))
    }
}

impl From<reqwest::Error> for Fail {
    fn from(e: reqwest::Error) -> Self {
        Fail::new(if e.is_timeout() { Kind::Timeout } else { Kind::Network })
    }
}

impl From<Broken> for Fail {
    fn from(b: Broken) -> Self {
        match b {
            Broken::Timeout => Fail::new(Kind::Timeout),
            Broken::Network => Fail::new(Kind::Network),
            Broken::Empty => Fail::new(Kind::Server),
            Broken::Said(code, body) => Fail::from_reply(code, &HeaderMap::new(), body.into()),
        }
    }
}

pub enum Reply {
    Whole(Value, Bytes),
    Stream(Opened),
}

/// 占用平台“试探名额”的凭证；中途被取消时自动归还。
struct Permit<'a> {
    st: &'a ProxyState,
    platform: i64,
    probe: bool,
    open: bool,
}

impl Permit<'_> {
    fn take(st: &ProxyState, platform: i64) -> Option<Permit<'_>> {
        let a = st.breakers.allow_request(platform, Instant::now());
        a.allowed.then_some(Permit { st, platform, probe: a.used_half_open_permit, open: true })
    }
    /// 交给 succeeded / failed 去归还。
    fn hand_over(mut self) -> bool {
        self.open = false;
        self.probe
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if self.open {
            self.st.breakers.record_neutral(self.platform, self.probe);
        }
    }
}

/// 发给平台的内容：换成平台自己的模型名，需要时转换格式。
fn build_body(api: Api, x: &Candidate, model: &str, body: &Value) -> Value {
    let mut out = match (api, x.platform.is_claude()) {
        (Api::Claude, false) => claude_request_to_openai(body, Some(model)),
        (Api::Responses, false) => responses_request_to_chat(body, Some(model)),
        _ => {
            let mut v = body.clone();
            v["model"] = json!(model);
            ask_usage(&mut v, x);
            return v;
        }
    };
    ask_usage(&mut out, x);
    // 转换器按 OpenAI 官方的新写法生成；很多平台只认旧写法，多余的字段还会直接拒绝
    let official = reqwest::Url::parse(&x.platform.api_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.ends_with("openai.com") || h.ends_with("azure.com")))
        .unwrap_or(false);
    if let Some(o) = out.as_object_mut().filter(|_| !official) {
        if let Some(n) = o.shift_remove("max_completion_tokens") {
            o.insert("max_tokens".into(), n);
        }
    }
    out
}

/// 流式回答默认不带用量，要专门说一声。不认这个参数的平台就不带。
fn ask_usage(out: &mut Value, x: &Candidate) {
    if x.platform.is_claude() {
        return;
    }
    let streaming = out.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let Some(o) = out.as_object_mut() else { return };
    if !streaming || x.platform.no_usage {
        o.shift_remove("stream_options");
        return;
    }
    let opt = o.entry("stream_options").or_insert_with(|| json!({}));
    if !opt.is_object() {
        *opt = json!({});
    }
    opt["include_usage"] = json!(true);
}

/// 给平台的请求头。只放行这几个，别的一律不带，本地 Key 绝不会混进去。
pub fn outbound_headers(from: &HeaderMap, x: &Candidate, local_key: &str) -> HeaderMap {
    let mut h = HeaderMap::new();
    let mut copy = |name: &'static str| {
        if let Some(v) = from.get(name) {
            if !v.to_str().is_ok_and(|s| !local_key.is_empty() && s.contains(local_key)) {
                h.insert(name, v.clone());
            }
        }
    };
    copy("user-agent");
    if x.platform.is_claude() {
        copy("anthropic-version");
        copy("anthropic-beta");
        h.entry("anthropic-version").or_insert(HeaderValue::from_static("2023-06-01"));
    }
    h.entry("user-agent").or_insert(HeaderValue::from_static(concat!("BigBridge/", env!("CARGO_PKG_VERSION"))));
    h.insert("content-type", HeaderValue::from_static("application/json"));
    auth_headers(&mut h, x.platform.is_claude(), &x.key.api_key);
    h
}

/// 用这次选中的 Key 鉴权。
pub fn auth_headers(h: &mut HeaderMap, claude: bool, key: &str) {
    let mut put = |name: &'static str, v: String| {
        if let Ok(mut v) = HeaderValue::from_str(&v) {
            v.set_sensitive(true);
            h.insert(name, v);
        }
    };
    if claude {
        put("x-api-key", key.to_string());
    }
    put("authorization", format!("Bearer {key}"));
}

/// 试一次。平台因为不认识用量参数而拒绝时，去掉再发，并记住这个平台。
async fn attempt(st: &ProxyState, x: &Candidate, headers: HeaderMap, body: &mut Value, stream: bool) -> Result<Reply, Fail> {
    let first = send(st, x, headers.clone(), body, stream).await;
    match &first {
        Err(f) if f.kind == Kind::BadRequest && body.get("stream_options").is_some() && failure::dislikes_extra_field(&f.body) => {}
        _ => return first,
    }
    if let Some(o) = body.as_object_mut() {
        o.shift_remove("stream_options");
    }
    let again = send(st, x, headers, body, stream).await;
    if again.is_ok() {
        if let Ok(c) = st.pool.get() {
            let _ = platforms::set_no_usage(&c, x.platform.id);
        }
    }
    again
}

pub async fn send(st: &ProxyState, x: &Candidate, headers: HeaderMap, body: &Value, stream: bool) -> Result<Reply, Fail> {
    let path = if x.platform.is_claude() { "/v1/messages" } else { "/v1/chat/completions" };
    let req = st.client().post(join_upstream_url(&x.platform.api_url, path)).headers(headers).json(body);
    let resp = tokio::time::timeout(st.header_timeout(stream), req.send())
        .await
        .map_err(|_| Fail::new(Kind::Timeout))??;
    let status = resp.status().as_u16();
    let head = resp.headers().clone();
    let is_json = head.get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("json"));

    if resp.status().is_success() && stream && !is_json {
        return Ok(Reply::Stream(stream::open(resp.bytes_stream().boxed()).await?));
    }
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        // 出错时连错误内容都没读到，按状态码处理就够了
        Err(_) if !(200..300).contains(&status) => Bytes::new(),
        Err(e) => return Err(e.into()),
    };
    if !(200..300).contains(&status) {
        return Err(Fail::from_reply(status, &head, bytes));
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| Fail::new(Kind::Server))?;
    if let Some(code) = failure::embedded_error(&v) {
        return Err(Fail::from_reply(code, &head, bytes));
    }
    // 要的是边收边发，平台却给了一整段：当作平台出错，换下一个
    if stream {
        return Err(Fail::new(Kind::Server));
    }
    Ok(Reply::Whole(v, bytes))
}

pub async fn handle(st: Arc<ProxyState>, stop: CancellationToken, api: Api, headers: HeaderMap, body: Bytes) -> Response {
    let body: Value = match serde_json::from_slice(&body) {
        Ok(v @ Value::Object(_)) => v,
        _ => return error_reply(400, "请求内容不是有效的 JSON"),
    };
    let asked = body.get("model").and_then(Value::as_str).unwrap_or("auto").trim().to_string();
    let streaming = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let mut rec = Rec::new(st.clone(), if asked.is_empty() { "auto" } else { &asked });

    let (list, local_key, only) = match prepare(&st) {
        Ok(v) => v,
        Err(e) => {
            rec.r.result = "unavailable".into();
            return error_reply(500, &e.to_string());
        }
    };
    let total = list.len();
    let fits: Vec<Candidate> = list.into_iter().filter(|x| api.fits(x.platform.is_claude())).collect();
    let fit_count = fits.len();
    // 先挑出有这个模型的，再在它们里面排先后
    let able = fits.into_iter().filter(|x| select::model_for(&x.platform, &asked).is_some()).collect();
    let sorted = match st.pool.get().map_err(Into::into).and_then(|c| st.order(&c, able)) {
        Ok(v) => v,
        Err(e) => {
            rec.r.result = "unavailable".into();
            return error_reply(500, &e.to_string());
        }
    };
    let plan: Vec<(Candidate, String)> =
        sorted.into_iter().filter_map(|x| select::model_for(&x.platform, &asked).map(|m| (x, m))).collect();
    if plan.is_empty() {
        let stopped = only.as_ref().and_then(|_| st.stopped().ok().flatten());
        let (status, text) = if let (Some(s), true) = (&stopped, total == 0) {
            (503, s.say())
        } else if let Some(n) = only.as_ref().filter(|_| total > 0) {
            let why = stop::WHY;
            if fit_count == 0 {
                (503, format!("{n} 是 Claude 格式，只能给用 Claude 接口（/v1/messages）的软件用。{why}"))
            } else if select::is_auto(&asked) {
                (503, format!("{n} 还没有选默认模型，请在大桥里点开它选一个。{why}"))
            } else {
                (404, format!("{n} 没有模型“{asked}”。{why}"))
            }
        } else if total == 0 {
            (503, "还没有可用的 Key，请先在大桥里放一把 Key，并确认开关是打开的".to_string())
        } else if fit_count == 0 {
            (503, "现有平台都是 Claude 格式，只能给用 Claude 接口（/v1/messages）的软件用".to_string())
        } else if select::is_auto(&asked) {
            (503, "平台还没有选默认模型，请在大桥里点开平台选一个".to_string())
        } else {
            (404, format!("没有平台提供模型“{asked}”。可以把模型名改成 auto，或在大桥里检查平台的模型列表"))
        };
        rec.r.result = if status == 404 { "model_missing" } else { "unavailable" }.into();
        rec.r.status_code = Some(status);
        return error_reply(status, &text);
    }

    let mut bad_platforms: HashSet<i64> = HashSet::new();
    let mut failures: Vec<(SwitchStep, Kind)> = Vec::new();
    // 过期的 Key 不会再用；过期后第一次有请求来，记一笔“过期，换到……”
    let mut steps: Vec<SwitchStep> = note_expired(&st, &plan);
    // 每把 Key 只试一次。只有因为同时太多被拒绝的，等它空出来再试
    let mut tried: HashSet<i64> = HashSet::new();
    let deadline = tokio::time::Instant::now() + st.queue_time();
    let mut queued = false;
    let too_late = loop {
        // 先拿号再看有没有位置，中间让出来的才不会错过
        let freed = st.lanes.freed();
        let mut full = false;
        // 排队的时候用户可能换了用法、关了平台
        let allowed = queued.then(|| allowed_now(&st));
        for (x, model) in &plan {
            if tried.contains(&x.key.id)
                || bad_platforms.contains(&x.platform.id)
                || allowed.as_ref().is_some_and(|a| !a.contains(&x.key.id))
                || !still_usable(&st, x)
            {
                continue;
            }
            let Some(permit) = Permit::take(&st, x.platform.id) else { continue };
            let Some(mut seat) = st.lanes.take(x.key.id) else {
                full = true;
                note_busy(&mut steps, x);
                continue;
            };
            st.last_tried.lock().unwrap().set(x.key.id);
            rec.r.platform = x.platform.name.clone();
            rec.r.key_label = x.key.label.clone();
            rec.r.actual_model = model.clone();
            // 等它空出来又用上了，就不算换过
            rec.r.switches = steps.iter().filter(|s| !is_busy(s, x)).cloned().collect();

            let started = now_ms();
            let mut out = build_body(api, x, model, &body);
            let result = tokio::select! {
                r = attempt(&st, x, outbound_headers(&headers, x, &local_key), &mut out, streaming) => r,
                _ = stop.cancelled() => return error_reply(503, "大桥已停止"),
            };
            let fail = match result {
                Ok(reply) => {
                    st.succeeded(x, model, started, api.kind(), permit.hand_over());
                    let hide_usage = body.pointer("/stream_options/include_usage").and_then(Value::as_bool) != Some(true);
                    return deliver(&st, stop, api, x.clone(), model.clone(), reply, Meter::new(&out), hide_usage, rec, seat);
                }
                Err(f) => f,
            };
            rec.r.tokens += fail.tokens();
            if at_once(&mut seat, &fail) {
                full = true;
                note_busy(&mut steps, x);
                continue;
            }
            tried.insert(x.key.id);
            st.failed(x, model, fail.kind, &fail.text(), api.kind(), permit.hand_over());
            rec.r.status_code = Some(fail.status);
            rec.r.result = fail.kind.code().into();
            if fail.kind == Kind::BadRequest {
                return pass_error(&st, api, x, &fail);
            }
            if fail.kind.is_platform_wide() {
                bad_platforms.insert(x.platform.id);
            }
            let step = SwitchStep { platform: x.platform.name.clone(), key_label: x.key.label.clone(), reason: fail.kind.code().into() };
            steps.push(step.clone());
            failures.push((step, fail.kind));
        }
        if !full {
            break false;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break true;
        }
        queued = true;
        // 没人让位也每秒看一眼：可能有别的 Key 恢复了
        tokio::select! {
            _ = freed => {}
            _ = tokio::time::sleep_until(deadline.min(now + Duration::from_secs(1))) => {}
            _ = stop.cancelled() => return error_reply(503, "大桥已停止"),
        }
    };
    if too_late {
        rec.r.result = "busy".into();
        rec.r.status_code = Some(503);
        let text = match &only {
            Some(name) => format!("{name} 正在忙，排队太久还没轮到，请过一会儿再试。{}", stop::WHY),
            None => "能用的 Key 都在忙，排队太久还没轮到，请过一会儿再试".to_string(),
        };
        let mut r = error_reply(503, &text);
        r.headers_mut().insert("retry-after", HeaderValue::from(5));
        return r;
    }
    if failures.is_empty() {
        rec.r.result = "unavailable".into();
    }
    let (status, text, wait) = match &only {
        Some(name) => explain_one(&st, name, &failures),
        None => explain(&st, &plan, &failures),
    };
    rec.r.status_code = Some(status);
    let mut r = error_reply(status, &text);
    if let Some(s) = wait {
        r.headers_mut().insert("retry-after", HeaderValue::from(s));
    }
    r
}

/// 是不是因为同一把 Key 同时进行的请求太多才被拒绝。是的话不怪这把 Key，等一等就好。
fn at_once(seat: &mut Seat, f: &Fail) -> bool {
    matches!(f.kind, Kind::RateLimit { .. }) && seat.refused(failure::maybe_at_once(f.kind, &f.text()))
}

fn is_busy(s: &SwitchStep, x: &Candidate) -> bool {
    s.reason == "busy" && s.platform == x.platform.name && s.key_label == x.key.label
}

fn note_busy(steps: &mut Vec<SwitchStep>, x: &Candidate) {
    if !steps.iter().any(|s| is_busy(s, x)) {
        steps.push(SwitchStep { platform: x.platform.name.clone(), key_label: x.key.label.clone(), reason: "busy".into() });
    }
}

/// 按现在的用法和开关，还能用哪些 Key。
fn allowed_now(st: &ProxyState) -> HashSet<i64> {
    let list = st.pool.get().map_err(Into::into).and_then(|c| select::load(&c)).unwrap_or_default();
    list.into_iter().map(|x| x.key.id).collect()
}

/// 可以用的 Key、大桥自己的 Key，以及单独用时选中的叫什么。
fn prepare(st: &ProxyState) -> AppResult<(Vec<Candidate>, String, Option<String>)> {
    let c = st.pool.get()?;
    let only = choice::only(&c)?.map(|x| choice::name(&c, x)).transpose()?;
    Ok((select::load(&c)?, config::local_key(&c)?, only))
}

fn note_expired(st: &ProxyState, plan: &[(Candidate, String)]) -> Vec<SwitchStep> {
    let now = now_ms();
    let late: Vec<&Candidate> = plan.iter().map(|(x, _)| x).filter(|x| !x.key.expired_noted && x.key.expired(now)).collect();
    // 一把能用的都没有时，也谈不上“换到”
    if late.is_empty() || !plan.iter().any(|(x, _)| x.key.usable(now)) {
        return vec![];
    }
    let Ok(c) = st.pool.get() else { return vec![] };
    late.into_iter()
        .filter(|x| keys::note_expired(&c, &x.key).unwrap_or(false))
        .map(|x| SwitchStep { platform: x.platform.name.clone(), key_label: x.key.label.clone(), reason: "expired".into() })
        .collect()
}

/// 轮到它时再看一眼：可能刚被别的请求标成休息，或被用户删掉、换掉。
fn still_usable(st: &ProxyState, x: &Candidate) -> bool {
    let Ok(c) = st.pool.get() else { return false };
    keys::get(&c, x.key.id).is_ok_and(|k| k.api_key == x.key.api_key && k.usable(now_ms()))
}

/// 请求本身有问题：把平台的说明还给用户（去掉 Key）。
fn pass_error(st: &ProxyState, api: Api, x: &Candidate, f: &Fail) -> Response {
    if api == Api::Chat || x.platform.is_claude() {
        let raw = st.clean(&String::from_utf8_lossy(&f.body), x);
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            return (StatusCode::from_u16(f.status).unwrap_or(StatusCode::BAD_REQUEST), Json(v)).into_response();
        }
    }
    let text = st.clean(&f.text(), x);
    error_reply(f.status, if text.is_empty() { "平台说这个请求有问题，但没有说明原因" } else { &text })
}

#[allow(clippy::too_many_arguments)]
fn deliver(
    st: &Arc<ProxyState>,
    stop: CancellationToken,
    api: Api,
    x: Candidate,
    model: String,
    reply: Reply,
    mut meter: Meter,
    hide_usage: bool,
    mut rec: Rec,
    seat: Seat,
) -> Response {
    rec.r.status_code = Some(200);
    let claude_platform = x.platform.is_claude();
    let opened = match reply {
        Reply::Whole(v, raw) => {
            rec.r.result = "ok".into();
            meter.see(&v);
            count(&mut rec, &meter);
            return match api {
                Api::Claude if !claude_platform => Json(openai_response_to_claude(&v)).into_response(),
                Api::Responses => Json(chat_response_to_responses(&v, &model)).into_response(),
                _ => ([("content-type", "application/json")], raw).into_response(),
            };
        }
        Reply::Stream(o) => o,
    };
    let mode = match api {
        Api::Chat => Mode::Chat,
        Api::Claude if claude_platform => Mode::Claude,
        Api::Claude => Mode::ToClaude(StreamConverter::new(model.clone(), 0)),
        Api::Responses => Mode::ToResponses(ResponsesStreamConverter::new(model.clone(), 0)),
    };
    let st = st.clone();
    let body: Body = stream::relay(opened, mode, stop, meter, hide_usage, move |end, meter| {
        count(&mut rec, &meter);
        rec.r.result = match end {
            Ending::Ok => "ok",
            Ending::Cancelled => "cancelled",
            Ending::Stopped => "interrupted",
            Ending::Broken(b) => {
                let f = Fail::from(b);
                st.failed(&x, &model, f.kind, &f.text(), api.kind(), false);
                "interrupted"
            }
        }
        .into();
        drop(rec); // 写入记录
        drop(seat); // 说完了，让下一个用
    });
    ([("content-type", "text/event-stream"), ("cache-control", "no-cache")], body).into_response()
}

fn count(rec: &mut Rec, m: &Meter) {
    let (n, guessed) = m.total();
    rec.r.tokens += n;
    rec.r.tokens_estimated = guessed;
}

fn human(ms: i64) -> String {
    let s = (ms + 999) / 1000;
    match s {
        0..=59 => format!("{s} 秒"),
        60..=3599 => format!("{} 分钟", (s + 59) / 60),
        _ => {
            let m = (s + 59) / 60;
            if m % 60 == 0 { format!("{} 小时", m / 60) } else { format!("{} 小时 {} 分钟", m / 60, m % 60) }
        }
    }
}

/// 一把都没成功时，告诉用户为什么、多久能好。返回（状态码，说明，多少秒后再来）。
fn explain(st: &ProxyState, plan: &[(Candidate, String)], failures: &[(SwitchStep, Kind)]) -> (u16, String, Option<u64>) {
    let now = now_ms();
    let conn = st.pool.get().ok();
    // 每把没失效的 Key 还要等多久
    let waits: Vec<i64> = plan
        .iter()
        .filter_map(|(x, _)| {
            let k = keys::get(conn.as_deref()?, x.key.id).ok().filter(|k| k.enabled && k.status != "invalid" && !k.expired(now))?;
            let platform = st.breakers.remaining(x.platform.id, Instant::now()).as_millis() as i64;
            Some(k.rest_ms(now).max(platform))
        })
        .collect();
    let Some(soonest) = waits.into_iter().min() else {
        let late = plan.iter().any(|(x, _)| x.key.expired(now));
        let text = if late { "所有 Key 都过期或失效了，请打开大桥改日期或换一把" } else { "所有 Key 都失效了，请在大桥里更换 Key 或点“重新测试”" };
        return (503, text.into(), None);
    };
    if soonest > 0 {
        let secs = (soonest as u64).div_ceil(1000);
        return (503, format!("所有 Key 都在休息，最早 {} 后恢复", human(soonest)), Some(secs));
    }
    if failures.is_empty() {
        return (503, "平台正在恢复，请过几秒再试".into(), Some(3));
    }
    if failures.iter().all(|(_, k)| *k == Kind::ModelMissing) {
        return (404, "平台说没有这个模型，请在大桥里检查平台的默认模型".into(), None);
    }
    let why: Vec<String> = failures.iter().map(|(s, k)| format!("{} {}：{}", s.platform, s.key_label, reason_zh(*k))).collect();
    (503, format!("试过的平台都没有成功（{}）", why.join("；")), None)
}

/// 单独用的那个没成功：说清楚它怎么了，以及为什么没有换别的。
fn explain_one(st: &ProxyState, name: &str, failures: &[(SwitchStep, Kind)]) -> (u16, String, Option<u64>) {
    if let Ok(Some(s)) = st.stopped() {
        let wait = s.until.map(|t| ((t - now_ms()).max(1) as u64).div_ceil(1000));
        return (503, s.say(), wait);
    }
    let Some((_, k)) = failures.last() else {
        return (503, format!("{name} 正在恢复，请过几秒再试。{}", stop::WHY), Some(3));
    };
    let what = match k {
        Kind::RateLimit { .. } => " 请求太多",
        Kind::Quota { .. } => " 用完了",
        Kind::Invalid => " 的 Key 失效了",
        Kind::Forbidden => " 拒绝了请求",
        Kind::ModelMissing => " 没有这个模型，请在大桥里检查它的默认模型",
        Kind::Timeout => " 太久没有回应",
        Kind::Network => " 连不上",
        Kind::Server | Kind::BadRequest => " 出错了",
    };
    (if *k == Kind::ModelMissing { 404 } else { 503 }, format!("{name}{what}。{}", stop::WHY), None)
}

fn reason_zh(k: Kind) -> &'static str {
    match k {
        Kind::RateLimit { .. } => "限流",
        Kind::Quota { .. } => "额度用完",
        Kind::Invalid => "Key 失效",
        Kind::Forbidden => "被拒绝",
        Kind::ModelMissing => "没有这个模型",
        Kind::Server => "平台出错",
        Kind::Timeout => "超时",
        Kind::Network => "连不上",
        Kind::BadRequest => "请求有问题",
    }
}

/// 手动测试一把 Key：用默认模型说一句“hi”，按结果更新状态。返回结果代号，ok 表示可用。
pub async fn test_key(st: &ProxyState, key_id: i64) -> AppResult<&'static str> {
    let x = {
        let c = st.pool.get()?;
        let key = keys::get(&c, key_id)?;
        let platform = platforms::get(&c, key.platform_id)?;
        if platform.model.is_empty() {
            return msg("请先选默认模型，再测试");
        }
        Candidate { platform, key, soon: None }
    };
    let model = x.platform.model.clone();
    let mut body = json!({"model":model,"max_tokens":16,"messages":[{"role":"user","content":"hi"}]});
    let started = now_ms();
    let mut seat = st.lanes.squeeze_in(key_id);
    let wait = Duration::from_secs(45);
    let r = tokio::time::timeout(wait, attempt(st, &x, outbound_headers(&HeaderMap::new(), &x, ""), &mut body, false))
        .await
        .unwrap_or_else(|_| Err(Fail::new(Kind::Timeout)));
    // 别的请求正在用它，挤不进去：Key 没问题，不改它的状态
    if r.as_ref().err().is_some_and(|f| at_once(&mut seat, f)) {
        return Ok("rate_limit");
    }
    // 用户主动测试：先清掉旧状态，再记这次的结果
    let kind = r.as_ref().err().map(|f| f.kind);
    if !kind.is_some_and(|k| k.is_platform_wide() || k == Kind::BadRequest) {
        let c = st.pool.get()?;
        if keys::get(&c, key_id).is_ok_and(|k| k.api_key == x.key.api_key) {
            keys::reset(&c, key_id)?;
        }
    }
    match r {
        Ok(reply) => {
            if let Reply::Whole(v, _) = reply {
                let mut m = Meter::new(&body);
                m.see(&v);
                st.count_tokens(m.total().0);
            }
            st.breakers.force_close(x.platform.id);
            st.succeeded(&x, &model, started, InboundKind::OpenAi, false);
            Ok("ok")
        }
        Err(f) => {
            st.count_tokens(f.tokens());
            st.failed(&x, &model, f.kind, &f.text(), InboundKind::OpenAi, false);
            Ok(f.kind.code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_time() {
        for (ms, want) in [(1, "1 秒"), (59_000, "59 秒"), (60_000, "1 分钟"), (61_000, "2 分钟"), (3_600_000, "1 小时"), (5_400_000, "1 小时 30 分钟")] {
            assert_eq!(human(ms), want);
        }
    }
}
