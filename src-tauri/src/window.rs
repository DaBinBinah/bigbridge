//! 主窗口和托盘小窗：显示、关闭时留在后台、标题和深浅色。

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, Rect, Theme, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::app::App;

/// 开机启动时带上这个参数，只在托盘里运行，不弹窗口。
pub const HIDDEN_ARG: &str = "--hidden";
/// 托盘小窗的代号
pub const POPUP: &str = "tray";
const POPUP_W: f64 = 340.0;
const POPUP_H: f64 = 372.0;

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// 打开主窗口并翻到某一页：home、connect、about。
pub fn go(app: &AppHandle, page: &str) {
    show(app);
    let _ = app.emit_to("main", "go", page);
}

pub fn setup(app: &AppHandle) {
    app.manage(PopupHidden(Mutex::new(None)));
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
    let Ok(s) = app.state::<App>().settings() else { return };
    let want = match s.theme.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    };
    if let Some(p) = app.get_webview_window(POPUP) {
        let _ = p.set_theme(want);
    }
    let Some(w) = app.get_webview_window("main") else { return };
    let _ = w.set_title(if s.language == "en" { "BigBridge" } else { "大桥" });
    let _ = w.set_theme(want);
    let dark = want.or_else(|| w.theme().ok()) == Some(Theme::Dark);
    let bg = if dark { Color(0x1B, 0x1C, 0x1F, 255) } else { Color(0xF3, 0xF4, 0xF6, 255) };
    let _ = w.set_background_color(Some(bg));
}

// ---------- 托盘小窗 ----------

/// 小窗上次收起的时间：点图标会先让小窗失去焦点而收起，不能马上又打开。
struct PopupHidden(Mutex<Option<Instant>>);

pub fn hide_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP).filter(|w| w.is_visible().unwrap_or(false)) {
        let _ = w.hide();
        *app.state::<PopupHidden>().0.lock().unwrap() = Some(Instant::now());
    }
}

pub fn show_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 点了托盘图标：开着就收起，没开就在图标旁边打开。第一次点才创建，平时不占内存。
pub fn toggle_popup(app: &AppHandle, icon: Rect) {
    if app.get_webview_window(POPUP).is_some_and(|w| w.is_visible().unwrap_or(false)) {
        return hide_popup(app);
    }
    let just_hidden = app.state::<PopupHidden>().0.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(300));
    if just_hidden {
        return;
    }
    if let Some(w) = app.get_webview_window(POPUP) {
        place(&w, icon);
        show_popup(app);
        return;
    }
    let theme = app.get_webview_window("main").and_then(|w| w.theme().ok());
    let b = WebviewWindowBuilder::new(app, POPUP, WebviewUrl::default())
        .title("BigBridge")
        .inner_size(POPUP_W, POPUP_H)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .theme(theme);
    match b.build() {
        Ok(w) => {
            place(&w, icon);
            let handle = app.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::Focused(false) = e {
                    hide_popup(&handle);
                }
            });
            // 画好后由 window_ready 显示
        }
        // 小窗打不开就直接开主窗口
        Err(e) => {
            tracing::warn!("托盘小窗没有打开：{e}");
            show(app);
        }
    }
}

/// 放在图标正下方或正上方，不超出屏幕。
fn place(w: &tauri::WebviewWindow, icon: Rect) {
    let at: PhysicalPosition<f64> = icon.position.to_physical(1.0);
    let monitor = w.monitor_from_point(at.x, at.y).ok().flatten().or_else(|| w.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let scale = m.scale_factor();
    let size = icon.size.to_physical::<f64>(scale);
    let area = m.work_area();
    let (left, top) = (area.position.x as f64, area.position.y as f64);
    let (right, bottom) = (left + area.size.width as f64, top + area.size.height as f64);
    let _ = w.set_position(spot((at.x, at.y, size.width, size.height), (left, top, right, bottom), scale));
}

fn spot(icon: (f64, f64, f64, f64), area: (f64, f64, f64, f64), scale: f64) -> PhysicalPosition<i32> {
    let (w, h, gap) = (POPUP_W * scale, POPUP_H * scale, 6.0 * scale);
    let (x, y, iw, ih) = icon;
    let (left, top, right, bottom) = area;
    let below = y + ih / 2.0 < (top + bottom) / 2.0;
    let py = if below { y + ih + gap } else { y - h - gap };
    let fit = |v: f64, lo: f64, hi: f64| v.min(hi).max(lo);
    PhysicalPosition::new(
        fit(x + iw / 2.0 - w / 2.0, left + gap, right - w - gap) as i32,
        fit(py, top + gap, bottom - h - gap) as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_stays_on_screen_next_to_the_icon() {
        // Mac：菜单栏在上面，图标靠近右边
        let p = spot((2800.0, 0.0, 60.0, 48.0), (0.0, 50.0, 2880.0, 1800.0), 2.0);
        assert_eq!((p.x, p.y), (2880 - 680 - 12, 62));
        // Windows：任务栏在下面
        let p = spot((1600.0, 1040.0, 24.0, 40.0), (0.0, 0.0, 1920.0, 1040.0), 1.0);
        assert_eq!((p.x, p.y), (1442, 1040 - 372 - 6));
        // 副屏在左边，坐标是负数
        let p = spot((-900.0, 0.0, 30.0, 24.0), (-1920.0, 25.0, 0.0, 1080.0), 1.0);
        assert_eq!((p.x, p.y), (-1055, 31));
    }
}
