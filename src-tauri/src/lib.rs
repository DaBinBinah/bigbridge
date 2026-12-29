//! 大桥 BigBridge：免费 AI 额度，大桥全接上。

mod app;
mod commands;
mod error;
mod proxy;
mod remind;
mod secret;
mod store;
mod transform;
mod tray;
mod update;
mod window;

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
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
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| Ok(setup(app.handle())?))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::save_platforms,
            commands::probe_platform,
            commands::find_known,
            commands::read_clipboard,
            commands::update_platform,
            commands::delete_platform,
            commands::reorder_platforms,
            commands::set_strategy,
            commands::use_only,
            commands::dismiss_notice,
            commands::fetch_models,
            commands::check_model,
            commands::set_default_model,
            commands::add_models,
            commands::remove_model,
            commands::dismiss_model_note,
            commands::add_keys,
            commands::update_key,
            commands::replace_key,
            commands::set_key_expiry,
            commands::delete_key,
            commands::test_key,
            commands::start_server,
            commands::stop_server,
            commands::save_settings,
            commands::get_autostart,
            commands::set_autostart,
            commands::copy_connection,
            commands::regenerate_local_key,
            commands::list_records,
            commands::clear_records,
            commands::check_update,
            commands::download_update,
            commands::cancel_update,
            commands::install_update,
            commands::copy_image,
            commands::save_image,
            commands::open_link,
            commands::go,
            commands::quit_app,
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
    let pool = match store::open(&dir.join("bigbridge.db")) {
        Ok(p) => p,
        Err(e) => {
            // 说清楚原因再退出。这时还没有数据，窗口不会显示出来
            tracing::error!("{e}");
            let h = handle.clone();
            handle.dialog().message(e.to_string()).title("大桥没有打开").kind(MessageDialogKind::Error).show(move |_| h.exit(1));
            return Ok(());
        }
    };

    let bell = Arc::new(Notify::new());
    let ring = bell.clone();
    let st = Arc::new(ProxyState::new(pool, Arc::new(move || ring.notify_one()))?);
    handle.manage(App::new(st));
    window::setup(handle);
    #[cfg(target_os = "macos")]
    mac_menu(handle)?;
    if let Err(e) = tray::build(handle) {
        tracing::warn!("托盘图标没有显示出来：{e}");
    }

    // 有变化就刷新界面和托盘。短时间内的多次变化合成一次，请求再多也不卡
    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = h.state::<App>().glance();
        loop {
            // 没有变化也隔一会儿看一次：休息到期后，正在用谁会自己变
            let changed = tokio::time::timeout(Duration::from_secs(20), bell.notified()).await.is_ok();
            let now = h.state::<App>().glance();
            if changed || now != last {
                let _ = h.emit("changed", ());
            }
            last = now;
            tray::refresh(&h);
            remind::check(&h);
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    });

    let h = handle.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = h.state::<App>().start().await {
            tracing::warn!("{e}");
        }
    });

    // 默认模型还没确认过能不能用的平台，打开软件后各测一次；测通过以后不再测
    let st = handle.state::<App>().st.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let on = st.pool.get().map_err(Into::into).and_then(|c| store::platforms::list(&c)).unwrap_or_default();
        for p in on.into_iter().filter(|p| p.enabled) {
            if let Err(e) = proxy::models::check_default(&st, p.id).await {
                tracing::warn!("{e}");
            }
        }
    });
    update::watch(handle.clone());
    Ok(())
}

/// Mac 屏幕顶上的应用菜单。“编辑”一栏不能少，不然 ⌘C、⌘V 用不了。
#[cfg(target_os = "macos")]
fn mac_menu(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let en = app.state::<App>().settings().is_ok_and(|s| s.language == "en");
    let t = |zh: &'static str, e: &'static str| if en { e } else { zh };
    let about = MenuItemBuilder::with_id("about", t("关于大桥", "About BigBridge")).build(app)?;
    let main = SubmenuBuilder::new(app, "BigBridge")
        .item(&about)
        .separator()
        .hide_with_text(t("隐藏大桥", "Hide BigBridge"))
        .hide_others_with_text(t("隐藏其他", "Hide Others"))
        .separator()
        .quit_with_text(t("退出大桥", "Quit BigBridge"))
        .build()?;
    let edit = SubmenuBuilder::new(app, t("编辑", "Edit"))
        .undo_with_text(t("撤销", "Undo"))
        .redo_with_text(t("重做", "Redo"))
        .separator()
        .cut_with_text(t("剪切", "Cut"))
        .copy_with_text(t("拷贝", "Copy"))
        .paste_with_text(t("粘贴", "Paste"))
        .select_all_with_text(t("全选", "Select All"))
        .build()?;
    let window = SubmenuBuilder::new(app, t("窗口", "Window"))
        .minimize_with_text(t("最小化", "Minimize"))
        .close_window_with_text(t("关闭窗口", "Close Window"))
        .build()?;
    app.set_menu(MenuBuilder::new(app).items(&[&main, &edit, &window]).build()?)?;
    app.on_menu_event(|app, e| {
        if e.id() == "about" {
            window::go(app, "about");
        }
    });
    Ok(())
}
