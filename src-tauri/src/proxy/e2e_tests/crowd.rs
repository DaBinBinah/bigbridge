//! 同时来很多请求：平台一次只肯接几个时，换别的或排队，不让好好的 Key 休息。

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use super::*;
use crate::store::choice::Only;

const A: &str = "sk-crowd-aaaaaa1";
const B: &str = "sk-crowd-bbbbbb1";
const TOO_MANY: &str = r#"{"error":{"message":"Too Many Requests"}}"#;

/// 只能同时接 `fit` 个的平台，每个要做 `took` 毫秒。
struct Narrow {
    fake: Fake,
    now: Arc<AtomicUsize>,
    /// 拒绝了几个
    refused: Arc<AtomicUsize>,
    done: Arc<AtomicUsize>,
}

struct Out(Arc<AtomicUsize>);
impl Drop for Out {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

async fn narrow(fit: usize, took: u64) -> Narrow {
    let [now, refused, done] = [(); 3].map(|_| Arc::new(AtomicUsize::new(0)));
    let (n, r, d) = (now.clone(), refused.clone(), done.clone());
    let app = Router::new().fallback(move |body: Bytes| {
        let (n, r, d) = (n.clone(), r.clone(), d.clone());
        async move {
            let stream = serde_json::from_slice::<Value>(&body).unwrap()["stream"] == true;
            let mine = n.fetch_add(1, SeqCst);
            let out = Out(n);
            let mut reply = Response::new(Body::empty());
            reply.headers_mut().insert("content-type", HeaderValue::from_static("application/json"));
            if mine >= fit {
                r.fetch_add(1, SeqCst);
                *reply.status_mut() = StatusCode::TOO_MANY_REQUESTS;
                *reply.body_mut() = Body::from(TOO_MANY);
            } else if stream {
                reply.headers_mut().insert("content-type", HeaderValue::from_static("text/event-stream"));
                let parts = [delta("一"), delta("二"), STOP.to_string(), DONE.to_string()];
                let s = futures::stream::iter(parts).enumerate().then(move |(i, p)| {
                    let _hold = &out;
                    async move {
                        tokio::time::sleep(Duration::from_millis(if i == 1 { took } else { 0 })).await;
                        Ok::<_, std::io::Error>(p)
                    }
                });
                *reply.body_mut() = Body::from_stream(s);
            } else {
                tokio::time::sleep(Duration::from_millis(took)).await;
                d.fetch_add(1, SeqCst);
                let Reply::Plain(_, _, text) = ok("好") else { unreachable!() };
                *reply.body_mut() = Body::from(text);
            }
            reply
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    Narrow { fake: Fake { url, inner: Arc::default() }, now, refused, done }
}

impl Bed {
    async fn many(&self, n: usize) -> Vec<(u16, String)> {
        futures::future::join_all((0..n).map(|_| self.chat("auto"))).await
    }
    fn id(&self, k: &str) -> i64 {
        self.key(k).id
    }
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..300 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("等了 3 秒还没等到");
}

#[tokio::test]
async fn just_one_queues_instead_of_stopping() {
    let p = narrow(2, 120).await;
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    bed.state.set_strategy("one").unwrap();
    assert!(bed.many(5).await.iter().all(|r| r.0 == 200), "5 个都成功");
    assert_eq!(p.done.load(SeqCst), 5);
    assert_eq!((bed.key(A).status.as_str(), bed.key(A).cooldown_streak), ("ok", 0), "Key 没有休息");
    assert!(bed.state.stopped().unwrap().is_none(), "主页不显示停下");
    let (running, limit) = bed.state.lanes.look(bed.id(A));
    assert_eq!(running, 0, "都让出来了");
    assert!(limit.is_some_and(|n| n <= 2), "{limit:?}");
    // 记住了，下一次不再多发
    let before = p.refused.load(SeqCst);
    assert!(bed.many(5).await.iter().all(|r| r.0 == 200));
    assert_eq!(p.refused.load(SeqCst), before);
    // 等到自己的位置不算换过 Key
    assert!(bed.records().iter().all(|r| r.result == "ok" && r.switches.is_empty()));
}

#[tokio::test]
async fn others_help_out_and_then_back_to_the_first() {
    let (p, g) = (narrow(1, 300).await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    bed.platform("乙", &g, "m", &[B]);
    bed.state.set_strategy("drain").unwrap();
    let t = std::time::Instant::now();
    assert!(bed.many(3).await.iter().all(|r| r.0 == 200));
    assert!(t.elapsed() < Duration::from_millis(900), "有别的就不排队");
    assert_eq!((p.done.load(SeqCst), g.seen().len()), (1, 2));
    assert_eq!(bed.key(A).status, "ok");
    let moved: Vec<_> = bed.records().into_iter().filter(|r| r.platform == "乙").collect();
    assert_eq!(moved.len(), 2);
    assert!(moved.iter().all(|r| r.switches.len() == 1 && r.switches[0].reason == "busy" && r.switches[0].platform == "甲"));
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!((p.done.load(SeqCst), g.seen().len()), (2, 2), "空出来就回到第一个");
}

/// 一起来的全被拒绝、或者平台明说是每分钟太多：照旧休息，不会一直排队。
#[tokio::test]
async fn really_too_often_still_rests() {
    let f = Fake::start().await;
    f.script(A, vec![err(429, json!({"error":{"message":"Too Many Requests"}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.state.set_strategy("one").unwrap();
    for (code, text) in bed.many(3).await {
        assert!(code == 503 && text.contains("甲 请求太多，正在休息"), "{code} {text}");
    }
    assert_eq!(bed.key(A).status, "cooling");
    assert!(f.seen().len() <= 5, "没有反复去试：{}", f.seen().len());

    let f = Fake::start().await;
    f.script(A, vec![Reply::Hang, err(429, json!({"error":{"message":"Rate limit reached: requests per minute"}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.state.set_strategy("one").unwrap();
    tokio::select! {
        _ = bed.chat("auto") => panic!("它不会回"),
        _ = async {
            until(|| f.seen().len() == 1).await;
            assert_eq!(bed.chat("auto").await.0, 503);
        } => {}
    }
    assert_eq!((bed.key(A).status.as_str(), f.seen().len()), ("cooling", 2));
}

#[tokio::test]
async fn waiting_too_long_says_so_and_keeps_the_key() {
    let p = narrow(1, 1500).await;
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    bed.state.set_strategy("one").unwrap();
    bed.state.set_queue_time(Duration::from_millis(300));
    let all = bed.many(2).await;
    let (code, text) = all.iter().find(|r| r.0 != 200).unwrap();
    assert!(*code == 503 && text.contains("甲 正在忙") && text.contains("所以没有换别的"), "{text}");
    assert_eq!(all.iter().filter(|r| r.0 == 200).count(), 1, "正在说的不受影响");
    assert_eq!(bed.key(A).status, "ok");
    assert!(bed.records().iter().any(|r| r.result == "busy"));
}

/// 边收边发的回答，说完或者软件断开，才算空出来。
#[tokio::test]
async fn a_streaming_answer_holds_its_place() {
    let p = narrow(1, 400).await;
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    bed.state.set_strategy("one").unwrap();
    let ask = || bed.chat_stream("/v1/chat/completions", json!({"model":"auto","stream":true,"messages":[]}));
    let (a, b) = tokio::join!(ask(), ask());
    for (code, text, broken) in [a, b] {
        assert!(code == 200 && !broken && text.contains('二') && text.contains("[DONE]"), "{code} {text}");
    }
    assert_eq!(bed.state.lanes.look(bed.id(A)), (0, Some(1)));
    // 说到一半软件断开、排队时软件断开
    let p = narrow(1, 60_000).await;
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    let ask = || bed.chat_stream("/v1/chat/completions", json!({"model":"auto","stream":true,"messages":[]}));
    let _ = tokio::time::timeout(Duration::from_millis(400), async { tokio::join!(ask(), ask()) }).await;
    until(|| bed.state.lanes.look(bed.id(A)).0 == 0 && p.now.load(SeqCst) == 0).await;
    assert_eq!(bed.key(A).status, "ok");
}

/// 排队时换了用法，不能跑到没选的平台；关了平台就不再等它。
#[tokio::test]
async fn changing_your_mind_while_queued() {
    let (p, q) = (narrow(1, 700).await, narrow(1, 700).await);
    let bed = Bed::new().await;
    let a = bed.platform("甲", &p.fake, "m", &[A]);
    bed.platform("乙", &q.fake, "m", &[B]);
    bed.state.set_strategy("drain").unwrap();
    let change = async {
        until(|| p.now.load(SeqCst) == 1 && q.now.load(SeqCst) == 1).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        bed.state.set_strategy("one").unwrap();
        bed.state.choose(Only::Platform(a)).unwrap();
    };
    let (all, _) = tokio::join!(bed.many(4), change);
    assert!(all.iter().all(|r| r.0 == 200));
    assert_eq!((p.done.load(SeqCst), q.done.load(SeqCst)), (3, 1), "改了以后排队的都等甲");
}

#[tokio::test]
async fn testing_a_busy_key_does_not_rest_it() {
    let p = narrow(1, 500).await;
    let bed = Bed::new().await;
    bed.platform("甲", &p.fake, "m", &[A]);
    let test = async {
        until(|| p.now.load(SeqCst) == 1).await;
        crate::proxy::forward::test_key(&bed.state, bed.id(A)).await.unwrap()
    };
    let (r, said) = tokio::join!(bed.chat("auto"), test);
    assert_eq!((r.0, said, bed.key(A).status.as_str()), (200, "rate_limit", "ok"));
}
