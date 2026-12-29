//! 5.3 节“Key 怎么用”的每条规则和例子，都发真的请求来测。

use super::more::day;
use super::*;
use crate::store::choice::{self, Only};
use crate::store::set_clock_offset;

const A: &str = "sk-pick-aaaaaaa1";
const B: &str = "sk-pick-bbbbbbb1";
const C: &str = "sk-pick-ccccccc1";
const D: &str = "sk-pick-ddddddd1";

fn used_up() -> Reply {
    err(402, json!({"error":{"message":"Insufficient balance"}}))
}

impl Bed {
    /// 发几次请求，返回每次最后是哪把 Key 回答的。
    async fn answered(&self, f: &Fake, times: usize) -> Vec<String> {
        let mut out = vec![];
        for _ in 0..times {
            assert_eq!(self.chat("auto").await.0, 200);
            out.push(f.keys_used().pop().unwrap());
        }
        out
    }
    fn using(&self) -> Option<String> {
        self.state.current().unwrap().map(|x| x.key.api_key)
    }
    fn only(&self) -> Option<Only> {
        choice::only(&self.pool.get().unwrap()).unwrap()
    }
    fn stopped(&self) -> Option<&'static str> {
        self.state.stopped().unwrap().map(|s| s.reason)
    }
    /// 任务书里的例子：列表从上到下是 A、B、C，C 后天到期。
    fn abc(&self, f: &Fake) -> [i64; 3] {
        let ids = [("甲", A), ("乙", B), ("丙", C)].map(|(name, k)| self.platform(name, f, "m", &[k]));
        self.expiry(C, &day(2));
        ids
    }
    /// 恢复：平台说好了，休息也到点了。
    fn back(&self, f: &Fake, k: &str) {
        f.script(k, vec![ok("好")]);
        self.expire_cooldown(k);
    }
}

#[tokio::test]
async fn example_take_turns() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.abc(&f);
    assert_eq!(bed.using().unwrap(), C);
    assert_eq!(bed.answered(&f, 3).await, [C, C, C], "快到期的先用");
    f.script(C, vec![used_up()]);
    assert_eq!(bed.answered(&f, 4).await, [A, B, A, B], "它不能用了，另外两把轮流");
    bed.back(&f, C);
    assert_eq!(bed.using().unwrap(), C, "主页跟着变");
    assert_eq!(bed.answered(&f, 2).await, [C, C], "恢复后又先用它");
}

#[tokio::test]
async fn example_use_up_first() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.abc(&f);
    bed.state.set_strategy("drain").unwrap();
    assert_eq!(bed.answered(&f, 2).await, [A, A], "快到期的不插队");
    f.script(A, vec![used_up()]);
    assert_eq!(bed.answered(&f, 2).await, [B, B]);
    let rest = bed.key(A).cooldown_until.unwrap() - store::now_ms();
    assert!((3_590_000..=3_600_000).contains(&rest), "额度用完休息 1 小时：{rest}");
    f.script(B, vec![err(429, rate_limited())]);
    assert_eq!(bed.answered(&f, 2).await, [C, C]);
    let rest = bed.key(B).cooldown_until.unwrap() - store::now_ms();
    assert!((50_000..=60_000).contains(&rest), "请求太多先休息 60 秒：{rest}");
    assert_eq!(bed.using().unwrap(), C);
    bed.back(&f, A);
    assert_eq!(bed.using().unwrap(), A, "主页跟着变");
    assert_eq!(bed.answered(&f, 2).await, [A, A], "A 恢复后，下一次请求回到 A");
}

#[tokio::test]
async fn example_just_one() {
    let (f, g) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &g, "m", &[A]);
    let b = bed.platform("乙", &f, "m", &[B]);
    bed.platform("丙", &g, "m", &[C]);
    bed.expiry(C, &day(2));
    bed.state.set_strategy("one").unwrap();
    bed.state.choose(Only::Platform(b)).unwrap();
    assert_eq!(bed.answered(&f, 3).await, [B, B, B]);
    assert_eq!(bed.stopped(), None);
    f.script(B, vec![used_up()]);
    for n in 0..3 {
        let (code, headers, text) = bed.post("/v1/chat/completions", json!({"model":"auto","messages":[]})).await;
        assert_eq!(code, 503);
        assert!(text.contains("乙 用完了。你选了单独用，所以没有换别的"), "{text}");
        assert!(headers.contains_key("retry-after"), "第 {n} 次");
    }
    assert_eq!((bed.stopped(), bed.using()), (Some("quota"), None));
    assert_eq!(f.seen().len(), 4, "停下以后不再去试它");
    assert!(g.seen().is_empty(), "一次请求都没有发到 A 和 C");
    bed.back(&f, B);
    assert_eq!(bed.stopped(), None);
    assert_eq!(bed.answered(&f, 1).await, [B], "恢复后自动接着用");
    // 改成轮流用
    bed.state.set_strategy("rotate").unwrap();
    assert_eq!(bed.answered(&g, 1).await, [C]);
}

/// 用完、休息、过期、失效、关闭、出错，都不换到别的平台，并说清楚原因。
#[tokio::test]
async fn just_one_never_moves_on_and_says_why() {
    let cases: [(&str, Reply, Option<&str>); 6] = [
        ("甲 用完了", used_up(), Some("quota")),
        ("甲 请求太多，正在休息", err(429, rate_limited()), Some("rate_limit")),
        ("甲 的 Key 失效了", err(401, json!({"error":{"message":"bad key"}})), Some("invalid")),
        ("甲 拒绝了请求，正在休息", err(403, json!({"error":{"message":"region not allowed"}})), Some("forbidden")),
        ("甲 出错了", err(500, json!({"error":{"message":"oops"}})), None),
        ("甲 没有这个模型", err(404, json!({"error":{"message":"The model `m` does not exist","code":"model_not_found"}})), None),
    ];
    for (want, reply, reason) in cases {
        let (f, g) = (Fake::start().await, Fake::start().await);
        f.script(A, vec![reply]);
        let bed = Bed::new().await;
        let a = bed.platform("甲", &f, "m", &[A]);
        bed.platform("乙", &g, "m", &[B]);
        bed.state.set_strategy("one").unwrap();
        assert_eq!(bed.only(), Some(Only::Platform(a)));
        let (code, text) = bed.chat("auto").await;
        assert!(code >= 400 && text.contains(want) && text.contains("所以没有换别的"), "{want}：{code} {text}");
        assert_eq!(bed.stopped(), reason, "{want}");
        assert!(g.seen().is_empty(), "{want}");
    }
    // 过期、关闭、没有 Key、没有这个模型：一次都不发
    let (f, g) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    let a = bed.platform("甲", &f, "m", &[A]);
    bed.platform("乙", &g, "other", &[B]);
    bed.state.set_strategy("one").unwrap();
    let say = async |model: &str, want: &str| {
        let (code, text) = bed.chat(model).await;
        assert!(code >= 400 && text.contains(want) && text.contains("所以没有换别的"), "{want}：{code} {text}");
    };
    say("other", "甲 没有模型“other”").await;
    bed.expiry(A, &day(-1));
    say("auto", "甲 过期了").await;
    bed.expiry(A, "");
    let on = |v| platforms::update(&bed.pool.get().unwrap(), a, &PlatformPatch { enabled: Some(v), ..Default::default() }).unwrap();
    on(false);
    say("auto", "甲 关着").await;
    on(true);
    keys::delete(&bed.pool.get().unwrap(), bed.key(A).id).unwrap();
    say("auto", "甲 里没有 Key").await;
    assert!(f.seen().is_empty() && g.seen().is_empty());
}

/// 连续出错后平台要休息：单独用也只是停下。
#[tokio::test]
async fn just_one_stops_when_the_platform_keeps_failing() {
    let (f, g) = (Fake::start().await, Fake::start().await);
    f.script(A, vec![err(500, json!({"error":{"message":"oops"}}))]);
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A]);
    bed.platform("乙", &g, "m", &[B]);
    bed.state.set_strategy("one").unwrap();
    for _ in 0..5 {
        assert_eq!(bed.chat("auto").await.0, 503);
    }
    assert_eq!((bed.stopped(), f.seen().len()), (Some("error"), 4));
    assert!(bed.chat("auto").await.1.contains("甲 出错了，正在休息。你选了单独用"));
    assert!(g.seen().is_empty());
}

#[tokio::test]
async fn just_one_goes_through_its_own_keys_or_only_one_key() {
    let (f, g) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &g, "m", &[D]);
    let b = bed.platform("乙", &f, "m", &[A, B, C]);
    bed.expiry(C, &day(1));
    // 刚切过来时选中正在用的
    assert_eq!(bed.answered(&f, 1).await, [C]);
    bed.state.set_strategy("one").unwrap();
    assert_eq!(bed.only(), Some(Only::Platform(b)));
    f.script(A, vec![ok("1"), used_up()]);
    assert_eq!(bed.answered(&f, 3).await, [A, B, B], "从上到下，用完一把换下一把");
    // 只用这把
    bed.state.choose(Only::Key(bed.key(C).id)).unwrap();
    assert_eq!(bed.answered(&f, 2).await, [C, C]);
    f.script(C, vec![used_up()]);
    let (code, text) = bed.chat("auto").await;
    assert!(code == 503 && text.contains("乙 小号 2 用完了。"), "{text}");
    assert_eq!(f.keys_used().pop().unwrap(), C, "同一个平台的另外两把也不用");
    // 再点一下，恢复成都能用
    bed.state.choose(Only::Platform(b)).unwrap();
    assert_eq!(bed.answered(&f, 1).await, [B]);
    assert!(g.seen().is_empty());
}

/// 拖动或点“排到最前”以后，下一次请求就按新的顺序。
#[tokio::test]
async fn new_order_works_on_the_next_request() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    let [a, b, c] = bed.abc(&f);
    bed.state.set_strategy("drain").unwrap();
    assert_eq!(bed.answered(&f, 1).await, [A]);
    platforms::reorder(&mut bed.pool.get().unwrap(), &[c, a, b]).unwrap();
    assert_eq!(bed.using().unwrap(), C);
    assert_eq!(bed.answered(&f, 2).await, [C, C]);
    platforms::reorder(&mut bed.pool.get().unwrap(), &[b, c, a]).unwrap();
    assert_eq!(bed.answered(&f, 1).await, [B]);
}

#[tokio::test]
async fn ways_order_and_choice_survive_restart() {
    let f = Fake::start().await;
    let mut bed = Bed::new().await;
    let [a, b, c] = bed.abc(&f);
    platforms::reorder(&mut bed.pool.get().unwrap(), &[b, a, c]).unwrap();
    for (way, want) in [("rotate", C), ("drain", B), ("one", A)] {
        bed.state.set_strategy(way).unwrap();
        if way == "one" {
            bed.state.choose(Only::Platform(a)).unwrap();
        }
        bed = bed.restart().await;
        assert_eq!(choice::strategy(&bed.pool.get().unwrap()).unwrap(), way);
        assert_eq!(platforms::list(&bed.pool.get().unwrap()).unwrap().iter().map(|p| p.id).collect::<Vec<_>>(), [b, a, c]);
        assert_eq!(bed.answered(&f, 2).await, [want, want], "{way}");
    }
    assert_eq!(bed.only(), Some(Only::Platform(a)));
    // 选中的平台删了：换回上一次的用法
    platforms::delete(&bed.pool.get().unwrap(), a).unwrap();
    let bed = bed.restart().await;
    assert_eq!(bed.answered(&f, 1).await, [B], "回到用完再换");
    assert_eq!(choice::notice(&bed.pool.get().unwrap()).unwrap().unwrap().name, "甲", "没看过的提示，重启后还在");
}

#[tokio::test]
async fn same_day_keys_take_turns() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A, B, C, D]);
    for (k, n) in [(A, 3), (B, 2), (C, 2)] {
        bed.expiry(k, &day(n));
    }
    assert_eq!(bed.answered(&f, 4).await, [B, C, B, C]);
}

/// 长期有效的和还剩 8 天的都不算快到期。电脑过了 0 点，过期的也不再用。
#[tokio::test]
async fn only_seven_days_counts_as_soon() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A, B, C]);
    bed.expiry(B, "never");
    bed.expiry(C, &day(8));
    assert_eq!(bed.answered(&f, 4).await, [A, B, C, A]);
    bed.expiry(C, &day(0));
    assert_eq!(bed.answered(&f, 2).await, [C, C]);
    set_clock_offset(24 * 3600 * 1000);
    let after = bed.answered(&f, 2).await;
    set_clock_offset(0);
    assert!(!after.contains(&C.to_string()), "{after:?}");
}

#[tokio::test]
async fn closed_expired_invalid_and_resting_keys_are_never_picked() {
    for way in ["rotate", "drain", "one"] {
        let f = Fake::start().await;
        f.script(B, vec![err(401, json!({"error":{"message":"bad key"}}))]);
        f.script(C, vec![used_up()]);
        let bed = Bed::new().await;
        bed.platform("甲", &f, "m", &[A, B, C, D]);
        bed.state.set_strategy(way).unwrap();
        keys::update(&bed.pool.get().unwrap(), bed.key(A).id, None, Some(false)).unwrap();
        assert_eq!(bed.answered(&f, 4).await, [D, D, D, D], "{way}");
        let tried = f.keys_used();
        for (k, n) in [(A, 0), (B, 1), (C, 1)] {
            assert_eq!(tried.iter().filter(|x| *x == k).count(), n, "{way} {k}");
        }
        bed.expiry(D, &day(-1));
        assert_eq!(bed.chat("auto").await.0, 503, "{way}：过期的也不能用");
    }
}

#[tokio::test]
async fn named_model_is_sorted_only_among_platforms_that_have_it() {
    for way in ["rotate", "drain"] {
        let (f, g) = (Fake::start().await, Fake::start().await);
        let bed = Bed::new().await;
        bed.state.set_strategy(way).unwrap();
        bed.platform("甲", &f, "big", &[A]);
        bed.platform("乙", &g, "small", &[B, C]);
        bed.expiry(A, &day(1));
        for _ in 0..3 {
            assert_eq!(bed.chat("small").await.0, 200);
            assert_eq!(bed.chat("auto").await.0, 200);
        }
        assert_eq!(f.keys_used(), [A, A, A], "{way}：没有 small 的平台，快到期也不去");
        let want = if way == "drain" { [B, B, B] } else { [B, C, B] };
        assert_eq!(g.keys_used(), want, "{way}：中间夹着别的请求，也照样接着轮");
        // 有这个模型的平台里，快到期的照样按这种用法排
        bed.expiry(C, &day(2));
        bed.chat("small").await;
        assert_eq!(g.keys_used().pop().unwrap(), if way == "drain" { B } else { C }, "{way}");
    }
}
