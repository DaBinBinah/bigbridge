//! 选 Key 的顺序。
//!
//! - 轮着用：跨平台交错排（甲1、乙1、甲2……），从上次用过的下一把开始绕圈。
//! - 用完再换：按列表从上到下，永远用最靠前的可用 Key。
//!
//! 两种用法都一样：7 天内到期的先用，它们都不能用了才轮到别的。

use chrono::NaiveDateTime;
use rusqlite::Connection;

use crate::error::AppResult;
use crate::store::keys::{self, PlatformKey};
use crate::store::platforms::{self, Platform};
use crate::store::{expiry, now_ms};

/// 一个可以试的选项。
#[derive(Clone, Debug)]
pub struct Candidate {
    pub platform: Platform,
    pub key: PlatformKey,
    /// 快到期时是停用的时刻；不快到期是 None
    pub soon: Option<NaiveDateTime>,
}

/// 上次试的是哪把。快到期的和其他的分开记，来回切换时各自接着轮。
#[derive(Clone, Copy, Default)]
pub struct Last {
    soon: Option<i64>,
    other: Option<i64>,
}

impl Last {
    pub fn set(&mut self, x: &Candidate) {
        *(if x.soon.is_some() { &mut self.soon } else { &mut self.other }) = Some(x.key.id);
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
pub fn order(list: Vec<Candidate>, strategy: &str, last: Last) -> Vec<Candidate> {
    let (mut soon, other): (Vec<_>, Vec<_>) = list.into_iter().partition(|c| c.soon.is_some());
    if strategy == "drain" {
        // 最早到期的先用；同一天到期的按列表顺序
        soon.sort_by_key(|c| c.soon);
        return [soon, other].concat();
    }
    [take_turns(soon, last.soon), take_turns(other, last.other)].concat()
}

fn take_turns(list: Vec<Candidate>, last: Option<i64>) -> Vec<Candidate> {
    // 每把 Key 在自己平台里排第几：先按这个排，再按平台顺序（稳定排序保持原顺序）
    let mut nth = std::collections::HashMap::new();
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
    if let Some(i) = last.and_then(|id| out.iter().position(|c| c.key.id == id)) {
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

    #[test]
    fn rotate_interleaves_and_continues_after_last() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        for (name, ks) in [("甲", "aaaaaa1\naaaaaa2\naaaaaa3"), ("乙", "bbbbbb1"), ("丙", "cccccc1\ncccccc2")] {
            let id = platforms::create(&c, &NewPlatform { name: name.into(), api_url: "https://a.com".into(), ..Default::default() }).unwrap();
            keys::add_many(&mut c, id, ks, "zh").unwrap();
        }
        let list = load(&c).unwrap();
        let names = |s: &str, last| -> Vec<String> {
            order(load(&c).unwrap(), s, Last { other: last, soon: None }).iter().map(|x| x.key.api_key[5..].to_string()).collect()
        };
        assert_eq!(names("drain", Some(2)), ["a1", "a2", "a3", "b1", "c1", "c2"]);
        assert_eq!(names("rotate", None), ["a1", "b1", "c1", "a2", "c2", "a3"]);
        let b1 = list.iter().find(|x| x.key.api_key == "bbbbbb1").unwrap().key.id;
        assert_eq!(names("rotate", Some(b1)), ["c1", "a2", "c2", "a3", "a1", "b1"]);
        assert_eq!(names("rotate", Some(999))[0], "a1", "上次那把已删除就从头来");
        assert!(order(vec![], "rotate", Last { other: Some(1), soon: None }).is_empty());
    }

    #[test]
    fn expiring_soon_goes_first_in_both_ways() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let day = |n: u64| (expiry::wall(now_ms()).date() + chrono::Days::new(n)).to_string();
        for (name, ks) in [("甲", "aaaaaa1\naaaaaa2"), ("乙", "bbbbbb1\nbbbbbb2")] {
            let id = platforms::create(&c, &NewPlatform { name: name.into(), api_url: "https://a.com".into(), ..Default::default() }).unwrap();
            keys::add_many(&mut c, id, ks, "zh").unwrap();
        }
        let id = |k: &str| keys::list_all(&c).unwrap().into_iter().find(|x| x.api_key.ends_with(k)).unwrap().id;
        keys::set_expiry(&c, id("a2"), &day(5)).unwrap();
        keys::set_expiry(&c, id("b1"), &day(2)).unwrap();
        keys::set_expiry(&c, id("b2"), &day(8)).unwrap();
        keys::set_expiry(&c, id("a1"), expiry::NEVER).unwrap();
        let names = |s: &str, last: Last| -> Vec<String> {
            order(load(&c).unwrap(), s, last).iter().map(|x| x.key.api_key[5..].to_string()).collect()
        };
        assert_eq!(names("drain", Last::default()), ["b1", "a2", "a1", "b2"], "最早到期的先用");
        assert_eq!(names("rotate", Last::default()), ["a2", "b1", "a1", "b2"]);
        let list = load(&c).unwrap();
        let mut last = Last::default();
        last.set(list.iter().find(|x| x.key.api_key.ends_with("a2")).unwrap());
        assert_eq!(names("rotate", last), ["b1", "a2", "a1", "b2"], "快到期的几把之间轮流");
        last.set(list.iter().find(|x| x.key.api_key.ends_with("a1")).unwrap());
        assert_eq!(names("rotate", last), ["b1", "a2", "b2", "a1"], "两组各自接着轮");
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
