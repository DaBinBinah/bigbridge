//! Key 表：一个平台下有多把 Key。限流、额度用完、失效都记在每把 Key 上，重启后还在。

use std::fmt;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Deserialize;

use super::{expiry, now_ms, pin};
use crate::error::{msg, AppResult};
use crate::secret::{mask, short};

const SEC: i64 = 1000;
const MAX_RETRY_AFTER: i64 = 24 * 3600 * SEC;
const FIRST_REST: i64 = 60 * SEC;
const MAX_REST: i64 = 30 * 60 * SEC;
const QUOTA_REST: i64 = 3600 * SEC;
const FORBIDDEN_REST: i64 = 10 * 60 * SEC;

#[derive(Clone)]
pub struct PlatformKey {
    pub id: i64,
    pub platform_id: i64,
    pub api_key: String,
    pub label: String,
    pub enabled: bool,
    /// unknown（没测过）| ok | cooling（休息）| invalid（失效）
    pub status: String,
    /// rate_limit | quota | forbidden | invalid
    pub status_reason: String,
    pub cooldown_until: Option<i64>,
    pub cooldown_streak: i64,
    pub last_error: String,
    pub last_used_at: Option<i64>,
    /// 有效期，写法见 store/expiry.rs
    pub expiry: String,
    /// 过期后换下一把，已经在记录里写过一次
    pub expired_noted: bool,
}

// 手写：打印到日志时只有遮住的 Key
impl fmt::Debug for PlatformKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Key#{}({} {} {})", self.id, self.label, mask(&self.api_key), self.status)
    }
}

impl PlatformKey {
    /// 还没保存、只用来测试的 Key。
    pub fn draft(key: &str) -> Self {
        Self {
            id: 0,
            platform_id: 0,
            api_key: key.trim().into(),
            label: String::new(),
            enabled: true,
            status: String::new(),
            status_reason: String::new(),
            cooldown_until: None,
            cooldown_streak: 0,
            last_error: String::new(),
            last_used_at: None,
            expiry: String::new(),
            expired_noted: false,
        }
    }

    /// 还要休息多少毫秒；0 表示不在休息。
    pub fn rest_ms(&self, now: i64) -> i64 {
        self.cooldown_until.map_or(0, |t| (t - now).max(0))
    }
    pub fn expired(&self, now: i64) -> bool {
        expiry::expired(&self.expiry, expiry::wall(now))
    }
    /// 每次选之前都现算有没有过期，电脑睡醒后也不会用错。
    pub fn usable(&self, now: i64) -> bool {
        self.enabled && self.status != "invalid" && self.rest_ms(now) == 0 && !self.expired(now)
    }
}

fn from_row(r: &Row) -> rusqlite::Result<PlatformKey> {
    Ok(PlatformKey {
        id: r.get("id")?,
        platform_id: r.get("platform_id")?,
        api_key: r.get("api_key")?,
        label: r.get("label")?,
        enabled: r.get("enabled")?,
        status: r.get("status")?,
        status_reason: r.get("status_reason")?,
        cooldown_until: r.get("cooldown_until")?,
        cooldown_streak: r.get("cooldown_streak")?,
        last_error: r.get("last_error")?,
        last_used_at: r.get("last_used_at")?,
        expiry: r.get("expiry")?,
        expired_noted: r.get("expired_noted")?,
    })
}

pub fn list_all(c: &Connection) -> AppResult<Vec<PlatformKey>> {
    let mut st = c.prepare_cached("SELECT * FROM platform_keys ORDER BY platform_id, sort_order, id")?;
    let rows = st.query_map([], from_row)?.collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn get(c: &Connection, id: i64) -> AppResult<PlatformKey> {
    Ok(c.query_row("SELECT * FROM platform_keys WHERE id = ?1", [id], from_row)?)
}

/// 整理粘贴进来的一行：去掉引号、逗号和 `Bearer ` 前缀。空行返回 None。
fn clean_key(line: &str) -> AppResult<Option<String>> {
    let edge = |c: char| c.is_whitespace() || "\"'`,;，；".contains(c);
    let k = line.trim_matches(edge);
    let k = k.strip_prefix("Bearer ").or_else(|| k.strip_prefix("bearer ")).unwrap_or(k).trim_matches(edge);
    if k.is_empty() {
        return Ok(None);
    }
    if !k.chars().all(|c| c.is_ascii_graphic()) || k.len() < 6 || k.len() > 4096 {
        return msg("有一行不像 Key，请检查：一行一把，中间不要有空格或中文");
    }
    Ok(Some(k.to_string()))
}

/// 默认备注：主号、小号、小号 2……
fn next_label(used: &[String], lang: &str) -> String {
    let (main, spare) = if lang == "en" { ("Main", "Spare") } else { ("主号", "小号") };
    if used.is_empty() {
        return main.into();
    }
    (1..)
        .map(|n| if n == 1 { spare.to_string() } else { format!("{spare} {n}") })
        .find(|l| !used.contains(l))
        .unwrap()
}

/// 界面识别出来、要加的一把 Key。
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewKey {
    pub key: String,
    pub expiry: String,
    /// 保存前已经测过能用
    pub ok: bool,
}

/// 一行一把，自动去掉空行和重复。返回（新加几把，重复几把）。
#[cfg(test)]
pub fn add_many(c: &mut Connection, platform_id: i64, text: &str, lang: &str) -> AppResult<(usize, usize)> {
    let list: Vec<NewKey> = text.lines().map(|l| NewKey { key: l.into(), ..Default::default() }).collect();
    let tx = c.transaction()?;
    let r = add_list(&tx, platform_id, &list, lang)?;
    tx.commit()?;
    Ok(r)
}

/// 到期提醒发到哪一步了：0 没发，1 发过“快到期”，2 发过“今天到期”。
/// 加 Key 或改日期时用户刚看过日期，已经在 3 天内的不用马上再提醒。
fn remind_stage(e: &str) -> i64 {
    match expiry::days_left(e, expiry::wall(now_ms())) {
        Some(d) if d <= 0 => 2,
        Some(1..=3) => 1,
        _ => 0,
    }
}

/// 自动去掉空的和重复的。返回（新加几把，重复几把）。
pub fn add_list(tx: &Connection, platform_id: i64, list: &[NewKey], lang: &str) -> AppResult<(usize, usize)> {
    let mut clean = Vec::new();
    for k in list {
        if let Some(v) = clean_key(&k.key)? {
            clean.push((v, expiry::clean(&k.expiry)?, k.ok));
        }
    }
    if clean.is_empty() {
        return msg("还没有粘贴 Key");
    }
    let mut labels: Vec<String> = tx
        .prepare("SELECT label FROM platform_keys WHERE platform_id = ?1")?
        .query_map([platform_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let (mut added, mut dup) = (0, 0);
    let now = now_ms();
    for (k, exp, ok) in clean {
        let label = next_label(&labels, lang);
        let n = tx.execute(
            "INSERT OR IGNORE INTO platform_keys(platform_id, api_key, label, created_at, expiry, status, reminded, expired_noted, sort_order)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM platform_keys WHERE platform_id = ?1))",
            params![
                platform_id, k, label, now, exp, if ok { "ok" } else { "unknown" },
                remind_stage(&exp), expiry::expired(&exp, expiry::wall(now))
            ],
        )?;
        if n == 1 {
            added += 1;
            labels.push(label);
        } else {
            dup += 1;
        }
    }
    Ok((added, dup))
}

/// 这把 Key 已经在哪里了：（平台名，备注）。
pub fn find(c: &Connection, key: &str) -> AppResult<Option<(String, String)>> {
    let r = c.query_row(
        "SELECT p.name, k.label FROM platform_keys k JOIN platforms p ON p.id = k.platform_id WHERE k.api_key = ?1 LIMIT 1",
        [key.trim()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    Ok(r.optional()?)
}

pub fn set_expiry(c: &Connection, id: i64, text: &str) -> AppResult<()> {
    let e = expiry::clean(text)?;
    c.execute(
        "UPDATE platform_keys SET expiry=?2, reminded=?3, expired_noted=?4 WHERE id=?1",
        params![id, e, remind_stage(&e), expiry::expired(&e, expiry::wall(now_ms()))],
    )?;
    pin::check(c)?;
    Ok(())
}

/// 过期后第一次有请求来：记一笔“过期，换到……”。只有第一个来的返回 true。
pub fn note_expired(c: &Connection, k: &PlatformKey) -> AppResult<bool> {
    Ok(c.execute(
        "UPDATE platform_keys SET expired_noted=1 WHERE id=?1 AND expired_noted=0 AND expiry=?2",
        params![k.id, k.expiry],
    )? == 1)
}

/// 该提醒的 Key：（平台名，备注，还剩几天），取出来就标成已提醒。3 天内一次，当天再一次。
pub fn take_reminders(c: &Connection) -> AppResult<Vec<(String, String, i64)>> {
    let now = expiry::wall(now_ms());
    let mut st = c.prepare_cached(
        "SELECT k.id, p.name, k.label, k.expiry, k.reminded FROM platform_keys k JOIN platforms p ON p.id = k.platform_id
         WHERE k.enabled AND p.enabled AND k.status <> 'invalid' AND k.expiry NOT IN ('', 'never') AND k.reminded < 2 ORDER BY k.expiry, k.id",
    )?;
    let rows: Vec<(i64, String, String, String, i64)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, platform, label, e, stage) in rows {
        let Some(days) = expiry::days_left(&e, now) else { continue };
        if expiry::expired(&e, now) || days > 3 || (days > 0 && stage >= 1) {
            continue;
        }
        c.execute("UPDATE platform_keys SET reminded=?2 WHERE id=?1", params![id, if days == 0 { 2 } else { 1 }])?;
        out.push((platform, label, days));
    }
    Ok(out)
}

pub fn update(c: &Connection, id: i64, label: Option<&str>, enabled: Option<bool>) -> AppResult<()> {
    if let Some(l) = label {
        let l = short(l, 20);
        if l.is_empty() {
            return msg("备注不能为空");
        }
        // 防止有人把 Key 当备注填进来：备注会出现在请求记录里
        c.execute("UPDATE platform_keys SET label=?2 WHERE id=?1", params![id, crate::secret::redact(&l, &[])])?;
    }
    if let Some(e) = enabled {
        c.execute("UPDATE platform_keys SET enabled=?2 WHERE id=?1", params![id, e])?;
        pin::check(c)?;
    }
    Ok(())
}

/// 换成新的 Key，状态和有效期从头算，备注保留。
pub fn replace(c: &Connection, id: i64, text: &str, new_expiry: &str) -> AppResult<()> {
    expiry::clean(new_expiry)?;
    let Some(k) = clean_key(text)? else { return msg("还没有粘贴 Key") };
    let n = c.execute(
        "UPDATE OR IGNORE platform_keys SET api_key=?2, status='unknown', status_reason='', cooldown_until=NULL,
         cooldown_streak=0, last_error='', last_failed_at=0, last_used_at=NULL WHERE id=?1",
        params![id, k],
    )?;
    if n == 0 {
        return msg("这把 Key 已经在这个平台里了");
    }
    set_expiry(c, id, new_expiry)
}

pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    pin::deleting(c, pin::Pin::Key(id))?;
    c.execute("DELETE FROM platform_keys WHERE id = ?1", [id])?;
    pin::check(c)?;
    Ok(())
}

// ---------- 用过之后更新状态 ----------
// 都带上 api_key 比对：请求途中用户换了新 Key，旧请求的结果不能记到新 Key 头上。

/// 用成功了。`started`：请求开始时间；期间别的请求刚把它标成休息或失效，就不覆盖。
pub fn mark_ok(c: &Connection, k: &PlatformKey, started: i64) -> AppResult<()> {
    c.execute(
        "UPDATE platform_keys SET last_used_at=?3 WHERE id=?1 AND api_key=?2",
        params![k.id, k.api_key, now_ms()],
    )?;
    c.execute(
        "UPDATE platform_keys SET status='ok', status_reason='', cooldown_until=NULL, cooldown_streak=0, last_error=''
         WHERE id=?1 AND api_key=?2 AND last_failed_at < ?3",
        params![k.id, k.api_key, started],
    )?;
    Ok(())
}

fn rest(c: &Connection, k: &PlatformKey, reason: &str, ms: i64, streak: i64, err: &str) -> AppResult<()> {
    let now = now_ms();
    c.execute(
        "UPDATE platform_keys SET status='cooling', status_reason=?3, cooldown_until=?4, cooldown_streak=?5,
         last_error=?6, last_failed_at=?7 WHERE id=?1 AND api_key=?2 AND status<>'invalid'",
        params![k.id, k.api_key, reason, now + ms, streak, short(err, 200), now],
    )?;
    Ok(())
}

/// 限流。平台给了时间就按它的（最长 24 小时）；没给就 60 秒起，连续发生翻倍，最长 30 分钟。
pub fn mark_rate_limited(c: &Connection, k: &PlatformKey, retry_after_ms: Option<i64>, err: &str) -> AppResult<()> {
    let Ok(cur) = get(c, k.id) else { return Ok(()) };
    if let Some(ms) = retry_after_ms {
        return rest(c, k, "rate_limit", ms.clamp(SEC, MAX_RETRY_AFTER), cur.cooldown_streak, err);
    }
    // 几个请求同时撞上限流只算一次，不重复翻倍
    if cur.rest_ms(now_ms()) > 0 {
        return Ok(());
    }
    let ms = (FIRST_REST << cur.cooldown_streak.clamp(0, 10)).min(MAX_REST);
    rest(c, k, "rate_limit", ms, cur.cooldown_streak + 1, err)
}

/// 额度用完：休息 1 小时（平台明确给了恢复时间就按它的）。
pub fn mark_quota(c: &Connection, k: &PlatformKey, retry_after_ms: Option<i64>, err: &str) -> AppResult<()> {
    rest(c, k, "quota", retry_after_ms.map_or(QUOTA_REST, |m| m.clamp(SEC, MAX_RETRY_AFTER)), 0, err)
}

pub fn mark_forbidden(c: &Connection, k: &PlatformKey, err: &str) -> AppResult<()> {
    rest(c, k, "forbidden", FORBIDDEN_REST, 0, err)
}

/// Key 失效：不再自动使用，直到更换或重新测试。
pub fn mark_invalid(c: &Connection, k: &PlatformKey, err: &str) -> AppResult<()> {
    c.execute(
        "UPDATE platform_keys SET status='invalid', status_reason='invalid', cooldown_until=NULL, cooldown_streak=0,
         last_error=?3, last_failed_at=?4 WHERE id=?1 AND api_key=?2",
        params![k.id, k.api_key, short(err, 200), now_ms()],
    )?;
    Ok(())
}

/// 手动重新测试前调用：先清掉旧状态，再按这次的结果重新记。
pub fn reset(c: &Connection, id: i64) -> AppResult<()> {
    c.execute(
        "UPDATE platform_keys SET status='unknown', status_reason='', cooldown_until=NULL, cooldown_streak=0,
         last_error='', last_failed_at=0 WHERE id=?1",
        [id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{platforms, test_pool};

    fn setup() -> (tempfile::TempDir, crate::store::DbPool, i64) {
        let (d, pool) = test_pool();
        let id = platforms::create(
            &pool.get().unwrap(),
            &platforms::NewPlatform { name: "甲".into(), api_url: "https://a.com/v1".into(), ..Default::default() },
        )
        .unwrap();
        (d, pool, id)
    }

    #[test]
    fn paste_many_skips_blank_and_duplicate_lines() {
        let (_d, pool, id) = setup();
        let mut c = pool.get().unwrap();
        let text = "\n  sk-aaaaaa1 \n\nBearer sk-bbbbbb2\n\"sk-aaaaaa1\",\r\nsk-cccccc3\n";
        assert_eq!(add_many(&mut c, id, text, "zh").unwrap(), (3, 1));
        assert_eq!(add_many(&mut c, id, "sk-bbbbbb2\nsk-dddddd4", "zh").unwrap(), (1, 1));
        let ks = list_all(&c).unwrap();
        let got: Vec<_> = ks.iter().map(|k| (k.api_key.as_str(), k.label.as_str())).collect();
        assert_eq!(got, [("sk-aaaaaa1", "主号"), ("sk-bbbbbb2", "小号"), ("sk-cccccc3", "小号 2"), ("sk-dddddd4", "小号 3")]);
        // 有一行不对就一把都不加，免得加了一半
        assert!(add_many(&mut c, id, "sk-eeeeee5\n这不是 Key", "zh").is_err());
        assert_eq!(list_all(&c).unwrap().len(), 4);
        assert!(add_many(&mut c, id, " \n ", "zh").is_err());
    }

    #[test]
    fn late_success_does_not_wipe_fresh_cooldown() {
        let (_d, pool, id) = setup();
        let mut c = pool.get().unwrap();
        add_many(&mut c, id, "sk-aaaaaa1", "zh").unwrap();
        let k = list_all(&c).unwrap().remove(0);
        let started = now_ms() - 5000;
        mark_rate_limited(&c, &k, None, "x").unwrap();
        mark_rate_limited(&c, &k, None, "x").unwrap(); // 同时撞上的第二个请求
        mark_ok(&c, &k, started).unwrap();
        let now = get(&c, k.id).unwrap();
        assert_eq!((now.status.as_str(), now.cooldown_streak), ("cooling", 1));
        assert!(now.rest_ms(now_ms()) <= 60_000);
    }

    #[test]
    fn old_request_cannot_mark_replaced_key() {
        let (_d, pool, id) = setup();
        let mut c = pool.get().unwrap();
        add_many(&mut c, id, "sk-aaaaaa1\nsk-bbbbbb2", "zh").unwrap();
        let old = list_all(&c).unwrap().remove(0);
        mark_invalid(&c, &old, "bad").unwrap();
        assert!(replace(&c, old.id, "sk-bbbbbb2", "").is_err(), "不能换成已有的另一把");
        replace(&c, old.id, " sk-newnew9 ", "").unwrap();
        mark_invalid(&c, &old, "bad").unwrap();
        let k = get(&c, old.id).unwrap();
        assert_eq!((k.status.as_str(), k.label.as_str(), k.api_key.as_str()), ("unknown", "主号", "sk-newnew9"));
    }

    #[test]
    fn label_that_looks_like_a_key_is_masked() {
        let (_d, pool, id) = setup();
        let mut c = pool.get().unwrap();
        add_many(&mut c, id, "sk-aaaaaa1", "zh").unwrap();
        let k = list_all(&c).unwrap().remove(0);
        update(&c, k.id, Some("sk-abcdef1234567890"), None).unwrap();
        assert!(!get(&c, k.id).unwrap().label.contains("abcdef12"));
        assert!(update(&c, k.id, Some("  "), None).is_err());
    }
}
