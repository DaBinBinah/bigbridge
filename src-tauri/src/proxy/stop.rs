//! 单独用时，选中的那个不能用了，就停在这里，不换别的。为什么停、什么时候恢复，主页、通知和给软件的错误都从这里来。

use std::time::Instant;

use rusqlite::Connection;
use serde::Serialize;

use super::state::ProxyState;
use crate::error::AppResult;
use crate::store::choice::{self, Only};
use crate::store::{keys, now_ms, platforms};

/// 给软件的错误，后面都跟着这一句。
pub const WHY: &str = "你选了单独用，所以没有换别的";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stop {
    pub name: String,
    /// quota | rate_limit | forbidden | error（平台出错）| expired | invalid | off | empty（没有 Key）
    pub reason: &'static str,
    /// 到这个时间恢复；None 是要用户自己处理
    pub until: Option<i64>,
}

/// 现在是不是停着。不是单独用，或者选中的还能用，都返回 None。
pub fn now(st: &ProxyState, c: &Connection) -> AppResult<Option<Stop>> {
    let Some(only) = choice::only(c)? else { return Ok(None) };
    let Some(id) = choice::platform_of(c, only)? else { return Ok(None) };
    let now = now_ms();
    let on = platforms::get(c, id)?.enabled;
    let mut mine = keys::list_all(c)?;
    mine.retain(|k| k.platform_id == id && (matches!(only, Only::Platform(_)) || only == Only::Key(k.id)));
    let open: Vec<_> = mine.iter().filter(|k| k.enabled).collect();
    let alive: Vec<_> = open.iter().filter(|k| k.status != "invalid" && !k.expired(now)).collect();
    let (reason, until) = if mine.is_empty() {
        ("empty", None)
    } else if !on || open.is_empty() {
        ("off", None)
    } else if alive.is_empty() {
        (if open.iter().all(|k| k.expired(now)) { "expired" } else { "invalid" }, None)
    } else {
        let platform = st.breakers.remaining(id, Instant::now()).as_millis() as i64;
        let rest = alive.iter().map(|k| k.rest_ms(now)).min().unwrap_or(0);
        let why = if rest == 0 {
            "error"
        } else if alive.iter().all(|k| k.status_reason == "quota") {
            "quota"
        } else if alive.iter().any(|k| k.status_reason == "rate_limit") {
            "rate_limit"
        } else {
            "forbidden"
        };
        match rest.max(platform) {
            0 => return Ok(None),
            ms => (why, Some(now + ms)),
        }
    };
    Ok(Some(Stop { name: choice::name(c, only)?, reason, until }))
}

impl Stop {
    /// 给软件的错误。
    pub fn say(&self) -> String {
        let n = &self.name;
        let what = match self.reason {
            "quota" => format!("{n} 用完了"),
            "rate_limit" => format!("{n} 请求太多，正在休息"),
            "forbidden" => format!("{n} 拒绝了请求，正在休息"),
            "expired" => format!("{n} 过期了"),
            "invalid" => format!("{n} 的 Key 失效了"),
            "off" => format!("{n} 关着"),
            "empty" => format!("{n} 里没有 Key"),
            _ => format!("{n} 出错了，正在休息"),
        };
        format!("{what}。{WHY}")
    }
}
