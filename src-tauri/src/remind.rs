//! Key 快到期时发系统通知：提前 3 天一次，当天再一次。同一次有多把就合成一条。

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app::App;
use crate::error::AppResult;
use crate::store::{config, keys};

pub fn check(handle: &AppHandle) {
    match due(&handle.state::<App>()) {
        Ok(Some((title, body))) => {
            if let Err(e) = handle.notification().builder().title(title).body(body).show() {
                tracing::warn!("提醒没有发出去：{e}");
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("检查有效期失败：{e}"),
    }
}

/// 现在该发的提醒：（标题，内容）。取出来就算发过。
fn due(app: &App) -> AppResult<Option<(String, String)>> {
    let c = app.st.pool.get()?;
    let s = config::settings(&c)?;
    if !s.remind_expiry {
        return Ok(None);
    }
    let list = keys::take_reminders(&c)?;
    Ok((!list.is_empty()).then(|| text(&list, s.language == "en")))
}

fn text(list: &[(String, String, i64)], en: bool) -> (String, String) {
    let line = |(platform, label, days): &(String, String, i64)| match (en, days) {
        (false, 0) => format!("{platform} {label} 今天到期"),
        (false, n) => format!("{platform} {label} 还剩 {n} 天到期"),
        (true, 0) => format!("{platform} {label} expires today"),
        (true, n) => format!("{platform} {label} expires in {n} day(s)"),
    };
    let title = match (en, list.len()) {
        (false, 1) => "Key 快到期了".into(),
        (false, n) => format!("{n} 把 Key 快到期了"),
        (true, 1) => "A key is about to expire".into(),
        (true, n) => format!("{n} keys are about to expire"),
    };
    let mut lines: Vec<String> = list.iter().take(4).map(line).collect();
    if list.len() > 4 {
        lines.push("……".into());
    }
    (title, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{expiry, now_ms, platforms, set_clock_offset, test_pool};
    use std::sync::Arc;

    #[test]
    fn reminds_three_days_before_and_on_the_day_only_once_each() {
        let (_d, pool) = test_pool();
        let app = App::new(Arc::new(crate::proxy::forward::ProxyState::new(pool, Arc::new(|| {})).unwrap()));
        let mut c = app.st.pool.get().unwrap();
        let new = platforms::NewPlatform { name: "硅基流动".into(), api_url: "https://a.com".into(), ..Default::default() };
        let id = platforms::create(&c, &new).unwrap();
        keys::add_many(&mut c, id, "sk-aaaaaa1\nsk-bbbbbb2\nsk-cccccc3\nsk-dddddd4", "zh").unwrap();
        let start = now_ms();
        let day = |n: u64| (expiry::wall(start).date() + chrono::Days::new(n)).to_string();
        let k = keys::list_all(&c).unwrap();
        keys::set_expiry(&c, k[0].id, &day(5)).unwrap();
        keys::set_expiry(&c, k[1].id, &day(5)).unwrap();
        keys::set_expiry(&c, k[2].id, expiry::NEVER).unwrap();
        keys::set_expiry(&c, k[3].id, &day(1)).unwrap();
        drop(c);
        assert_eq!(due(&app).unwrap(), None, "刚填的日期，用户自己看过了");
        let on = |n: i64| {
            set_clock_offset(n * 24 * 3600 * 1000);
            due(&app).unwrap()
        };
        assert_eq!(on(1).unwrap().1, "硅基流动 小号 3 今天到期");
        let (title, body) = on(2).unwrap();
        assert_eq!((title.as_str(), body.as_str()), ("2 把 Key 快到期了", "硅基流动 主号 还剩 3 天到期\n硅基流动 小号 还剩 3 天到期"));
        assert_eq!(on(2), None, "同一次不重复提醒");
        assert_eq!(on(3), None);
        assert!(on(5).unwrap().1.contains("主号 今天到期"));
        assert_eq!(on(5), None);
        assert_eq!(on(6), None, "过期后不再提醒");
        // 关掉提醒
        keys::set_expiry(&app.st.pool.get().unwrap(), k[0].id, &day(20)).unwrap();
        config::save_settings(&app.st.pool.get().unwrap(), &config::SettingsPatch { remind_expiry: Some(false), ..Default::default() }).unwrap();
        assert_eq!(on(17), None);
    }
}
