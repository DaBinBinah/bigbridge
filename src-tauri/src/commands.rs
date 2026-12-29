//! 界面能调用的全部入口。返回给界面的 Key 都是遮过的。

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

use crate::app::{App, Snapshot};
use crate::error::{msg, AppError, AppResult};
use crate::proxy::{forward, models, probe};
use crate::store::config::{self, SettingsPatch};
use crate::store::platforms::{self, NewPlatform, PlatformPatch};
use crate::store::records::{self, RequestRecord};
use crate::store::keys::NewKey;
use crate::store::choice::{self, Only};
use crate::store::{self, keys, model_list, DbPool};
use crate::update;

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

/// 界面确认过、要保存的一个平台和它的 Key。
#[derive(Deserialize)]
pub struct SaveItem {
    #[serde(flatten)]
    platform: NewPlatform,
    keys: Vec<NewKey>,
}

#[derive(Default, Serialize)]
pub struct Saved {
    added: usize,
    duplicate: usize,
}

/// 一次粘贴的全部平台一起保存；有一个出错就一个都不加。已经有这个平台就把 Key 加进去。
#[tauri::command]
pub fn save_platforms(app: State<App>, items: Vec<SaveItem>) -> AppResult<Saved> {
    let lang = app.settings()?.language;
    let (mut touched, mut saved) = (vec![], vec![]);
    let r = edit(&app, |c| {
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut out = Saved::default();
        for i in &items {
            let id = match platforms::find_same(&tx, &i.platform.api_url, &i.platform.format)? {
                Some(p) => {
                    platforms::update(&tx, p.id, &PlatformPatch { enabled: Some(true), ..Default::default() })?;
                    model_list::take_in(&tx, p.id, &i.platform)?;
                    p.id
                }
                None => platforms::create(&tx, &i.platform)?,
            };
            let (a, d) = keys::add_list(&tx, id, &i.keys, &lang)?;
            out.added += a;
            out.duplicate += d;
            saved.push(id);
            if i.keys.iter().any(|k| k.ok) {
                model_list::default_works(&tx, id, i.platform.model.trim())?;
                touched.push(id);
            }
        }
        tx.commit()?;
        Ok(out)
    })?;
    // 刚测通过，之前的“平台出错”不算数了
    touched.into_iter().for_each(|id| app.st.breakers.force_close(id));
    // 测试时已经拿到列表的不会再拉；没拿到的在后台补一次
    let st = app.st.clone();
    tauri::async_runtime::spawn(async move {
        for id in saved {
            let _ = models::refresh(&st, id, false).await;
        }
    });
    Ok(r)
}

/// 自动测试：试出网址、格式和模型。Key 只发给这一个网址。
#[tauri::command]
pub async fn probe_platform(app: State<'_, App>, input: probe::Input) -> AppResult<probe::Outcome> {
    let r = probe::probe(&app.st, input).await;
    app.st.changed();
    r
}

/// 这些 Key 是不是已经有了：有就返回“平台 备注”。
#[tauri::command]
pub fn find_known(app: State<App>, keys: Vec<String>) -> AppResult<Vec<Option<String>>> {
    let c = app.st.pool.get()?;
    keys.iter().map(|k| Ok(keys::find(&c, k)?.map(|(p, l)| format!("{p} {l}")))).collect()
}

/// 只在用户点“粘贴”时读一次剪贴板。
#[tauri::command]
pub fn read_clipboard() -> String {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default()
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

/// 换一种用法：rotate、drain 或 one。
#[tauri::command]
pub fn set_strategy(app: State<App>, to: String) -> AppResult<()> {
    app.st.set_strategy(&to)
}

/// 单独用时，只用这个平台或这把 Key。
#[tauri::command]
pub fn use_only(app: State<App>, target: Only) -> AppResult<()> {
    app.st.choose(target)
}

/// 用户看过主页那条提示了。
#[tauri::command]
pub fn dismiss_notice(app: State<App>) -> AppResult<()> {
    edit(&app, |c| choice::seen(c))
}

// ---------- 模型 ----------

/// 拉取模型列表。没拿到时返回原因代号，原来的列表不动。
#[tauri::command]
pub async fn fetch_models(app: State<'_, App>, platform_id: i64, force: bool) -> AppResult<Option<&'static str>> {
    models::refresh(&app.st, platform_id, force).await
}

/// 检查默认模型，平台上没有就自动换一个。
#[tauri::command]
pub async fn check_model(app: State<'_, App>, platform_id: i64) -> AppResult<()> {
    models::check_default(&app.st, platform_id).await
}

#[tauri::command]
pub async fn set_default_model(app: State<'_, App>, platform_id: i64, name: String) -> AppResult<&'static str> {
    models::set_default(&app.st, platform_id, &name).await
}

#[tauri::command]
pub async fn add_models(app: State<'_, App>, platform_id: i64, names: Vec<String>) -> AppResult<Vec<models::Added>> {
    models::add(&app.st, platform_id, names).await
}

#[tauri::command]
pub fn remove_model(app: State<App>, platform_id: i64, name: String) -> AppResult<()> {
    edit(&app, |c| model_list::remove(c, platform_id, &name))
}

/// 用户看过“默认模型已换掉”的提示了。
#[tauri::command]
pub fn dismiss_model_note(app: State<App>, platform_id: i64) -> AppResult<()> {
    edit(&app, |c| model_list::note_seen(c, platform_id))
}

// ---------- Key ----------

/// 返回（新加几把，重复几把）。
#[tauri::command]
pub fn add_keys(app: State<App>, platform_id: i64, keys: Vec<NewKey>) -> AppResult<(usize, usize)> {
    let lang = app.settings()?.language;
    edit(&app, |c| {
        let tx = c.transaction()?;
        let r = keys::add_list(&tx, platform_id, &keys, &lang)?;
        tx.commit()?;
        Ok(r)
    })
}

#[tauri::command]
pub fn update_key(app: State<App>, id: i64, label: Option<String>, enabled: Option<bool>) -> AppResult<()> {
    edit(&app, |c| keys::update(c, id, label.as_deref(), enabled))
}

#[tauri::command]
pub fn replace_key(app: State<App>, id: i64, key: NewKey) -> AppResult<()> {
    edit(&app, |c| keys::replace(c, id, &key.key, &key.expiry))
}

/// 改有效期。原来已经过期的，重新测试一次；返回测试结果代号，没测就是 None。
#[tauri::command]
pub async fn set_key_expiry(app: State<'_, App>, id: i64, expiry: String) -> AppResult<Option<&'static str>> {
    change_expiry(&app, id, &expiry).await
}

async fn change_expiry(app: &App, id: i64, expiry: &str) -> AppResult<Option<&'static str>> {
    let was = keys::get(&*app.st.pool.get()?, id)?;
    let late = was.expired(crate::store::now_ms());
    let wanted = keys::PlatformKey { expiry: store::expiry::clean(expiry)?, ..was };
    // 先测再改日期：测试没完成之前，别的软件用不到这把 Key
    let code = if late && !wanted.expired(crate::store::now_ms()) { Some(forward::test_key(&app.st, id).await?) } else { None };
    edit(app, |c| keys::set_expiry(c, id, expiry))?;
    Ok(code)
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

/// 复制给别的软件用的网址、Key、模型。完整 Key 只进剪贴板，不进界面。
#[tauri::command]
pub fn copy_connection(app: State<App>, what: String) -> AppResult<()> {
    let (url, key) = (app.address()?, config::local_key(&*app.st.pool.get()?)?);
    copy_text(match what.as_str() {
        "url" => url,
        "key" => key,
        "model" => "auto".into(),
        _ if app.settings()?.language == "en" => format!("URL: {url}\nKey: {key}\nModel: auto"),
        _ => format!("网址：{url}\nKey：{key}\n模型：auto"),
    })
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

// ---------- 分享图片 ----------

const SHARE_W: usize = 1200;
const SHARE_H: usize = 900;

fn raw<'a>(req: &'a tauri::ipc::Request) -> AppResult<&'a [u8]> {
    match req.body() {
        tauri::ipc::InvokeBody::Raw(b) => Ok(b),
        _ => msg("图片没有生成好，请再试一次"),
    }
}

/// 复制图片：界面传来的是画好的像素。
#[tauri::command]
pub fn copy_image(request: tauri::ipc::Request) -> AppResult<()> {
    let px = raw(&request)?;
    if px.len() != SHARE_W * SHARE_H * 4 {
        return msg("图片没有生成好，请再试一次");
    }
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_image(arboard::ImageData { width: SHARE_W, height: SHARE_H, bytes: px.into() }))
        .map_err(|e| AppError::Msg(format!("复制失败：{e}")))
}

/// 保存图片：打开系统的保存窗口。用户取消时返回 false。
#[tauri::command]
pub async fn save_image(handle: AppHandle, request: tauri::ipc::Request<'_>) -> AppResult<bool> {
    let png = raw(&request)?.to_vec();
    let name = format!("BigBridge-{}.png", store::tokens::today());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut d = handle.dialog().file().set_file_name(name).add_filter("PNG", &["png"]);
    if let Some(w) = handle.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    d.save_file(move |p| {
        let _ = tx.send(p);
    });
    let Some(path) = rx.await.ok().flatten() else { return Ok(false) };
    let path = path.into_path().map_err(|e| AppError::Msg(format!("保存失败：{e}")))?;
    std::fs::write(path, png)?;
    Ok(true)
}

// ---------- 窗口 ----------

/// 关于页的链接，用系统默认浏览器打开。只认配置文件里的这几个。
#[tauri::command]
pub fn open_link(id: String) -> AppResult<()> {
    let about: serde_json::Value = serde_json::from_str(include_str!("../../src/config/about.json")).unwrap_or_default();
    let url = about["links"].as_array().into_iter().flatten().find(|l| l["id"] == id.as_str()).and_then(|l| l["url"].as_str());
    let Some(url) = url else { return msg("没有这个链接") };
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| AppError::Msg(format!("浏览器没有打开：{e}")))
}

/// 托盘小窗里点了按钮：打开主窗口并翻到那一页。
#[tauri::command]
pub fn go(handle: AppHandle, page: String) {
    crate::window::hide_popup(&handle);
    crate::window::go(&handle, &page);
}

#[tauri::command]
pub fn quit_app(handle: AppHandle) {
    handle.exit(0);
}

// ---------- 在线更新 ----------

/// 设置页的“检查更新”。返回有没有新版本。
#[tauri::command]
pub async fn check_update(handle: AppHandle, app: State<'_, App>) -> AppResult<bool> {
    app.check_update(update::builder(&handle)?).await
}

/// 点了“立即更新”或“再试一次”：只下载，不安装。
#[tauri::command]
pub async fn download_update(app: State<'_, App>) -> AppResult<()> {
    app.download_update().await;
    Ok(())
}

#[tauri::command]
pub fn cancel_update(app: State<App>) {
    app.cancel_update();
}

/// 点了“重新打开大桥”：等请求结束，装好，再打开新版本。
#[tauri::command]
pub async fn install_update(handle: AppHandle, app: State<'_, App>) -> AppResult<()> {
    if app.install_update(update::WAIT).await {
        handle.restart();
    }
    Ok(())
}

/// 界面画好了再显示窗口，避免闪白。开机启动时不弹窗。
#[tauri::command]
pub fn window_ready(handle: AppHandle, window: tauri::WebviewWindow) {
    // 数据库没打开：只显示那句提示，不显示空窗口
    let Some(app) = handle.try_state::<App>() else { return };
    if window.label() == crate::window::POPUP {
        crate::window::show_popup(&handle);
    } else if crate::update::just_updated(&app) || !std::env::args().any(|a| a == crate::window::HIDDEN_ARG) {
        crate::window::show(&handle);
    }
}
