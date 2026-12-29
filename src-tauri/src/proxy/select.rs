//! 选 Key 的顺序。
//!
//! - 轮着用：跨平台交错排（甲1、乙1、甲2……），从上次用过的下一把开始绕圈。
//! - 用完再换：按列表从上到下，永远用最靠前的可用 Key。

use rusqlite::Connection;

use crate::error::AppResult;
use crate::store::keys::{self, PlatformKey};
use crate::store::platforms::{self, Platform};

/// 一个可以试的选项。
#[derive(Clone, Debug)]
pub struct Candidate {
    pub platform: Platform,
    pub key: PlatformKey,
}

/// 所有启用平台的启用 Key，按列表顺序（平台 → Key）。包括正在休息和失效的。
pub fn load(c: &Connection) -> AppResult<Vec<Candidate>> {
    let all = keys::list_all(c)?;
    let mut out = Vec::new();
    for p in platforms::list(c)?.into_iter().filter(|p| p.enabled) {
        for k in all.iter().filter(|k| k.platform_id == p.id && k.enabled) {
            out.push(Candidate { platform: p.clone(), key: k.clone() });
        }
    }
    Ok(out)
}

/// 排出本次尝试的先后顺序。`last`：上次用过的 Key。
pub fn order(list: Vec<Candidate>, strategy: &str, last: Option<i64>) -> Vec<Candidate> {
    if strategy == "drain" {
        return list;
    }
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
            order(load(&c).unwrap(), s, last).iter().map(|x| x.key.api_key[5..].to_string()).collect()
        };
        assert_eq!(names("drain", Some(2)), ["a1", "a2", "a3", "b1", "c1", "c2"]);
        assert_eq!(names("rotate", None), ["a1", "b1", "c1", "a2", "c2", "a3"]);
        let b1 = list.iter().find(|x| x.key.api_key == "bbbbbb1").unwrap().key.id;
        assert_eq!(names("rotate", Some(b1)), ["c1", "a2", "c2", "a3", "a1", "b1"]);
        assert_eq!(names("rotate", Some(999))[0], "a1", "上次那把已删除就从头来");
        assert!(order(vec![], "rotate", Some(1)).is_empty());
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
