//! 请求记录：只存时间、平台、Key 备注、模型、结果、耗时和切换原因。不存聊天内容和错误原文。

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::tokens;
use crate::error::AppResult;

const KEEP: i64 = 200;

/// 一次切换：谁、因为什么没用成。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchStep {
    pub platform: String,
    pub key_label: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestRecord {
    pub id: i64,
    pub ts: i64,
    pub platform: String,
    pub key_label: String,
    /// 别的软件填的模型名
    pub model: String,
    /// 实际发给平台的模型名
    pub actual_model: String,
    /// ok | interrupted | cancelled | bad_request | unavailable | 各种切换原因
    pub result: String,
    pub status_code: Option<u16>,
    pub duration_ms: i64,
    pub switches: Vec<SwitchStep>,
    /// 输入加输出
    pub tokens: i64,
    /// 平台没告诉用量，是估算的
    pub tokens_estimated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TodayCounts {
    pub requests: i64,
    pub switches: i64,
}

fn today_key() -> String {
    tokens::today().to_string()
}

pub fn insert(c: &mut Connection, r: &RequestRecord) -> AppResult<()> {
    let tx = c.transaction()?;
    tx.execute(
        "INSERT INTO request_records(ts, platform, key_label, model, actual_model, result, status_code, duration_ms, switches, tokens, tokens_estimated)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            r.ts, r.platform, r.key_label, r.model, r.actual_model, r.result, r.status_code, r.duration_ms,
            serde_json::to_string(&r.switches).unwrap_or_default(), r.tokens, r.tokens_estimated
        ],
    )?;
    tx.execute("DELETE FROM request_records WHERE id <= (SELECT MAX(id) FROM request_records) - ?1", [KEEP])?;
    tx.execute(
        "INSERT INTO daily_counts(day, requests, switches) VALUES(?1, 1, ?2)
         ON CONFLICT(day) DO UPDATE SET requests = requests + 1, switches = switches + excluded.switches",
        params![today_key(), r.switches.len() as i64],
    )?;
    tx.execute("DELETE FROM daily_counts WHERE day < ?1", [today_key()])?;
    tokens::add(&tx, r.tokens)?;
    tx.commit()?;
    Ok(())
}

/// 这个平台最近成功用过的模型，新的在前。
pub fn worked(c: &Connection, platform: &str) -> AppResult<Vec<String>> {
    let mut st = c.prepare_cached(
        "SELECT actual_model FROM request_records WHERE platform = ?1 AND result = 'ok' AND actual_model <> ''
         GROUP BY actual_model ORDER BY MAX(id) DESC LIMIT 3",
    )?;
    let rows = st.query_map([platform], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(rows)
}

/// 最近 200 条，新的在前。
pub fn list_recent(c: &Connection) -> AppResult<Vec<RequestRecord>> {
    let mut st = c.prepare_cached("SELECT * FROM request_records ORDER BY id DESC")?;
    let rows = st
        .query_map([], |r| {
            Ok(RequestRecord {
                id: r.get("id")?,
                ts: r.get("ts")?,
                platform: r.get("platform")?,
                key_label: r.get("key_label")?,
                model: r.get("model")?,
                actual_model: r.get("actual_model")?,
                result: r.get("result")?,
                status_code: r.get("status_code")?,
                duration_ms: r.get("duration_ms")?,
                tokens: r.get("tokens")?,
                tokens_estimated: r.get("tokens_estimated")?,
                switches: serde_json::from_str(&r.get::<_, String>("switches")?).unwrap_or_default(),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// 清空记录；今天的次数和 Token 总数保留。
pub fn clear(c: &Connection) -> AppResult<()> {
    c.execute("DELETE FROM request_records", [])?;
    Ok(())
}

pub fn today(c: &Connection) -> AppResult<TodayCounts> {
    Ok(c.query_row(
        "SELECT COALESCE(SUM(requests), 0), COALESCE(SUM(switches), 0) FROM daily_counts WHERE day = ?1",
        [today_key()],
        |r| Ok(TodayCounts { requests: r.get(0)?, switches: r.get(1)? }),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_pool;

    #[test]
    fn keeps_latest_200_and_counts_today() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let step = SwitchStep { platform: "甲".into(), key_label: "主号".into(), reason: "quota".into() };
        for i in 0..205 {
            let switches = if i % 100 == 0 { vec![step.clone()] } else { vec![] };
            insert(&mut c, &RequestRecord { ts: i, result: "ok".into(), switches, ..Default::default() }).unwrap();
        }
        let l = list_recent(&c).unwrap();
        assert_eq!((l.len(), l[0].ts, l[199].ts), (200, 204, 5));
        assert_eq!(l[4].switches, [step]);
        clear(&c).unwrap();
        assert!(list_recent(&c).unwrap().is_empty());
        assert_eq!(today(&c).unwrap(), TodayCounts { requests: 205, switches: 3 });
        insert(&mut c, &RequestRecord { ts: 9, result: "ok".into(), ..Default::default() }).unwrap();
        assert_eq!(list_recent(&c).unwrap().len(), 1, "清空后还能继续记");
    }
}
