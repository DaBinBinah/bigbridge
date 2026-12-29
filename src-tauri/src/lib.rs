//! 大桥 BigBridge：免费 AI 额度，一座桥全接上。

mod app;
mod commands;
mod error;
mod proxy;
mod secret;
mod store;
mod transform;
mod tray;
mod window;

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use app::App;
use proxy::forward::ProxyState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("BIGBRIDGE_LOG").unwrap_or_else(|_| EnvFilter::new("warn,bigbridge_lib=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    tauri::Builder::default()
        // 必须第一个注册：重复打开时回到已有窗口，不再开一份
        .plugin(tauri_plugin_single_instance::init(|app, _, _| window::show(app)))
        .plugin(tauri_plugin_autostart::Builder::new().args([window::HIDDEN_ARG]).build())
        .setup(|app| Ok(setup(app.handle())?))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::add_platform,
            commands::update_platform,
            commands::delete_platform,
            commands::reorder_platforms,
            commands::fetch_models,
            commands::add_keys,
            commands::update_key,
            commands::replace_key,
            commands::delete_key,
            commands::test_key,
            commands::start_server,
            commands::stop_server,
            commands::save_settings,
            commands::get_autostart,
            commands::set_autostart,
            commands::copy_address,
            commands::copy_local_key,
            commands::regenerate_local_key,
            commands::list_records,
            commands::clear_records,
            commands::window_ready,
        ])
        .build(tauri::generate_context!())
        .expect("大桥启动失败")
        .run(|_app, _event| {
            // Mac：窗口关掉后点程序坞图标，重新打开窗口
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                window::show(_app);
            }
        });
}

fn setup(handle: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let dir = handle.path().app_data_dir()?;
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let pool = store::open(&dir.join("bigbridge.db"))?;

    let bell = Arc::new(Notify::new());
    let ring = bell.clone();
    let st = Arc::new(ProxyState::new(pool, Arc::new(move || ring.notify_one()))?);
    handle.manage(App::new(st));
    window::setup(handle);
    if let Err(e) = tray::build(handle) {
        tracing::warn!("托盘图标没有显示出来：{e}");
    }

    // 有变化就刷新界面和托盘。短时间内的多次变化合成一次，请求再多也不卡
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            // 没有变化也隔一会儿看一次：休息到期后托盘文字要跟着变
            let changed = tokio::time::timeout(Duration::from_secs(20), bell.notified()).await.is_ok();
            if changed {
                let _ = h.emit("changed", ());
            }
            tray::refresh(&h);
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });

    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = h.state::<App>().start().await {
            tracing::warn!("{e}");
        }
    });
    Ok(())
}
