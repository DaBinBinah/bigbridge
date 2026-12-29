//! 主窗口：显示、关闭时留在托盘、标题和深浅色。

use tauri::window::Color;
use tauri::{AppHandle, Manager, Theme, WindowEvent};

use crate::app::App;

/// 开机启动时带上这个参数，只在托盘里运行，不弹窗口。
pub const HIDDEN_ARG: &str = "--hidden";

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn setup(app: &AppHandle) {
    apply_look(app);
    let Some(w) = app.get_webview_window("main") else { return };
    let (win, handle) = (w.clone(), app.clone());
    w.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } => {
            let keep = handle.state::<App>().settings().map_or(true, |s| s.close_to_tray);
            if keep {
                api.prevent_close();
                let _ = win.hide();
            } else {
                handle.exit(0);
            }
        }
        WindowEvent::ThemeChanged(_) => apply_look(&handle),
        _ => {}
    });
}

/// 标题跟语言走；窗口底色跟深浅色走。
pub fn apply_look(app: &AppHandle) {
    let (Some(w), Ok(s)) = (app.get_webview_window("main"), app.state::<App>().settings()) else { return };
    let _ = w.set_title(if s.language == "en" { "BigBridge" } else { "大桥" });
    let want = match s.theme.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    };
    let _ = w.set_theme(want);
    let dark = want.or_else(|| w.theme().ok()) == Some(Theme::Dark);
    let bg = if dark { Color(0x1B, 0x1C, 0x1F, 255) } else { Color(0xF3, 0xF4, 0xF6, 255) };
    let _ = w.set_background_color(Some(bg));
}
