//! 界面能调用的全部入口。返回给界面的 Key 都是遮过的。

use serde::Deserialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::app::{App, Snapshot};
use crate::error::{msg, AppError, AppResult};
use crate::proxy::{forward, models};
use crate::store::config::{self, SettingsPatch};
use crate::store::platforms::{self, NewPlatform, PlatformPatch};
use crate::store::records::{self, RequestRecord};
use crate::store::{keys, DbPool};

type Conn = r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>;

/// 改数据库，然后通知界面刷新。
fn edit<T>(app: &App, f: impl FnOnce(&mut Conn) -> AppResult<T>) -> AppResult<T> {
    let pool: &DbPool = &app.st.pool;
    let r = f(&mut pool.get()?)?;
    app.st.changed();
    Ok(r)
}

#[tauri::command]
pub fn get_snapshot(app: State<App>) -> AppResult<Snapshot> {
    app.snapshot()
}

// ---------- 平台 ----------

#[derive(Deserialize)]
pub struct AddPlatform {
    #[serde(flatten)]
    platform: NewPlatform,
    /// 一行一把
    keys: String,
}

#[tauri::command]
pub fn add_platform(app: State<App>, input: AddPlatform) -> AppResult<i64> {
    if input.platform.model.trim().is_empty() {
        return msg("请选一个默认模型，或直接手填模型名");
    }
    let lang = app.settings()?.language;
    edit(&app, |c| {
        let id = platforms::create(c, &input.platform)?;
        // Key 有问题就整个不加，免得留下一个空平台
        if let Err(e) = keys::add_many(c, id, &input.keys, &lang) {
            platforms::delete(c, id)?;
            return Err(e);
        }
        Ok(id)
    })
}

#[tauri::command]
pub fn update_platform(app: State<App>, id: i64, patch: PlatformPatch) -> AppResult<()> {
    let new_url = patch.api_url.is_some();
    edit(&app, |c| platforms::update(c, id, &patch))?;
    if new_url {
        // 换了地址，之前的“平台出错”不算数了
        app.st.breakers.force_close(id);
    }
    Ok(())
}

#[tauri::command]
pub fn delete_platform(app: State<App>, id: i64) -> AppResult<()> {
    app.st.breakers.force_close(id);
    edit(&app, |c| platforms::delete(c, id))
}

#[tauri::command]
pub fn reorder_platforms(app: State<App>, ids: Vec<i64>) -> AppResult<()> {
    edit(&app, |c| platforms::reorder(c, &ids))
}

/// 拉取模型列表。添加平台时用刚粘贴的 Key；已有平台用它自己的 Key，并把列表存下来。
#[tauri::command]
pub async fn fetch_models(
    app: State<'_, App>,
    platform_id: Option<i64>,
    api_url: Option<String>,
    format: Option<String>,
    key: Option<String>,
) -> AppResult<Vec<String>> {
    let client = app.st.client();
    let Some(id) = platform_id else {
        let url = platforms::clean_url(&api_url.unwrap_or_default())?;
        let Some(key) = keys::first_key(&key.unwrap_or_default())? else { return msg("先粘贴一把 Key") };
        return models::fetch(&client, &url, format.as_deref() == Some("claude"), &key).await;
    };
    let (p, key) = {
        let c = app.st.pool.get()?;
        let p = platforms::get(&c, id)?;
        let mut mine: Vec<_> = keys::list_all(&c)?.into_iter().filter(|k| k.platform_id == id).collect();
        // 失效的排到最后
        mine.sort_by_key(|k| (k.status == "invalid", !k.enabled));
        (p, mine.into_iter().next().map(|k| k.api_key))
    };
    let Some(key) = key else { return msg("先添加一把 Key") };
    let list = models::fetch(&client, &p.api_url, p.is_claude(), &key).await?;
    edit(&app, |c| platforms::update(c, id, &PlatformPatch { models: Some(list.clone()), ..Default::default() }))?;
    Ok(list)
}

// ---------- Key ----------

/// 返回（新加几把，重复几把）。
#[tauri::command]
pub fn add_keys(app: State<App>, platform_id: i64, text: String) -> AppResult<(usize, usize)> {
    let lang = app.settings()?.language;
    edit(&app, |c| keys::add_many(c, platform_id, &text, &lang))
}

#[tauri::command]
pub fn update_key(app: State<App>, id: i64, label: Option<String>, enabled: Option<bool>) -> AppResult<()> {
    edit(&app, |c| keys::update(c, id, label.as_deref(), enabled))
}

#[tauri::command]
pub fn replace_key(app: State<App>, id: i64, key: String) -> AppResult<()> {
    edit(&app, |c| keys::replace(c, id, &key))
}

#[tauri::command]
pub fn delete_key(app: State<App>, id: i64) -> AppResult<()> {
    edit(&app, |c| keys::delete(c, id))
}

#[tauri::command]
pub async fn test_key(app: State<'_, App>, id: i64) -> AppResult<&'static str> {
    forward::test_key(&app.st, id).await
}

// ---------- 服务和设置 ----------

#[tauri::command]
pub async fn start_server(app: State<'_, App>) -> AppResult<()> {
    app.start().await
}

#[tauri::command]
pub async fn stop_server(app: State<'_, App>) -> AppResult<()> {
    app.stop().await;
    Ok(())
}

#[tauri::command]
pub async fn save_settings(handle: AppHandle, app: State<'_, App>, patch: SettingsPatch) -> AppResult<()> {
    app.save_settings(patch).await?;
    crate::window::apply_look(&handle);
    Ok(())
}

#[tauri::command]
pub fn get_autostart(handle: AppHandle) -> bool {
    handle.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn set_autostart(handle: AppHandle, on: bool) -> AppResult<()> {
    let a = handle.autolaunch();
    let r = if on { a.enable() } else { a.disable() };
    // 本来就没开过，关闭时会报“找不到”，不算错
    match r {
        Err(e) if on || a.is_enabled().unwrap_or(false) => msg(format!("开机启动没有设置成功：{e}")),
        _ => Ok(()),
    }
}

pub fn copy_text(text: String) -> AppResult<()> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|e| AppError::Msg(format!("复制失败：{e}")))
}

#[tauri::command]
pub fn copy_address(app: State<App>) -> AppResult<()> {
    copy_text(app.address()?)
}

#[tauri::command]
pub fn copy_local_key(app: State<App>) -> AppResult<()> {
    let key = config::local_key(&*app.st.pool.get()?)?;
    copy_text(key)
}

#[tauri::command]
pub fn regenerate_local_key(app: State<App>) -> AppResult<()> {
    edit(&app, |c| config::new_local_key(c).map(|_| ()))
}

// ---------- 记录 ----------

#[tauri::command]
pub fn list_records(app: State<App>) -> AppResult<Vec<RequestRecord>> {
    records::list_recent(&*app.st.pool.get()?)
}

#[tauri::command]
pub fn clear_records(app: State<App>) -> AppResult<()> {
    edit(&app, |c| records::clear(c))
}

/// 界面画好了再显示窗口，避免闪白。开机启动时不弹窗。
#[tauri::command]
pub fn window_ready(handle: AppHandle) {
    if !std::env::args().any(|a| a == crate::window::HIDDEN_ARG) {
        crate::window::show(&handle);
    }
}
