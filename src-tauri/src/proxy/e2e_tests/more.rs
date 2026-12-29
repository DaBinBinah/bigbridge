use super::*;
use crate::proxy::probe::{probe, Input, Outcome};
use crate::store::{expiry, now_ms, set_clock_offset, tokens};

const DAY: i64 = 24 * 3600 * 1000;

/// 从今天起第 n 天的日期。
pub fn day(n: i64) -> String {
    (expiry::wall(now_ms()).date() + chrono::Duration::days(n)).to_string()
}

impl Bed {
    pub fn expiry(&self, raw: &str, e: &str) {
        let id = self.key(raw).id;
        keys::set_expiry(&self.pool.get().unwrap(), id, e).unwrap();
    }
    fn totals(&self) -> tokens::Totals {
        tokens::totals(&self.pool.get().unwrap()).unwrap()
    }
}

fn with_usage(text: &str, input: i64, output: i64) -> Reply {
    let body = json!({"id":"x","choices":[{"index":0,"message":{"role":"assistant","content":text},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output}});
    Reply::Plain(200, vec![], body.to_string())
}
fn usage_part(input: i64, output: i64) -> String {
    format!("data: {}\n\n", json!({"id":"x","choices":[],"usage":{"prompt_tokens":input,"completion_tokens":output}}))
}

// ---------- 有效期 ----------

const A: &str = "sk-exp-aaaaaaaa01";
const B: &str = "sk-exp-bbbbbbbb02";

#[tokio::test]
async fn expired_key_is_skipped_and_noted_once() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &[A, B]);
    bed.expiry(A, &day(0));
    set_clock_offset(DAY);
    for _ in 0..3 {
        assert_eq!(bed.chat("auto").await.0, 200);
    }
    assert_eq!(f.keys_used(), [B, B, B], "过期的一次都不能用");
    let r = bed.records();
    let first = &r[2].switches;
    assert_eq!((first.len(), first[0].reason.as_str(), first[0].key_label.as_str()), (1, "expired", "主号"));
    assert!(r[0].switches.is_empty() && r[1].switches.is_empty(), "只记一次，不然每条都写着过期");
    // 改了日期马上能用
    bed.expiry(A, &day(30));
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(f.keys_used().last().unwrap(), A);
    set_clock_offset(0);
}

#[tokio::test]
async fn key_stops_at_midnight_without_restart() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &[A, B]);
    bed.expiry(A, &day(0));
    bed.chat("auto").await;
    set_clock_offset(DAY);
    bed.chat("auto").await;
    set_clock_offset(0);
    assert_eq!(f.keys_used(), [A, B], "最后一天还能用，过了 0 点换下一把");
}

#[tokio::test]
async fn all_expired_has_clear_message() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.expiry(A, &day(-1));
    let (status, text) = bed.chat("auto").await;
    assert_eq!(status, 503);
    assert!(text.contains("过期"), "{text}");
    assert!(f.seen().is_empty());
}

#[tokio::test]
async fn expiring_soon_is_used_first_rests_and_comes_back() {
    for way in ["drain", "rotate"] {
        let f = Fake::start().await;
        f.script(B, vec![ok("1"), err_retry(429, 60, rate_limited()), ok("2")]);
        let bed = Bed::new().await;
        bed.strategy(way);
        bed.platform("甲", &f, "m", &[A, B]);
        bed.expiry(B, &day(3));
        for _ in 0..3 {
            assert_eq!(bed.chat("auto").await.0, 200);
        }
        assert_eq!(f.keys_used(), [B, B, A, A], "{way}：快到期的先用，休息时用别的");
        bed.expire_cooldown(B);
        bed.chat("auto").await;
        assert_eq!(f.keys_used().last().unwrap(), B, "{way}：休息好了又先用它");
    }
}

// ---------- Token ----------

#[tokio::test]
async fn reported_tokens_are_recorded_and_survive_clear() {
    let f = Fake::start().await;
    f.script(A, vec![with_usage("好", 30, 12)]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.chat("auto").await;
    bed.post("/v1/messages", json!({"model":"auto","max_tokens":9,"messages":[{"role":"user","content":"hi"}]})).await;
    let r = bed.records();
    assert_eq!((r[0].tokens, r[0].tokens_estimated), (42, false));
    assert_eq!(bed.totals().today, 84);
    records::clear(&bed.pool.get().unwrap()).unwrap();
    assert_eq!((bed.totals().today, bed.totals().all), (84, 84), "清空记录不影响总数");
}

#[tokio::test]
async fn missing_usage_is_estimated() {
    let f = Fake::start().await;
    f.script(A, vec![ok("aaaaaaaa")]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.chat("auto").await;
    let r = &bed.records()[0];
    assert!(r.tokens > 0 && r.tokens_estimated);
}

#[tokio::test]
async fn switched_request_is_counted_once() {
    let f = Fake::start().await;
    f.script(A, vec![err(429, rate_limited())]).script(B, vec![with_usage("好", 30, 12)]);
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &[A, B]);
    bed.chat("auto").await;
    assert_eq!(bed.records().len(), 1);
    assert_eq!((bed.records()[0].tokens, bed.totals().today), (42, 42));
}

#[tokio::test]
async fn stream_usage_is_counted_and_hidden_unless_asked() {
    let f = Fake::start().await;
    f.script(A, vec![Reply::Stream(vec![delta("你好"), STOP.into(), usage_part(100, 7), DONE.into()], false)]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    let (_, text, broken) = bed.chat_stream("/v1/chat/completions", stream_body()).await;
    assert!(!broken && text.contains("你好") && text.contains("[DONE]"));
    assert!(!text.contains("\"usage\""), "软件没要用量，不多给一段：{text}");
    let r = bed.wait_records(1).await;
    assert_eq!((r[0].tokens, r[0].tokens_estimated), (107, false));
    assert_eq!(f.seen()[0].body["stream_options"]["include_usage"], true);

    let mut asks = stream_body();
    asks["stream_options"] = json!({"include_usage": true});
    let (_, text, _) = bed.chat_stream("/v1/chat/completions", asks).await;
    assert!(text.contains("\"usage\""), "软件自己要的就给它");
    assert_eq!(bed.wait_records(2).await.len(), 2);
    assert_eq!(bed.totals().today, 214);
}

#[tokio::test]
async fn interrupted_stream_still_counts() {
    let f = Fake::start().await;
    f.script(A, vec![Reply::Stream(vec![delta("aaaaaaaa")], true)]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.chat_stream("/v1/chat/completions", stream_body()).await;
    let r = bed.wait_records(1).await;
    assert_eq!(r[0].result, "interrupted");
    assert!(r[0].tokens > 0 && r[0].tokens_estimated);
}

#[tokio::test]
async fn platform_that_rejects_usage_option_is_remembered() {
    let f = Fake::start().await;
    let good = Reply::Stream(vec![delta("好"), STOP.into(), DONE.into()], false);
    let no = err(400, json!({"error":{"message":"Unrecognized request argument supplied: stream_options"}}));
    f.script(A, vec![no, good]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    for n in 1..=2 {
        let (s, text, _) = bed.chat_stream("/v1/chat/completions", stream_body()).await;
        assert!(s == 200 && text.contains("好"), "用户感觉不到：{s} {text}");
        assert_eq!(bed.wait_records(n).await.len(), n);
    }
    let sent: Vec<bool> = f.seen().iter().map(|s| s.body.get("stream_options").is_some()).collect();
    assert_eq!(sent, [true, false, false], "第二次就不再带了");
    assert_eq!(bed.key(A).status, "ok", "不怪 Key");
}

// ---------- 自动测试 ----------

pub fn models(ids: &[&str]) -> Reply {
    let data: Vec<Value> = ids.iter().map(|i| json!({"id":i})).collect();
    Reply::Plain(200, vec![], json!({"data":data}).to_string())
}
pub fn html(status: u16) -> Reply {
    Reply::Plain(status, vec![], "<html>not found</html>".into())
}

async fn try_it(bed: &Bed, url: &str, format: &str, asked: &[&str]) -> Outcome {
    let i = Input { api_url: url.into(), key: A.into(), format: format.into(), models: asked.iter().map(|m| m.to_string()).collect() };
    probe(&bed.state, i).await.unwrap()
}

#[tokio::test]
async fn probe_adds_v1_and_picks_a_chat_model() {
    let f = Fake::start().await;
    f.script("/v1/models", vec![models(&["bge-m3", "big", "small-free"])]);
    let bed = Bed::new().await;
    let root = f.url.trim_end_matches("/v1");
    let r = try_it(&bed, root, "unknown", &[]).await;
    assert!(r.ok, "{r:?}");
    assert_eq!((r.api_url.as_str(), r.format, r.model.as_str(), r.models.len()), (f.url.as_str(), "openai", "small-free", 3));
    assert!(bed.records().is_empty(), "测试不算进记录");
    assert!(bed.totals().today > 0, "用掉的 Token 算进总数");
    // 粘贴内容里写了模型就用那个
    assert_eq!(try_it(&bed, &f.url, "openai", &["big"]).await.model, "big");
}

#[tokio::test]
async fn probe_keeps_address_that_does_not_use_v1() {
    let f = Fake::start().await;
    f.script("/v1/models", vec![html(404)]).script("/v1/chat/completions", vec![html(404)]);
    f.script("/models", vec![models(&["m"])]);
    let bed = Bed::new().await;
    let root = f.url.trim_end_matches("/v1");
    let r = try_it(&bed, root, "openai", &[]).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(f.seen().last().unwrap().path, "/chat/completions");
    // 存下来以后真的能用
    let c = bed.pool.get().unwrap();
    let id = platforms::create(&c, &NewPlatform { name: "甲".into(), api_url: r.api_url, format: r.format.into(), model: r.model, ..Default::default() }).unwrap();
    drop(c);
    keys::add_many(&mut bed.pool.get().unwrap(), id, A, "zh").unwrap();
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(f.seen().last().unwrap().path, "/chat/completions");
}

#[tokio::test]
async fn probe_finds_claude_format() {
    let f = Fake::start().await;
    f.script("/v1/chat/completions", vec![html(404)]);
    f.script("/v1/messages", vec![Reply::Plain(200, vec![], json!({"type":"message","role":"assistant","content":[{"type":"text","text":"hi"}]}).to_string())]);
    f.script("/v1/models", vec![models(&["claude-x"])]);
    let bed = Bed::new().await;
    let r = try_it(&bed, &f.url, "unknown", &[]).await;
    assert_eq!((r.ok, r.format, r.model.as_str()), (true, "claude", "claude-x"), "{r:?}");
}

#[tokio::test]
async fn probe_explains_failures_without_the_key() {
    let f = Fake::start().await;
    let bad = err(401, json!({"error":{"message":format!("Invalid API Key {A}")}}));
    f.script(A, vec![bad]);
    let bed = Bed::new().await;
    let r = try_it(&bed, &f.url, "unknown", &["m"]).await;
    assert_eq!((r.ok, r.reason.as_str()), (false, "invalid"));
    assert!(!r.detail.contains(A), "{}", r.detail);

    // 模型列表拿不到，也没写模型：请用户填
    f.script(A, vec![html(404)]);
    assert_eq!(try_it(&bed, &f.url, "openai", &[]).await.reason, "need_model");
    // 限流也说明 Key 是对的，要能区分
    f.script(A, vec![err(429, rate_limited())]);
    assert_eq!(try_it(&bed, &f.url, "openai", &["m"]).await.reason, "rate_limit");
    // 网站连不上
    assert_eq!(try_it(&bed, "http://127.0.0.1:9/v1", "unknown", &["m"]).await.reason, "network");
    assert!(bed.key_count() == 0, "没通过时什么都不保存");
}

#[tokio::test]
async fn key_goes_only_to_the_given_site() {
    let (mine, other) = (Fake::start().await, Fake::start().await);
    // 网站想把请求转去别处：不能跟过去，Key 会漏
    let to = Reply::Plain(307, vec![("location", format!("{}/chat/completions", other.url))], "{}".into());
    mine.script(A, vec![to]);
    let bed = Bed::new().await;
    assert!(!try_it(&bed, &mine.url, "unknown", &["m"]).await.ok);
    bed.platform("别的", &other, "m", &[B]);
    assert!(!mine.seen().is_empty());
    assert!(other.seen().iter().all(|s| s.key != A), "Key 被带到别的网站了");
}

impl Bed {
    fn key_count(&self) -> usize {
        keys::list_all(&self.pool.get().unwrap()).unwrap().len()
    }
}
