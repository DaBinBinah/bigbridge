//! “Key 怎么用”：轮流用（rotate）、用完再换（drain）、单独用（one），全软件只有一个。
//! 单独用时还要记住选的是哪个平台或哪把 Key。都存在本机，重启后还在。

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{config, keys, now_ms, platforms, together};
use crate::error::{msg, AppResult};

pub const ALL: [&str; 3] = ["rotate", "drain", "one"];
const STRATEGY: &str = "strategy";
/// 切到单独用之前是哪种用法；选中的平台被删时换回去
const BEFORE: &str = "strategyBefore";
const ONLY: &str = "only";
const NOTICE: &str = "notice";

/// 单独用选中的那个。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Only {
    Platform(i64),
    Key(i64),
}

/// 软件自己改了用法，在主页说一声，用户看过后清掉。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    /// moved（旧版指定的平台排到了最上面）| deleted（单独用的平台被删了）
    pub kind: String,
    pub name: String,
    /// 现在是哪种用法
    pub strategy: String,
}

fn read<T: serde::de::DeserializeOwned>(c: &Connection, name: &str) -> AppResult<Option<T>> {
    Ok(config::get_value(c, name)?.and_then(|v| serde_json::from_str(&v).ok()))
}

fn save(c: &Connection, name: &str, v: &impl Serialize) -> AppResult<()> {
    config::set_value(c, name, &serde_json::to_string(v).unwrap_or_default())
}

fn clear(c: &Connection, name: &str) -> AppResult<()> {
    c.execute("DELETE FROM app_config WHERE key = ?1", [name])?;
    Ok(())
}

pub fn strategy(c: &Connection) -> AppResult<String> {
    let v = config::get_value(c, STRATEGY)?.unwrap_or_default();
    Ok(ALL.iter().find(|x| **x == v).unwrap_or(&ALL[0]).to_string())
}

pub fn notice(c: &Connection) -> AppResult<Option<Notice>> {
    read(c, NOTICE)
}

/// 用户看过提示了。
pub fn seen(c: &Connection) -> AppResult<()> {
    clear(c, NOTICE)
}

/// 换一种用法。切到单独用时，选中现在正在用的平台 `using`。
pub fn set(c: &Connection, to: &str, using: Option<i64>) -> AppResult<()> {
    if !ALL.contains(&to) {
        return msg("没有这种用法");
    }
    together(c, || {
        let old = strategy(c)?;
        if to == old {
            return Ok(());
        }
        clear(c, ONLY)?;
        if to == "one" {
            config::set_value(c, BEFORE, &old)?;
            if let Some(id) = using {
                save(c, ONLY, &Only::Platform(id))?;
            }
        }
        config::set_value(c, STRATEGY, to)
    })
}

/// 单独用时换成选中另一个。
pub fn choose(c: &Connection, to: Only) -> AppResult<()> {
    if platform_of(c, to)?.is_none() {
        return msg("它已经不在了");
    }
    save(c, ONLY, &to)
}

/// 单独用选中的是谁；不是单独用时返回 None。还没选过，就选列表里第一个能用的。
pub fn only(c: &Connection) -> AppResult<Option<Only>> {
    if strategy(c)? != "one" {
        return Ok(None);
    }
    if let Some(x) = read(c, ONLY)? {
        if platform_of(c, x)?.is_some() {
            return Ok(Some(x));
        }
    }
    let (all, now) = (keys::list_all(c)?, now_ms());
    let first = platforms::list(c)?.into_iter().find(|p| p.enabled && all.iter().any(|k| k.platform_id == p.id && k.usable(now)));
    let Some(p) = first else { return Ok(None) };
    let x = Only::Platform(p.id);
    save(c, ONLY, &x)?;
    Ok(Some(x))
}

/// 它（或它所在的）平台；已经不在了返回 None。
pub fn platform_of(c: &Connection, x: Only) -> AppResult<Option<i64>> {
    let (sql, id) = match x {
        Only::Platform(id) => ("SELECT id FROM platforms WHERE id = ?1", id),
        Only::Key(id) => ("SELECT platform_id FROM platform_keys WHERE id = ?1", id),
    };
    Ok(c.query_row(sql, [id], |r| r.get(0)).optional()?)
}

/// 界面上叫什么：平台名，或“平台名 备注”。
pub fn name(c: &Connection, x: Only) -> AppResult<String> {
    let (sql, id) = match x {
        Only::Platform(id) => ("SELECT name FROM platforms WHERE id = ?1", id),
        Only::Key(id) => ("SELECT p.name || ' ' || k.label FROM platform_keys k JOIN platforms p ON p.id = k.platform_id WHERE k.id = ?1", id),
    };
    Ok(c.query_row(sql, [id], |r| r.get(0)).optional()?.unwrap_or_default())
}

/// 删平台前叫一声：删的正好是单独用的那个，就换回上一次的用法。
pub fn deleting_platform(c: &Connection, id: i64) -> AppResult<()> {
    let Some(x) = only(c)? else { return Ok(()) };
    if platform_of(c, x)? != Some(id) {
        return Ok(());
    }
    let name = name(c, Only::Platform(id))?;
    let back = config::get_value(c, BEFORE)?.filter(|v| v == "drain").unwrap_or_else(|| "rotate".into());
    set(c, &back, None)?;
    save(c, NOTICE, &Notice { kind: "deleted".into(), name, strategy: back })
}

/// 删 Key 前叫一声：删的正好是“只用这把”的那把，就改成它的平台里的都能用。
pub fn deleting_key(c: &Connection, id: i64) -> AppResult<()> {
    match (only(c)?, platform_of(c, Only::Key(id))?) {
        (Some(x), Some(p)) if x == Only::Key(id) => save(c, ONLY, &Only::Platform(p)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_pool;

    /// 甲（1、2 两把 Key）和乙（一把 Key）。
    fn two(c: &mut Connection) -> (i64, i64, Vec<i64>) {
        let mut mk = |name: &str, ks: &str| {
            let new = platforms::NewPlatform { name: name.into(), api_url: "https://a.com".into(), ..Default::default() };
            let id = platforms::create(c, &new).unwrap();
            keys::add_many(c, id, ks, "zh").unwrap();
            id
        };
        let (a, b) = (mk("甲", "sk-aaaaaa1\nsk-aaaaaa2"), mk("乙", "sk-bbbbbb1"));
        let ids = keys::list_all(c).unwrap().iter().map(|k| k.id).collect();
        (a, b, ids)
    }

    #[test]
    fn choosing_one_starts_with_the_platform_in_use() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        assert_eq!(strategy(&c).unwrap(), "rotate");
        set(&c, "one", None).unwrap();
        assert_eq!(only(&c).unwrap(), None, "一个平台都没有");
        let (a, b, k) = two(&mut c);
        keys::update(&c, k[0], None, Some(false)).unwrap();
        keys::update(&c, k[1], None, Some(false)).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Platform(b)), "没有正在用的，选列表里第一个能用的");
        keys::update(&c, k[0], None, Some(true)).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Platform(b)), "选好了就不自己变");
        choose(&c, Only::Key(k[1])).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Key(k[1])), "关着的也是它");
        set(&c, "one", Some(a)).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Key(k[1])), "本来就是单独用，再点一下不变");
        set(&c, "drain", None).unwrap();
        assert_eq!(only(&c).unwrap(), None);
        set(&c, "one", Some(b)).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Platform(b)));
        assert!(choose(&c, Only::Key(999)).is_err() && set(&c, "别的", None).is_err());
    }

    #[test]
    fn deleting_the_chosen_one() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let (a, b, k) = two(&mut c);
        for before in ["drain", "rotate"] {
            set(&c, before, None).unwrap();
            set(&c, "one", Some(a)).unwrap();
        }
        choose(&c, Only::Key(k[1])).unwrap();
        keys::delete(&c, k[0]).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Key(k[1])), "删的是别的 Key");
        keys::delete(&c, k[1]).unwrap();
        assert_eq!(only(&c).unwrap(), Some(Only::Platform(a)), "只用的那把删了，还是用这个平台");
        platforms::delete(&c, a).unwrap();
        assert_eq!((strategy(&c).unwrap().as_str(), only(&c).unwrap()), ("rotate", None), "换回上一次的用法");
        assert_eq!(notice(&c).unwrap(), Some(Notice { kind: "deleted".into(), name: "甲".into(), strategy: "rotate".into() }));
        seen(&c).unwrap();
        assert_eq!(notice(&c).unwrap(), None);

        set(&c, "drain", None).unwrap();
        set(&c, "one", Some(b)).unwrap();
        let (x, _, _) = two(&mut c);
        platforms::delete(&c, x).unwrap();
        assert_eq!((strategy(&c).unwrap().as_str(), notice(&c).unwrap()), ("one", None), "删的是别的平台");
        platforms::delete(&c, b).unwrap();
        assert_eq!(strategy(&c).unwrap(), "drain");
    }
}
