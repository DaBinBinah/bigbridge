//! “先用这个”：用户指定一直先用的平台或 Key。同一时间只有一个，存在本机，重启后还在。
//!
//! 休息、额度用完、失效时不取消，只是先跳过；过期、关闭、删除时自动取消，并留一条提示给主页。

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{config, keys, now_ms};
use crate::error::{msg, AppResult};

const PINNED: &str = "pinned";
const LOST: &str = "pinLost";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pin {
    Platform(i64),
    Key(i64),
}

/// 自动取消的说明，用户看过后清掉。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lost {
    pub name: String,
    /// expired（过期）| off（关闭）| deleted（删除）| empty（平台里没有 Key 了）
    pub reason: String,
}

fn read<T: serde::de::DeserializeOwned>(c: &Connection, name: &str) -> AppResult<Option<T>> {
    Ok(config::get_value(c, name)?.and_then(|v| serde_json::from_str(&v).ok()))
}

fn text(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn clear(c: &Connection, name: &str) -> AppResult<()> {
    c.execute("DELETE FROM app_config WHERE key = ?1", [name])?;
    Ok(())
}

pub fn get(c: &Connection) -> AppResult<Option<Pin>> {
    read(c, PINNED)
}

pub fn lost(c: &Connection) -> AppResult<Option<Lost>> {
    read(c, LOST)
}

/// 用户看过提示了。
pub fn seen(c: &Connection) -> AppResult<()> {
    clear(c, LOST)
}

/// 指定一个，旧的自动取消；None 是取消指定。
pub fn set(c: &Connection, pin: Option<Pin>) -> AppResult<()> {
    let Some(p) = pin else { return clear(c, PINNED) };
    match trouble(c, p)? {
        None => {}
        Some("expired") => return msg("它已经过期了，先改有效期"),
        Some("off") => return msg("它现在是关着的，先打开"),
        Some(_) => return msg("它已经不在了，或者里面还没有 Key"),
    }
    config::set_value(c, PINNED, &text(&p))?;
    seen(c)
}

/// 为什么不能再指定它；None 表示没问题。
fn trouble(c: &Connection, pin: Pin) -> AppResult<Option<&'static str>> {
    let (platform_id, key_id) = match pin {
        Pin::Platform(id) => (id, None),
        Pin::Key(id) => {
            let of = c.query_row("SELECT platform_id FROM platform_keys WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            let Some(p) = of else { return Ok(Some("deleted")) };
            (p, Some(id))
        }
    };
    let on = c.query_row("SELECT enabled FROM platforms WHERE id = ?1", [platform_id], |r| r.get::<_, bool>(0)).optional()?;
    let mine: Vec<_> =
        keys::list_all(c)?.into_iter().filter(|k| k.platform_id == platform_id && key_id.is_none_or(|id| k.id == id)).collect();
    let now = now_ms();
    Ok(match on {
        None => Some("deleted"),
        Some(false) => Some("off"),
        _ if mine.is_empty() => Some("empty"),
        _ if !mine.iter().any(|k| k.enabled) => Some("off"),
        // 平台要等开着的 Key 全过期才算过期
        _ if mine.iter().filter(|k| k.enabled).all(|k| k.expired(now)) => Some("expired"),
        _ => None,
    })
}

/// 界面上叫什么：平台名，或“平台名 备注”。
fn name(c: &Connection, pin: Pin) -> AppResult<Option<String>> {
    let (sql, id) = match pin {
        Pin::Platform(id) => ("SELECT name FROM platforms WHERE id = ?1", id),
        Pin::Key(id) => ("SELECT p.name || ' ' || k.label FROM platform_keys k JOIN platforms p ON p.id = k.platform_id WHERE k.id = ?1", id),
    };
    Ok(c.query_row(sql, [id], |r| r.get(0)).optional()?)
}

/// 取消指定并留下提示。期间用户已经改指别的，就什么都不做。
fn lose(c: &Connection, pin: Pin, name: Option<String>, reason: &str) -> AppResult<bool> {
    let n = c.execute("DELETE FROM app_config WHERE key = ?1 AND value = ?2", params![PINNED, text(&pin)])?;
    if let Some(name) = name.filter(|_| n > 0) {
        config::set_value(c, LOST, &text(&Lost { name, reason: reason.into() }))?;
    }
    Ok(n > 0)
}

/// 指定的那个过期或被关闭了就取消。返回 true 表示刚刚取消。
pub fn check(c: &Connection) -> AppResult<bool> {
    let Some(pin) = get(c)? else { return Ok(false) };
    match trouble(c, pin)? {
        Some(why) => lose(c, pin, name(c, pin)?, why),
        None => Ok(false),
    }
}

/// 删除前叫一声：删的正好是指定的那个（或它所在的平台），就取消。
pub fn deleting(c: &Connection, gone: Pin) -> AppResult<()> {
    let Some(pin) = get(c)? else { return Ok(()) };
    let hit = pin == gone
        || match (pin, gone) {
            (Pin::Key(k), Pin::Platform(p)) => keys::get(c, k).is_ok_and(|k| k.platform_id == p),
            _ => false,
        };
    if hit {
        lose(c, pin, name(c, pin)?, "deleted")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{expiry, platforms, set_clock_offset, test_pool};

    /// 甲（1、2 两把 Key）和乙（3 一把 Key）。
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
    fn lost_is(c: &Connection, name: &str, reason: &str) {
        assert_eq!(get(c).unwrap(), None);
        assert_eq!(lost(c).unwrap(), Some(Lost { name: name.into(), reason: reason.into() }));
    }
    fn off() -> platforms::PlatformPatch {
        platforms::PlatformPatch { enabled: Some(false), ..Default::default() }
    }

    #[test]
    fn only_one_at_a_time_and_can_be_cancelled() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let (a, _, k) = two(&mut c);
        set(&c, Some(Pin::Platform(a))).unwrap();
        set(&c, Some(Pin::Key(k[2]))).unwrap();
        assert_eq!(get(&c).unwrap(), Some(Pin::Key(k[2])), "指定新的，旧的自动取消");
        set(&c, None).unwrap();
        assert_eq!((get(&c).unwrap(), lost(&c).unwrap()), (None, None), "自己取消的不用提示");
    }

    #[test]
    fn key_is_dropped_when_off_deleted_or_expired() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let (a, b, k) = two(&mut c);
        set(&c, Some(Pin::Key(k[1]))).unwrap();
        keys::update(&c, k[0], None, Some(false)).unwrap();
        keys::delete(&c, k[0]).unwrap();
        assert_eq!(get(&c).unwrap(), Some(Pin::Key(k[1])), "动的是别的 Key，不影响");
        // 关掉再马上打开，也已经取消了
        keys::update(&c, k[1], None, Some(false)).unwrap();
        keys::update(&c, k[1], None, Some(true)).unwrap();
        lost_is(&c, "甲 小号", "off");
        assert!(!check(&c).unwrap());
        seen(&c).unwrap();
        assert_eq!(lost(&c).unwrap(), None, "只提示一次");

        set(&c, Some(Pin::Key(k[1]))).unwrap();
        platforms::update(&c, a, &off()).unwrap();
        lost_is(&c, "甲 小号", "off");
        assert!(set(&c, Some(Pin::Key(k[1]))).is_err(), "平台关着，不能指定");

        set(&c, Some(Pin::Key(k[2]))).unwrap();
        assert_eq!(lost(&c).unwrap(), None, "指定了新的，旧提示就不用看了");
        keys::set_expiry(&c, k[2], &expiry::wall(now_ms()).date().to_string()).unwrap();
        assert!(!check(&c).unwrap(), "最后一天还能用");
        set_clock_offset(24 * 3600 * 1000);
        assert!(check(&c).unwrap());
        lost_is(&c, "乙 主号", "expired");
        assert!(set(&c, Some(Pin::Key(k[2]))).is_err());
        set_clock_offset(0);

        set(&c, Some(Pin::Key(k[2]))).unwrap();
        keys::delete(&c, k[2]).unwrap();
        lost_is(&c, "乙 主号", "deleted");
        assert!(set(&c, Some(Pin::Platform(b))).is_err(), "没有 Key 的平台不能指定");
    }

    #[test]
    fn platform_is_dropped_when_off_deleted_or_all_keys_gone() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let (a, b, k) = two(&mut c);
        let old = "2020-01-01";
        set(&c, Some(Pin::Platform(a))).unwrap();
        keys::set_expiry(&c, k[0], old).unwrap();
        assert_eq!(get(&c).unwrap(), Some(Pin::Platform(a)), "还有一把没过期");
        keys::set_expiry(&c, k[1], old).unwrap();
        lost_is(&c, "甲", "expired");

        keys::set_expiry(&c, k[0], "").unwrap();
        set(&c, Some(Pin::Platform(a))).unwrap();
        platforms::update(&c, a, &off()).unwrap();
        lost_is(&c, "甲", "off");

        set(&c, Some(Pin::Platform(b))).unwrap();
        keys::delete(&c, k[2]).unwrap();
        lost_is(&c, "乙", "empty");

        platforms::update(&c, a, &platforms::PlatformPatch { enabled: Some(true), ..Default::default() }).unwrap();
        for pin in [Pin::Platform(a), Pin::Key(k[0])] {
            set(&c, Some(pin)).unwrap();
            platforms::delete(&c, b).unwrap();
            assert_eq!(get(&c).unwrap(), Some(pin), "删的是别的平台");
        }
        platforms::delete(&c, a).unwrap();
        lost_is(&c, "甲 主号", "deleted");
    }
}
