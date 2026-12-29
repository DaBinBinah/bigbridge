//! 5.3 节“先用哪一把”的每条规则和例子，都发真的请求来测。

use super::more::day;
use super::*;
use crate::store::pin::{self, Pin};
use crate::store::set_clock_offset;

const A: &str = "sk-pick-aaaaaaa1";
const B: &str = "sk-pick-bbbbbbb1";
const C: &str = "sk-pick-ccccccc1";
const D: &str = "sk-pick-ddddddd1";
const BOTH: [&str; 2] = ["rotate", "drain"];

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
    fn pin_key(&self, raw: &str) {
        self.state.pin(Some(Pin::Key(self.key(raw).id))).unwrap();
    }
    fn pinned(&self) -> Option<Pin> {
        pin::get(&self.pool.get().unwrap()).unwrap()
    }
    fn lost(&self) -> Option<(String, String)> {
        pin::lost(&self.pool.get().unwrap()).unwrap().map(|l| (l.name, l.reason))
    }
    fn using(&self) -> String {
        self.state.current().unwrap().unwrap().key.api_key
    }
}

/// 任务书里的例子：A 明天到期，B 后天，C 大后天。
#[tokio::test]
async fn example_from_the_brief() {
    for way in BOTH {
        let f = Fake::start().await;
        let bed = Bed::new().await;
        bed.strategy(way);
        // 列表顺序故意和到期顺序相反，再加一把长期有效的
        for (name, k) in [("丁", D), ("丙", C), ("乙", B), ("甲", A)] {
            bed.platform(name, &f, "m", &[k]);
        }
        for (k, n) in [(A, 1), (B, 2), (C, 3)] {
            bed.expiry(k, &day(n));
        }
        bed.expiry(D, "never");
        assert_eq!(bed.answered(&f, 3).await, [A, A, A], "{way}：先只用 A");
        f.script(A, vec![used_up()]);
        assert_eq!(bed.answered(&f, 3).await, [B, B, B], "{way}：A 不能用了用 B");
        f.script(B, vec![used_up()]);
        assert_eq!(bed.answered(&f, 3).await, [C, C, C], "{way}：再用 C");
        f.script(C, vec![used_up()]);
        assert_eq!(bed.answered(&f, 2).await, [D, D], "{way}：快到期的都不能用了，才用其他的");

        // 都恢复后，给 C 点“先用这个”
        for k in [A, B, C] {
            f.script(k, vec![ok("好")]);
            bed.expire_cooldown(k);
        }
        bed.pin_key(C);
        assert_eq!(bed.using(), C, "{way}：点完主页马上显示正在用 C");
        assert_eq!(bed.answered(&f, 3).await, [C, C, C], "{way}：先用 C");
        f.script(C, vec![used_up()]);
        assert_eq!(bed.answered(&f, 2).await, [A, A], "{way}：C 不能用了再用 A");
        f.script(A, vec![used_up()]);
        assert_eq!(bed.answered(&f, 2).await, [B, B], "{way}：然后 B");
    }
}

#[tokio::test]
async fn pinned_key_rests_and_comes_back_without_being_cancelled() {
    for way in BOTH {
        let f = Fake::start().await;
        f.script(C, vec![ok("1"), err_retry(429, 60, rate_limited()), ok("2")]);
        let bed = Bed::new().await;
        bed.strategy(way);
        bed.platform("甲", &f, "m", &[A, B, C]);
        bed.pin_key(C);
        assert_eq!(bed.answered(&f, 1).await, [C]);
        assert_eq!(bed.answered(&f, 1).await, [A], "{way}：限流时换别的");
        assert!(bed.pinned().is_some() && bed.lost().is_none(), "{way}：休息不算取消");
        bed.answered(&f, 1).await;
        bed.expire_cooldown(C);
        assert_eq!(bed.answered(&f, 2).await, [C, C], "{way}：恢复后下一次请求就回来");
        // 取消指定，回到平时的顺序
        bed.state.pin(None).unwrap();
        let next = bed.answered(&f, 3).await;
        assert_eq!(next, if way == "drain" { [A, A, A] } else { [A, B, C] }, "{way}");
    }
}

#[tokio::test]
async fn pinned_platform_uses_its_own_keys_by_the_other_rules() {
    let (f, g) = (Fake::start().await, Fake::start().await);
    let bed = Bed::new().await;
    bed.platform("甲", &g, "m", &[D]);
    let id = bed.platform("乙", &f, "m", &[A, B, C]);
    bed.expiry(D, &day(1));
    bed.state.pin(Some(Pin::Platform(id))).unwrap();
    assert_eq!(bed.answered(&f, 4).await, [A, B, C, A], "轮着用：在它的几把里轮");
    bed.strategy("drain");
    assert_eq!(bed.answered(&f, 2).await, [A, A], "用完再换：先用它最上面的");
    bed.expiry(B, &day(5));
    assert_eq!(bed.answered(&f, 2).await, [B, B], "它的几把里也是快到期的先用");
    assert!(g.seen().is_empty(), "别的平台快到期也排在后面");
    for k in [A, B, C] {
        f.script(k, vec![used_up()]);
    }
    assert_eq!(bed.chat("auto").await.0, 200);
    assert_eq!(g.keys_used(), [D], "它全都不能用了才换平台");
}

#[tokio::test]
async fn same_day_keys_take_turns() {
    for way in BOTH {
        let f = Fake::start().await;
        let bed = Bed::new().await;
        bed.strategy(way);
        bed.platform("甲", &f, "m", &[A, B, C, D]);
        for (k, n) in [(A, 3), (B, 2), (C, 2)] {
            bed.expiry(k, &day(n));
        }
        assert_eq!(bed.answered(&f, 4).await, [B, C, B, C], "{way}");
    }
}

#[tokio::test]
async fn others_follow_the_setting() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.platform("甲", &f, "m", &[A, B, C]);
    bed.expiry(B, "never");
    bed.expiry(C, &day(8));
    assert_eq!(bed.answered(&f, 4).await, [A, B, C, A], "默认轮着用");
    bed.strategy("drain");
    f.script(A, vec![ok("1"), used_up(), ok("2")]);
    assert_eq!(bed.answered(&f, 3).await, [A, B, B], "用完再换：最上面的不能用了才换");
    bed.expire_cooldown(A);
    assert_eq!(bed.answered(&f, 2).await, [A, A], "恢复后再回来用");
}

#[tokio::test]
async fn closed_expired_invalid_and_resting_keys_are_never_picked() {
    for way in BOTH {
        let f = Fake::start().await;
        f.script(B, vec![err(401, json!({"error":{"message":"bad key"}}))]);
        f.script(C, vec![used_up()]);
        let bed = Bed::new().await;
        bed.strategy(way);
        bed.platform("甲", &f, "m", &[A, B, C, D]);
        keys::update(&bed.pool.get().unwrap(), bed.key(A).id, None, Some(false)).unwrap();
        // 指定的是失效的那把，也不能拿它去试
        bed.pin_key(B);
        assert_eq!(bed.answered(&f, 4).await, [D, D, D, D], "{way}");
        let tried = f.keys_used();
        for (k, n) in [(A, 0), (B, 1), (C, 1)] {
            assert_eq!(tried.iter().filter(|x| *x == k).count(), n, "{way} {k}");
        }
        assert!(bed.pinned().is_some(), "失效不算过期、关闭或删除");
        bed.expiry(D, &day(-1));
        assert_eq!(bed.chat("auto").await.0, 503, "{way}：过期的也不能用");
    }
}

#[tokio::test]
async fn pin_survives_restart_and_is_dropped_once_expired() {
    let f = Fake::start().await;
    let bed = Bed::new().await;
    bed.strategy("drain");
    bed.platform("甲", &f, "m", &[A, B]);
    bed.expiry(B, &day(0));
    bed.expiry(A, &day(0));
    bed.pin_key(B);
    let bed = bed.restart().await;
    assert_eq!(bed.answered(&f, 2).await, [B, B], "重启后还在");
    bed.expiry(A, "never");
    set_clock_offset(24 * 3600 * 1000);
    assert_eq!(bed.answered(&f, 1).await, [A], "过了 0 点就不用它了");
    set_clock_offset(0);
    assert_eq!((bed.pinned(), bed.lost()), (None, Some(("甲 小号".into(), "expired".into()))));
    let bed = bed.restart().await;
    assert!(bed.lost().is_some(), "没看过的提示，重启后还在");
}

#[tokio::test]
async fn named_model_is_sorted_only_among_platforms_that_have_it() {
    for way in BOTH {
        let (f, g) = (Fake::start().await, Fake::start().await);
        let bed = Bed::new().await;
        bed.strategy(way);
        bed.platform("甲", &f, "big", &[A]);
        bed.platform("乙", &g, "small", &[B, C]);
        bed.expiry(A, &day(1));
        bed.pin_key(A);
        for _ in 0..3 {
            assert_eq!(bed.chat("small").await.0, 200);
            assert_eq!(bed.chat("auto").await.0, 200);
        }
        assert_eq!(f.keys_used(), [A, A, A], "{way}：没有 small 的平台，指定了也不去");
        let want = if way == "drain" { [B, B, B] } else { [B, C, B] };
        assert_eq!(g.keys_used(), want, "{way}：中间夹着别的请求，也照样接着轮");
        // 有这个模型的平台里，指定的和快到期的照样排前面
        bed.expiry(C, &day(2));
        bed.chat("small").await;
        assert_eq!(g.keys_used().pop().unwrap(), C, "{way}");
        bed.pin_key(B);
        bed.chat("small").await;
        assert_eq!(g.keys_used().pop().unwrap(), B, "{way}");
    }
}
