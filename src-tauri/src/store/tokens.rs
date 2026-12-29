//! Token 总数：按天单独存，不受“最多 200 条”和“清空记录”影响。按用户电脑的日历算。

use chrono::{Datelike, Days, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

use super::{expiry, now_ms};
use crate::error::AppResult;

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Totals {
    pub today: i64,
    pub week: i64,
    pub month: i64,
    pub quarter: i64,
    pub year: i64,
    pub all: i64,
}

pub fn today() -> NaiveDate {
    expiry::wall(now_ms()).date()
}

pub fn add(c: &Connection, n: i64) -> AppResult<()> {
    if n > 0 {
        c.execute(
            "INSERT INTO daily_tokens(day, tokens) VALUES(?1, ?2) ON CONFLICT(day) DO UPDATE SET tokens = tokens + excluded.tokens",
            rusqlite::params![today().to_string(), n],
        )?;
    }
    Ok(())
}

pub fn totals(c: &Connection) -> AppResult<Totals> {
    totals_on(c, today())
}

/// 一周从周一开始；季度是 1 到 3 月、4 到 6 月、7 到 9 月、10 到 12 月。
fn totals_on(c: &Connection, day: NaiveDate) -> AppResult<Totals> {
    let monday = day.checked_sub_days(Days::new(day.weekday().num_days_from_monday() as u64)).unwrap_or(day);
    let first = |month: u32| NaiveDate::from_ymd_opt(day.year(), month, 1).unwrap_or(day);
    let since = |from: NaiveDate| -> AppResult<i64> {
        Ok(c.query_row(
            "SELECT COALESCE(SUM(tokens), 0) FROM daily_tokens WHERE day BETWEEN ?1 AND ?2",
            [from.to_string(), day.to_string()],
            |r| r.get(0),
        )?)
    };
    Ok(Totals {
        today: since(day)?,
        week: since(monday)?,
        month: since(first(day.month()))?,
        quarter: since(first((day.month0() / 3) * 3 + 1))?,
        year: since(first(1))?,
        all: c.query_row("SELECT COALESCE(SUM(tokens), 0) FROM daily_tokens", [], |r| r.get(0))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{set_clock_offset, test_pool};

    #[test]
    fn totals_cross_day_week_month_quarter_and_year() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let put = |d: &str, n: i64| c.execute("INSERT INTO daily_tokens VALUES(?1, ?2)", rusqlite::params![d, n]).unwrap();
        for (d, n) in [("2025-12-31", 1), ("2026-01-01", 10), ("2026-04-01", 100), ("2026-05-01", 1000), ("2026-05-04", 10_000), ("2026-05-05", 100_000)] {
            put(d, n);
        }
        let on = |y, m, d| {
            let t = totals_on(&c, NaiveDate::from_ymd_opt(y, m, d).unwrap()).unwrap();
            [t.today, t.week, t.month, t.quarter, t.year, t.all]
        };
        // 2026-05-04 是周一
        assert_eq!(on(2026, 5, 5), [100_000, 110_000, 111_000, 111_100, 111_110, 111_111]);
        assert_eq!(on(2026, 5, 10), [0, 110_000, 111_000, 111_100, 111_110, 111_111], "周日还算这一周");
        assert_eq!(on(2026, 5, 11), [0, 0, 111_000, 111_100, 111_110, 111_111], "过了周日换新的一周");
        assert_eq!(on(2026, 6, 1), [0, 0, 0, 111_100, 111_110, 111_111], "换月");
        assert_eq!(on(2026, 7, 1), [0, 0, 0, 0, 111_110, 111_111], "换季");
        assert_eq!(on(2027, 1, 1), [0, 0, 0, 0, 0, 111_111], "换年，累计还在");
        // 跨年的那一周两边都算
        assert_eq!(on(2026, 1, 1)[1], 11);
    }

    #[test]
    fn past_midnight_goes_to_the_new_day() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        add(&c, 5).unwrap();
        add(&c, 0).unwrap();
        assert_eq!(totals(&c).unwrap().today, 5);
        set_clock_offset(24 * 3600 * 1000);
        add(&c, 7).unwrap();
        let t = totals(&c).unwrap();
        assert_eq!((t.today, t.all), (7, 12));
    }
}
