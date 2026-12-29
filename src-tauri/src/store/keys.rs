//! Key 表：一个平台下有多把 Key。限流、额度用完、失效都记在每把 Key 上，重启后还在。

use std::fmt;

use rusqlite::{params, Connection, Row};

use super::now_ms;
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
}

// 手写：打印到日志时只有遮住的 Key
impl fmt::Debug for PlatformKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Key#{}({} {} {})", self.id, self.label, mask(&self.api_key), self.status)
    }
}

impl PlatformKey {
    /// 还要休息多少毫秒；0 表示不在休息。
    pub fn rest_ms(&self, now: i64) -> i64 {
        self.cooldown_until.map_or(0, |t| (t - now).max(0))
    }
    pub fn usable(&self, now: i64) -> bool {
        self.enabled && self.status != "invalid" && self.rest_ms(now) == 0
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

/// 粘贴内容里的第一把 Key。
pub fn first_key(text: &str) -> AppResult<Option<String>> {
    for line in text.lines() {
        if let Some(k) = clean_key(line)? {
            return Ok(Some(k));
        }
    }
    Ok(None)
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

/// 一行一把，自动去掉空行和重复。返回（新加几把，重复几把）。
pub fn add_many(c: &mut Connection, platform_id: i64, text: &str, lang: &str) -> AppResult<(usize, usize)> {
    let mut list = Vec::new();
    for line in text.lines() {
        list.extend(clean_key(line)?);
    }
    if list.is_empty() {
        return msg("还没有粘贴 Key");
    }
    let tx = c.transaction()?;
    let mut labels: Vec<String> = tx
        .prepare("SELECT label FROM platform_keys WHERE platform_id = ?1")?
        .query_map([platform_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let (mut added, mut dup) = (0, 0);
    for k in list {
        let label = next_label(&labels, lang);
        let n = tx.execute(
            "INSERT OR IGNORE INTO platform_keys(platform_id, api_key, label, created_at, sort_order)
             VALUES(?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM platform_keys WHERE platform_id = ?1))",
            params![platform_id, k, label, now_ms()],
        )?;
        if n == 1 {
            added += 1;
            labels.push(label);
        } else {
            dup += 1;
        }
    }
    tx.commit()?;
    Ok((added, dup))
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
    }
    Ok(())
}

/// 换成新的 Key，状态从头算，备注保留。
pub fn replace(c: &Connection, id: i64, text: &str) -> AppResult<()> {
    let Some(k) = clean_key(text)? else { return msg("还没有粘贴 Key") };
    let n = c.execute(
        "UPDATE OR IGNORE platform_keys SET api_key=?2, status='unknown', status_reason='', cooldown_until=NULL,
         cooldown_streak=0, last_error='', last_failed_at=0, last_used_at=NULL WHERE id=?1",
        params![id, k],
    )?;
    if n == 0 {
        return msg("这把 Key 已经在这个平台里了");
    }
    Ok(())
}

pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM platform_keys WHERE id = ?1", [id])?;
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
        assert!(replace(&c, old.id, "sk-bbbbbb2").is_err(), "不能换成已有的另一把");
        replace(&c, old.id, " sk-newnew9 ").unwrap();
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
