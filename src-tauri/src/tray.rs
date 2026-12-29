//! 托盘小菜单：运行状态、正在用的平台、打开大桥、复制地址、暂停或启动、退出。

use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::app::App;

/// 菜单上会变的文字，顺序固定。
const COUNT: usize = 6;

pub struct Tray {
    items: [MenuItem<Wry>; COUNT],
    shown: Mutex<[String; COUNT]>,
}

fn texts(app: &App) -> [String; COUNT] {
    let en = app.settings().is_ok_and(|s| s.language == "en");
    let pick = |zh: &str, e: &str| if en { e.to_string() } else { zh.to_string() };
    let st = app.status();
    let state = match (st.running, st.error.is_empty()) {
        (true, _) => pick("运行中", "Running"),
        (false, true) => pick("已暂停", "Paused"),
        (false, false) => pick("没有启动，请打开大桥查看", "Not started, open BigBridge"),
    };
    let using = match app.current() {
        Some(c) => pick("正在用：", "Using: ") + &format!("{} · {}", c.platform, c.key_label),
        None => pick("暂时没有可用的 Key", "No key available"),
    };
    [
        state,
        using,
        pick("打开大桥", "Open BigBridge"),
        pick("复制地址", "Copy address"),
        if st.running { pick("暂停", "Pause") } else { pick("启动", "Start") },
        pick("退出", "Quit"),
    ]
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let t = texts(&app.state::<App>());
    let item = |id: &str, i: usize, on: bool| MenuItem::with_id(app, id, &t[i], on, None::<&str>);
    let items = [
        item("state", 0, false)?,
        item("using", 1, false)?,
        item("open", 2, true)?,
        item("copy", 3, true)?,
        item("toggle", 4, true)?,
        item("quit", 5, true)?,
    ];
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[&items[0], &items[1], &line()?, &items[2], &items[3], &items[4], &line()?, &items[5]],
    )?;
    let mut b = TrayIconBuilder::with_id("main")
        .tooltip("BigBridge")
        .menu(&menu)
        // Mac 习惯点一下就出菜单；Windows 习惯左键打开窗口、右键出菜单
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => crate::window::show(app),
            "copy" => {
                let r = app.state::<App>().address().and_then(crate::commands::copy_text);
                if let Err(e) = r {
                    tracing::warn!("{e}");
                }
            }
            "toggle" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let a = app.state::<App>();
                    if a.status().running {
                        a.stop().await;
                    } else if a.start().await.is_err() {
                        // 启动不了时打开窗口，让用户看到原因
                        crate::window::show(&app);
                    }
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            let left = matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. });
            if left && !cfg!(target_os = "macos") {
                crate::window::show(tray.app_handle());
            }
        });
    if cfg!(target_os = "macos") {
        // 单色图标，系统会按菜单栏深浅自动变色
        b = b.icon(tauri::include_image!("icons/tray-template.png")).icon_as_template(true);
    } else if let Some(i) = app.default_window_icon() {
        b = b.icon(i.clone());
    }
    b.build(app)?;
    app.manage(Tray { items, shown: Mutex::new(t) });
    Ok(())
}

/// 文字有变化才更新。
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else { return };
    let now = texts(&app.state::<App>());
    let mut shown = tray.shown.lock().unwrap();
    for (i, t) in now.into_iter().enumerate() {
        if shown[i] != t {
            let _ = tray.items[i].set_text(&t);
            shown[i] = t;
        }
    }
}
