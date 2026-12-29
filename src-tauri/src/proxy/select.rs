//! 选 Key 的顺序。每次请求都从头排一遍，前面的不能用才轮到后面的：
//!
//! - 轮流用：7 天内到期的在前，谁先到期谁先用，同一天到期的轮流；其他的跨平台交错
//!   （甲1、乙1、甲2……），从上次用过的下一把开始绕圈。
//! - 用完再换：严格按列表从上到下，快到期的不插队。
//! - 单独用：只留选中的平台（或那一把 Key），从上到下，别的一概不碰。

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::Connection;

use crate::error::AppResult;
use crate::store::choice::{self, Only};
use crate::store::keys::{self, PlatformKey};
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

/// 这种用法里可以用的 Key，按列表顺序（平台 → Key）。包括正在休息和失效的，不包括关着的。
pub fn load(c: &Connection) -> AppResult<Vec<Candidate>> {
    let all = keys::list_all(c)?;
    let one = choice::strategy(c)? == "one";
    let only = choice::only(c)?;
    let now = expiry::wall(now_ms());
    let mut out = Vec::new();
    for p in platforms::list(c)?.into_iter().filter(|p| p.enabled) {
        for k in all.iter().filter(|k| k.platform_id == p.id && k.enabled) {
            if one && only != Some(Only::Platform(p.id)) && only != Some(Only::Key(k.id)) {
                continue;
            }
            out.push(Candidate { platform: p.clone(), soon: expiry::soon(&k.expiry, now), key: k.clone() });
        }
    }
    Ok(out)
}

/// 排出本次尝试的先后顺序。`list` 按列表从上到下。
pub fn order(list: Vec<Candidate>, strategy: &str, last: &Last) -> Vec<Candidate> {
    if strategy != "rotate" {
        return list;
    }
    let mut soon: BTreeMap<NaiveDate, Vec<Candidate>> = BTreeMap::new();
    let mut other = Vec::new();
    for x in list {
        match x.soon {
            Some(d) => soon.entry(d).or_default().push(x),
            None => other.push(x),
        }
    }
    let mut out: Vec<Candidate> = soon.into_values().flat_map(|same_day| take_turns(same_day, last)).collect();
    out.extend(take_turns(other, last));
    out
}

fn take_turns(list: Vec<Candidate>, last: &Last) -> Vec<Candidate> {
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
    fn names(c: &Connection, strategy: &str, last: &Last) -> Vec<String> {
        order(load(c).unwrap(), strategy, last).iter().map(|x| x.key.api_key[5..].to_string()).collect()
    }

    #[test]
    fn rotate_interleaves_and_continues_after_last() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2\naaaaaa3"), ("乙", "bbbbbb1"), ("丙", "cccccc1\ncccccc2")]);
        let mut last = Last::default();
        assert_eq!(names(&c, "rotate", &last), ["a1", "b1", "c1", "a2", "c2", "a3"]);
        last.set(find(&c, "a2").id);
        assert_eq!(names(&c, "drain", &last), ["a1", "a2", "a3", "b1", "c1", "c2"], "用完再换不看上次用到哪");
        last.set(find(&c, "b1").id);
        assert_eq!(names(&c, "rotate", &last), ["c1", "a2", "c2", "a3", "a1", "b1"]);
        let mut gone = Last::default();
        gone.set(999);
        assert_eq!(names(&c, "rotate", &gone)[0], "a1", "上次那把已删除就从头来");
        assert!(order(vec![], "rotate", &last).is_empty());
    }

    #[test]
    fn earliest_expiry_goes_first_only_when_taking_turns() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")]);
        for (k, e) in [("a1", expiry::NEVER), ("a2", &day(5)), ("b1", &day(2)), ("b2", &day(8))] {
            keys::set_expiry(&c, find(&c, k).id, e).unwrap();
        }
        let mut last = Last::default();
        for used in ["", "b1", "a2", "b1"] {
            if !used.is_empty() {
                last.set(find(&c, used).id);
            }
            assert_eq!(names(&c, "rotate", &last)[..2], ["b1", "a2"], "谁先到期谁先用，用过也不换");
        }
        assert_eq!(names(&c, "rotate", &last)[2..], ["a1", "b2"], "剩 8 天和长期有效的都算其他");
        assert_eq!(names(&c, "drain", &last), ["a1", "a2", "b1", "b2"], "用完再换：不插队");
    }

    #[test]
    fn same_day_takes_turns() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")]);
        for (k, e) in [("a1", day(4)), ("a2", day(3)), ("b1", format!("{} 23:59", day(3))), ("b2", day(0))] {
            keys::set_expiry(&c, find(&c, k).id, &e).unwrap();
        }
        let s = "rotate";
        let mut last = Last::default();
        assert_eq!(names(&c, s, &last), ["b2", "a2", "b1", "a1"]);
        last.set(find(&c, "a2").id);
        assert_eq!(names(&c, s, &last), ["b2", "b1", "a2", "a1"], "同一天的换下一把");
        // 中间用过别的日期的，也接着轮
        last.set(find(&c, "b2").id);
        last.set(find(&c, "a1").id);
        assert_eq!(names(&c, s, &last), ["b2", "b1", "a2", "a1"]);
        last.set(find(&c, "b1").id);
        assert_eq!(names(&c, s, &last), ["b2", "a2", "b1", "a1"], "轮回来");
    }

    #[test]
    fn one_leaves_out_everything_else() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        setup(&mut c, &[("甲", "aaaaaa1"), ("乙", "bbbbbb1\nbbbbbb2\nbbbbbb3"), ("丙", "cccccc1")]);
        keys::set_expiry(&c, find(&c, "c1").id, &day(1)).unwrap();
        keys::set_expiry(&c, find(&c, "b3").id, &day(1)).unwrap();
        let b = find(&c, "b2");
        choice::set(&c, "one", Some(b.platform_id)).unwrap();
        let mut last = Last::default();
        last.set(find(&c, "b1").id);
        assert_eq!(names(&c, "one", &last), ["b1", "b2", "b3"], "从上到下，快到期的也不插队");
        choice::choose(&c, Only::Key(b.id)).unwrap();
        assert_eq!(names(&c, "one", &last), ["b2"]);
        keys::update(&c, b.id, None, Some(false)).unwrap();
        assert!(names(&c, "one", &last).is_empty(), "关了也不换别的");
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
