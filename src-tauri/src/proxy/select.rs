//! 选 Key 的顺序。每次请求都从头排一遍，前面的不能用才轮到后面的：
//!
//! 1. 用户点了“先用这个”的平台或 Key；是平台时，它的几把 Key 之间按第 2、3 条排。
//! 2. 7 天内到期的：谁先到期谁先用，同一天到期的轮流。两种用法都一样。
//! 3. 其他的按设置来。轮着用：跨平台交错（甲1、乙1、甲2……），从上次用过的下一把开始绕圈；
//!    用完再换：按列表从上到下。
//!
//! 轮流时，同一段对话接着用上次那把（`same`），新对话才换下一把。

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::Connection;

use crate::error::AppResult;
use crate::store::keys::{self, PlatformKey};
use crate::store::pin::Pin;
use crate::store::platforms::{self, Platform};
use crate::store::{expiry, now_ms};

/// 一个可以试的选项。
#[derive(Clone, Debug)]
pub struct Candidate {
    pub platform: Platform,
    pub key: PlatformKey,
    /// 快到期时是到期那天；不快到期是 None
    pub soon: Option<NaiveDate>,
}

/// 每把 Key 上次是第几个被试的。几把轮流时，从它们当中最近试过的下一把开始。
#[derive(Default)]
pub struct Last {
    count: u64,
    at: HashMap<i64, u64>,
}

impl Last {
    pub fn set(&mut self, key_id: i64) {
        self.count += 1;
        self.at.insert(key_id, self.count);
    }
}

/// 所有启用平台的启用 Key，按列表顺序（平台 → Key）。包括正在休息和失效的。
pub fn load(c: &Connection) -> AppResult<Vec<Candidate>> {
    let all = keys::list_all(c)?;
    let now = expiry::wall(now_ms());
    let mut out = Vec::new();
    for p in platforms::list(c)?.into_iter().filter(|p| p.enabled) {
        for k in all.iter().filter(|k| k.platform_id == p.id && k.enabled) {
            out.push(Candidate { platform: p.clone(), soon: expiry::soon(&k.expiry, now), key: k.clone() });
        }
    }
    Ok(out)
}

/// 排出本次尝试的先后顺序。
pub fn order(list: Vec<Candidate>, strategy: &str, last: &Last, pin: Option<Pin>, same: Option<i64>) -> Vec<Candidate> {
    let (first, others): (Vec<_>, Vec<_>) = list.into_iter().partition(|x| match pin {
        Some(Pin::Platform(id)) => x.platform.id == id,
        Some(Pin::Key(id)) => x.key.id == id,
        None => false,
    });
    [by_rule(first, strategy, last, same), by_rule(others, strategy, last, same)].concat()
}

/// 快到期的在前，其他的在后。
fn by_rule(list: Vec<Candidate>, strategy: &str, last: &Last, same: Option<i64>) -> Vec<Candidate> {
    let mut soon: BTreeMap<NaiveDate, Vec<Candidate>> = BTreeMap::new();
    let mut other = Vec::new();
    for x in list {
        match x.soon {
            Some(d) => soon.entry(d).or_default().push(x),
            None => other.push(x),
        }
    }
    let mut out: Vec<Candidate> = soon.into_values().flat_map(|same_day| take_turns(same_day, last, same)).collect();
    out.extend(if strategy == "drain" { other } else { take_turns(other, last, same) });
    out
}

fn take_turns(list: Vec<Candidate>, last: &Last, same: Option<i64>) -> Vec<Candidate> {
    // 每把 Key 在自己平台里排第几：先按这个排，再按平台顺序（稳定排序保持原顺序）
    let mut nth = HashMap::new();
    let mut ranked: Vec<(usize, Candidate)> = list
        .into_iter()
        .map(|c| {
            let n = nth.entry(c.platform.id).or_insert(0usize);
            *n += 1;
            (*n, c)
        })
        .collect();
    ranked.sort_by_key(|(n, _)| *n);
    let mut out: Vec<Candidate> = ranked.into_iter().map(|(_, c)| c).collect();
    let newest = out.iter().enumerate().filter_map(|(i, c)| Some((last.at.get(&c.key.id)?, i))).max();
    if let Some((_, i)) = newest {
        let len = out.len();
        out.rotate_left((i + 1) % len);
    }
    if let Some(i) = out.iter().position(|c| Some(c.key.id) == same) {
        out[..=i].rotate_right(1);
    }
    out
}

/// 去掉 Gemini 等平台在模型名前加的 `models/`。
fn bare(m: &str) -> &str {
    let m = m.trim();
    m.strip_prefix("models/").unwrap_or(m)
}

pub fn is_auto(model: &str) -> bool {
    model.trim().is_empty() || model.trim().eq_ignore_ascii_case("auto")
}

/// 这个平台该用什么模型名；None 表示它没有这个模型。
pub fn model_for(p: &Platform, asked: &str) -> Option<String> {
    if is_auto(asked) {
        return Some(p.model.trim().to_string()).filter(|m| !m.is_empty());
    }
    p.all_models().into_iter().find(|m| bare(m).eq_ignore_ascii_case(bare(asked))).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{platforms::NewPlatform, test_pool};

    /// 按“平台名、几把 Key”建好数据。
    fn setup(c: &mut Connection, all: &[(&str, &str)]) {
        for (name, ks) in all {
            let id = platforms::create(c, &NewPlatform { name: (*name).into(), api_url: "https://a.com".into(), ..Default::default() }).unwrap();
            keys::add_many(c, id, ks, "zh").unwrap();
        }
    }
    fn find(c: &Connection, k: &str) -> PlatformKey {
        keys::list_all(c).unwrap().into_iter().find(|x| x.api_key.ends_with(k)).unwrap()
    }
    fn day(n: u64) -> String {
        (expiry::wall(now_ms()).date() + chrono::Days::new(n)).to_string()
    }
    fn names(c: &Connection, strategy: &str, last: &Last, pin: Option<Pin>) -> Vec<String> {
        order(load(c).unwrap(), strategy, last, pin, None).iter().map(|x| x.key.api_key[5..].to_string()).collect()
    }
    const BOTH: [&str; 2] = ["rotate", "drain"];

    #[test]
    fn rotate_interleaves_and_continues_after_last() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2\naaaaaa3"), ("乙", "bbbbbb1"), ("丙", "cccccc1\ncccccc2")]);
        let mut last = Last::default();
        assert_eq!(names(&c, "rotate", &last, None), ["a1", "b1", "c1", "a2", "c2", "a3"]);
        last.set(find(&c, "a2").id);
        assert_eq!(names(&c, "drain", &last, None), ["a1", "a2", "a3", "b1", "c1", "c2"], "用完再换不看上次用到哪");
        last.set(find(&c, "b1").id);
        assert_eq!(names(&c, "rotate", &last, None), ["c1", "a2", "c2", "a3", "a1", "b1"]);
        let mut gone = Last::default();
        gone.set(999);
        assert_eq!(names(&c, "rotate", &gone, None)[0], "a1", "上次那把已删除就从头来");
        assert!(order(vec![], "rotate", &last, None, None).is_empty());
    }

    #[test]
    fn earliest_expiry_goes_first_in_both_ways() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")]);
        for (k, e) in [("a1", expiry::NEVER), ("a2", &day(5)), ("b1", &day(2)), ("b2", &day(8))] {
            keys::set_expiry(&c, find(&c, k).id, e).unwrap();
        }
        for s in BOTH {
            let mut last = Last::default();
            for used in ["", "b1", "a2", "b1"] {
                if !used.is_empty() {
                    last.set(find(&c, used).id);
                }
                assert_eq!(names(&c, s, &last, None)[..2], ["b1", "a2"], "{s}：谁先到期谁先用，用过也不换");
            }
            assert_eq!(names(&c, s, &last, None)[2..], ["a1", "b2"], "{s}：剩 8 天和长期有效的都算其他");
        }
    }

    #[test]
    fn same_day_takes_turns_in_both_ways() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")]);
        for (k, e) in [("a1", day(4)), ("a2", day(3)), ("b1", format!("{} 23:59", day(3))), ("b2", day(0))] {
            keys::set_expiry(&c, find(&c, k).id, &e).unwrap();
        }
        for s in BOTH {
            let mut last = Last::default();
            assert_eq!(names(&c, s, &last, None), ["b2", "a2", "b1", "a1"], "{s}");
            last.set(find(&c, "a2").id);
            assert_eq!(names(&c, s, &last, None), ["b2", "b1", "a2", "a1"], "{s}：同一天的换下一把");
            // 中间用过别的日期的，也接着轮
            last.set(find(&c, "b2").id);
            last.set(find(&c, "a1").id);
            assert_eq!(names(&c, s, &last, None), ["b2", "b1", "a2", "a1"], "{s}");
            last.set(find(&c, "b1").id);
            assert_eq!(names(&c, s, &last, None), ["b2", "a2", "b1", "a1"], "{s}：轮回来");
        }
    }

    #[test]
    fn pinned_goes_before_everything() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1"), ("乙", "bbbbbb1\nbbbbbb2\nbbbbbb3"), ("丙", "cccccc1")]);
        keys::set_expiry(&c, find(&c, "c1").id, &day(1)).unwrap();
        for s in BOTH {
            let mut last = Last::default();
            let pin = Some(Pin::Key(find(&c, "b2").id));
            assert_eq!(names(&c, s, &last, pin)[..2], ["b2", "c1"], "{s}：指定的比快到期的还靠前");
            last.set(find(&c, "b2").id);
            assert_eq!(names(&c, s, &last, pin)[0], "b2", "{s}：一直先用它");
        }
        // 指定平台：先是它的几把，里面按设置排
        let pin = Some(Pin::Platform(find(&c, "b1").platform_id));
        let mut last = Last::default();
        last.set(find(&c, "b1").id);
        assert_eq!(names(&c, "rotate", &last, pin), ["b2", "b3", "b1", "c1", "a1"]);
        assert_eq!(names(&c, "drain", &last, pin), ["b1", "b2", "b3", "c1", "a1"]);
        // 里面也是快到期的先用
        keys::set_expiry(&c, find(&c, "b3").id, &day(6)).unwrap();
        for s in BOTH {
            assert_eq!(names(&c, s, &Last::default(), pin), ["b3", "b1", "b2", "c1", "a1"], "{s}");
        }
    }

    #[test]
    fn same_talk_keeps_its_key_when_taking_turns() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")]);
        let go = |c: &Connection, s: &str, pin, k: &str| -> Vec<String> {
            order(load(c).unwrap(), s, &Last::default(), pin, Some(find(c, k).id)).iter().map(|x| x.key.api_key[5..].to_string()).collect()
        };
        assert_eq!(go(&c, "rotate", None, "a2"), ["a2", "a1", "b1", "b2"], "它在前，别的顺序不变");
        assert_eq!(go(&c, "drain", None, "a2")[0], "a1", "用完再换照旧从上往下");
        let pin = Some(Pin::Platform(find(&c, "b1").platform_id));
        assert_eq!(go(&c, "rotate", pin, "a2")[..2], ["b1", "b2"], "指定的更靠前");
        assert_eq!(go(&c, "rotate", pin, "b2")[..2], ["b2", "b1"]);
        keys::set_expiry(&c, find(&c, "b1").id, &day(2)).unwrap();
        assert_eq!(go(&c, "rotate", None, "a2")[..2], ["b1", "a2"], "快到期的更靠前");
    }

    #[test]
    fn model_matching() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let mk = |model: &str| {
            let id = platforms::create(&c, &NewPlatform { name: "甲".into(), api_url: "https://a.com".into(), model: model.into(), models: vec!["models/Gem-1".into()], ..Default::default() }).unwrap();
            platforms::get(&c, id).unwrap()
        };
        let p = mk("m1");
        assert_eq!(model_for(&p, "AUTO").as_deref(), Some("m1"));
        assert_eq!(model_for(&p, "").as_deref(), Some("m1"));
        assert_eq!(model_for(&p, "gem-1").as_deref(), Some("models/Gem-1"));
        assert_eq!(model_for(&p, "gem"), None);
        assert_eq!(model_for(&mk(" "), "auto"), None, "没选默认模型就不能用 auto");
    }
}
