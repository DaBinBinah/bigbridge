//! 系统通知。Key 快到期时：提前 3 天一次，当天再一次，同一次有多把就合成一条。
//! 单独用的那个不能用了、已经停下时：停一次说一次。

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app::App;
use crate::error::AppResult;
use crate::proxy::stop::Stop;
use crate::store::{choice, config, keys};

/// 已经为哪一个的停下发过通知；恢复后清掉
const TOLD: &str = "stopTold";

pub fn check(handle: &AppHandle) {
    let app = handle.state::<App>();
    for r in [due(&app), stopped(&app)] {
        match r {
            Ok(Some((title, body))) => {
                if let Err(e) = handle.notification().builder().title(title).body(body).show() {
                    tracing::warn!("提醒没有发出去：{e}");
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("检查提醒失败：{e}"),
        }
    }
}

/// 单独用的刚停下时要说的话：（标题，内容）。同一次只给一回，重启软件也不重复。
fn stopped(app: &App) -> AppResult<Option<(String, String)>> {
    if !app.status().running {
        return Ok(None);
    }
    let now = app.st.stopped()?;
    let c = app.st.pool.get()?;
    let told = config::get_value(&c, TOLD)?.unwrap_or_default();
    let who = now.as_ref().and(choice::only(&c)?).map(|x| format!("{x:?}")).unwrap_or_default();
    if who == told {
        return Ok(None);
    }
    config::set_value(&c, TOLD, &who)?;
    let en = config::settings(&c)?.language == "en";
    Ok(now.map(|s| stop_text(&s, en)))
}

fn stop_text(s: &Stop, en: bool) -> (String, String) {
    let n = &s.name;
    let title = match (en, s.reason) {
        (false, "quota") => format!("{n} 用完了，已经停下"),
        (false, "rate_limit") => format!("{n} 请求太多，已经停下"),
        (false, "forbidden") => format!("{n} 拒绝了请求，已经停下"),
        (false, "expired") => format!("{n} 过期了，已经停下"),
        (false, "invalid") => format!("{n} 的 Key 失效了，已经停下"),
        (false, "off") => format!("{n} 关闭了，已经停下"),
        (false, "empty") => format!("{n} 里没有 Key 了，已经停下"),
        (false, _) => format!("{n} 出错了，已经停下"),
        (true, "quota") => format!("{n} has run out, stopped"),
        (true, "rate_limit") => format!("{n} had too many requests, stopped"),
        (true, "forbidden") => format!("{n} refused the request, stopped"),
        (true, "expired") => format!("{n} has expired, stopped"),
        (true, "invalid") => format!("The key of {n} is invalid, stopped"),
        (true, "off") => format!("{n} is off, stopped"),
        (true, "empty") => format!("{n} has no keys, stopped"),
        (true, _) => format!("{n} had an error, stopped"),
    };
    let body = match (en, s.until.is_some()) {
        (false, true) => "你选了单独用，所以没有换别的。它恢复后会自动接着用",
        (false, false) => "你选了单独用，所以没有换别的。打开大桥可以改成轮流用",
        (true, true) => "You chose “Just one”, so nothing else is used. It goes on by itself when it is back",
        (true, false) => "You chose “Just one”, so nothing else is used. Open BigBridge to take turns instead",
    };
    (title, body.into())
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

    /// 单独用的停下时只说一次；恢复后再停，才再说。
    #[tokio::test]
    async fn tells_once_when_the_only_one_stops() {
        let (_d, pool) = test_pool();
        let app = App::new(Arc::new(crate::proxy::forward::ProxyState::new(pool, Arc::new(|| {})).unwrap()));
        let k = {
            let mut c = app.st.pool.get().unwrap();
            let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            config::save_settings(&c, &config::SettingsPatch { port: Some(port), ..Default::default() }).unwrap();
            for name in ["智谱 GLM", "硅基流动"] {
                let id = platforms::create(&c, &platforms::NewPlatform { name: name.into(), api_url: "https://a.com".into(), ..Default::default() }).unwrap();
                keys::add_many(&mut c, id, "sk-aaaaaa1", "zh").unwrap();
            }
            keys::list_all(&c).unwrap().remove(0)
        };
        let rest = || keys::mark_quota(&app.st.pool.get().unwrap(), &k, None, "").unwrap();
        let back = || keys::reset(&app.st.pool.get().unwrap(), k.id).unwrap();
        app.start().await.unwrap();
        rest();
        assert_eq!(stopped(&app).unwrap(), None, "轮流用时没有停下这回事");
        back();
        app.st.set_strategy("one").unwrap();
        assert_eq!(stopped(&app).unwrap(), None);
        rest();
        let (title, body) = stopped(&app).unwrap().unwrap();
        assert_eq!(title, "智谱 GLM 用完了，已经停下");
        assert!(body.contains("恢复后会自动接着用"));
        assert_eq!(stopped(&app).unwrap(), None, "只说一次");
        back();
        assert_eq!(stopped(&app).unwrap(), None);
        rest();
        assert!(stopped(&app).unwrap().is_some());
        app.stop().await;
        assert_eq!(stopped(&app).unwrap(), None, "暂停时不说");
    }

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
