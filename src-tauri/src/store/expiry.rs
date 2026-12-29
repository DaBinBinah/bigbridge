//! Key 的有效期。存成文字：空 = 没填，never = 长期有效，`2026-12-31` 或 `2026-12-31 18:00` = 有日期。
//!
//! 只写日期时当天全天可用，第二天 0 点起停用；都按用户电脑的时区算。和界面的 `lib/expiry.ts` 规则一致。

use chrono::{Days, Local, NaiveDate, NaiveDateTime, TimeZone};

use crate::error::{msg, AppResult};

pub const NEVER: &str = "never";
/// 这么多天以内到期，算“快到期”，要先用
const SOON_DAYS: i64 = 7;

/// 电脑上钟表显示的时间。
pub fn wall(ms: i64) -> NaiveDateTime {
    Local.timestamp_millis_opt(ms).single().map(|t| t.naive_local()).unwrap_or_default()
}

fn date_of(e: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(e.get(..10)?, "%Y-%m-%d").ok()
}

/// 停用的时刻；没填和长期有效返回 None。
fn stop_at(e: &str) -> Option<NaiveDateTime> {
    if e.len() > 10 {
        return NaiveDateTime::parse_from_str(e, "%Y-%m-%d %H:%M").ok();
    }
    date_of(e)?.checked_add_days(Days::new(1))?.and_hms_opt(0, 0, 0)
}

pub fn clean(text: &str) -> AppResult<String> {
    let t = text.trim();
    if t.is_empty() || t == NEVER || stop_at(t).is_some_and(|_| t.len() == 10 || t.len() == 16) {
        return Ok(t.to_string());
    }
    msg("日期不对，例子：2026-12-31")
}

pub fn expired(e: &str, now: NaiveDateTime) -> bool {
    stop_at(e).is_some_and(|t| now >= t)
}

/// 离到期日还有几天，今天到期是 0。
pub fn days_left(e: &str, now: NaiveDateTime) -> Option<i64> {
    Some((date_of(e)? - now.date()).num_days())
}

/// 快到期的先用：给出到期那天，方便比先后；不快到期或已经过期返回 None。
pub fn soon(e: &str, now: NaiveDateTime) -> Option<NaiveDate> {
    (!expired(e, now) && days_left(e, now)? <= SOON_DAYS).then(|| date_of(e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn usable_all_day_and_stops_at_midnight() {
        let e = "2026-12-31";
        assert!(!expired(e, at("2026-12-31 23:59:59")));
        assert!(expired(e, at("2027-01-01 00:00:00")));
        // 平台给了具体时间就按具体时间
        assert!(!expired("2026-12-31 18:00", at("2026-12-31 17:59:59")));
        assert!(expired("2026-12-31 18:00", at("2026-12-31 18:00:00")));
        for e in ["", NEVER] {
            assert!(!expired(e, at("2099-01-01 00:00:00")) && days_left(e, at("2026-01-01 00:00:00")).is_none());
        }
    }

    #[test]
    fn soon_means_within_seven_days() {
        let now = at("2026-12-29 10:00:00");
        for (e, want) in [("2026-12-29", true), ("2027-01-05", true), ("2027-01-06", false), ("2026-12-28", false), ("2026-12-29 09:00", false), ("", false), (NEVER, false)] {
            assert_eq!(soon(e, now).is_some(), want, "{e}");
        }
        assert!(soon("2026-12-30", now) < soon("2026-12-31", now));
        assert_eq!(soon("2026-12-30 08:00", now), soon("2026-12-30", now), "同一天到期的不分先后");
    }

    #[test]
    fn clean_accepts_only_real_dates() {
        for ok in ["", NEVER, " 2026-12-31 ", "2026-12-31 18:00"] {
            assert_eq!(clean(ok).unwrap(), ok.trim());
        }
        for bad in ["2026-02-30", "2026-2-3", "明天", "2026-12-31 25:00", "2026-12-31T18:00"] {
            assert!(clean(bad).is_err(), "{bad}");
        }
    }
}
