//! 用本机的假官网测。`test.app.tar.gz` 是一个假的新版本，签名用的钥匙做完就扔了。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};

use super::*;
use crate::proxy::forward::ProxyState;
use crate::store::config::SettingsPatch;
use crate::store::platforms::{self, NewPlatform};
use crate::store::{self, keys, tokens};

const PACKAGE: &[u8] = include_bytes!("test.app.tar.gz");
const SIGN: &str = include_str!("test.app.tar.gz.sig");
const PUBKEY: &str = include_str!("test.pub");
const NEW_APP: &str = "新版 0.2.0\n";

#[derive(Clone, Copy, PartialEq)]
enum Send {
    Good,
    /// 内容被人改过
    Tampered,
    /// 发一半断开
    Cut,
    /// 发一半后一直不动
    Stuck,
    Missing,
}

struct Site {
    manifest: Mutex<Option<String>>,
    send: Mutex<Send>,
    seen: Mutex<Vec<(String, HeaderMap)>>,
}

async fn serve(State(s): State<Arc<Site>>, uri: Uri, headers: HeaderMap) -> Response {
    s.seen.lock().unwrap().push((uri.to_string(), headers));
    if uri.path() == "/latest.json" {
        return match s.manifest.lock().unwrap().clone() {
            Some(m) => m.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    let how = *s.send.lock().unwrap();
    let body = match how {
        Send::Missing => return StatusCode::NOT_FOUND.into_response(),
        Send::Good => Body::from(PACKAGE),
        Send::Tampered => {
            let mut b = PACKAGE.to_vec();
            *b.last_mut().unwrap() ^= 1;
            Body::from(b)
        }
        Send::Cut | Send::Stuck => Body::from_stream(futures::stream::unfold(0, move |i| async move {
            match i {
                0 => Some((Ok(Bytes::from_static(&PACKAGE[..100])), 1)),
                _ if how == Send::Stuck => futures::future::pending().await,
                _ => {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    Some((Err(std::io::Error::other("断开")), 2))
                }
            }
        })),
    };
    ([("content-length", PACKAGE.len().to_string())], body).into_response()
}

/// 一台装着旧版的假电脑，加一个假官网。
struct Bed {
    dir: tempfile::TempDir,
    app: tauri::App<MockRuntime>,
    site: Arc<Site>,
    url: String,
    /// 通知过界面几次
    told: Arc<AtomicUsize>,
}

impl Bed {
    async fn new() -> Self {
        let site = Arc::new(Site { manifest: Mutex::new(None), send: Mutex::new(Send::Good), seen: Mutex::default() });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let router = Router::new().fallback(serve).with_state(site.clone());
        tokio::spawn(async move { axum::serve(l, router).await.unwrap() });

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("BigBridge.app/Contents/MacOS/bigbridge");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "旧版").unwrap();
        let pool = store::open(&dir.path().join("bigbridge.db")).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        config::save_settings(&pool.get().unwrap(), &SettingsPatch { port: Some(port), ..Default::default() }).unwrap();

        // 和正式配置一样，只换网址和钥匙
        let mut conf: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let mut conf = conf["plugins"]["updater"].take();
        assert_eq!(conf["endpoints"], json!(["https://bigbridge.szb123.com/latest.json"]));
        conf["pubkey"] = PUBKEY.trim().into();
        conf["endpoints"] = json!([format!("{url}/latest.json")]);
        let mut ctx = mock_context::<MockRuntime, _>(noop_assets());
        ctx.config_mut().plugins.0.insert("updater".into(), conf);
        let app = mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(ctx).unwrap();
        let told = Arc::new(AtomicUsize::new(0));
        let n = told.clone();
        app.manage(App::new(Arc::new(ProxyState::new(pool, Arc::new(move || _ = n.fetch_add(1, Ordering::SeqCst))).unwrap())));
        let bed = Self { dir, app, site, url, told };
        bed.publish("0.2.0");
        bed
    }

    fn publish(&self, version: &str) {
        let one = json!({ "url": format!("{}/new.tar.gz", self.url), "signature": SIGN.trim(), "size": 12_345_678 });
        let all: serde_json::Map<String, Value> =
            ["darwin-aarch64", "darwin-x86_64", "windows-x86_64", "linux-x86_64"].iter().map(|t| (t.to_string(), one.clone())).collect();
        self.manifest(json!({ "version": version, "notes": "甲\n乙", "pub_date": "2026-12-29T12:00:00Z", "platforms": all }).to_string());
    }
    fn manifest(&self, text: impl Into<String>) {
        *self.site.manifest.lock().unwrap() = Some(text.into());
    }
    fn send(&self, how: Send) {
        *self.site.send.lock().unwrap() = how;
    }
    fn bb(&self) -> tauri::State<'_, App> {
        self.app.state::<App>()
    }
    fn bin(&self) -> PathBuf {
        self.dir.path().join("BigBridge.app/Contents/MacOS/bigbridge")
    }
    fn installed(&self) -> String {
        std::fs::read_to_string(self.bin()).unwrap()
    }
    async fn check(&self) -> AppResult<bool> {
        self.bb().check_update(builder(self.app.handle()).unwrap().executable_path(self.bin())).await
    }
    fn view(&self) -> Option<Value> {
        let v = serde_json::to_value(self.bb().snapshot().unwrap()).unwrap()["update"].take();
        (!v.is_null()).then_some(v)
    }
    fn phase(&self) -> (String, String) {
        let v = self.view().unwrap();
        (v["phase"].as_str().unwrap().into(), v["reason"].as_str().unwrap().into())
    }
    async fn healthy(&self) -> bool {
        let port = self.bb().settings().unwrap().port;
        reqwest::Client::builder().no_proxy().build().unwrap().get(format!("http://127.0.0.1:{port}/health")).send().await.is_ok()
    }
}

fn is(phase: &str, reason: &str) -> (String, String) {
    (phase.into(), reason.into())
}

#[tokio::test]
async fn new_version_shows_up_but_nothing_is_downloaded_by_itself() {
    let b = Bed::new().await;
    let secret = "sk-abcdefghijklmnop9f2c";
    let local = {
        let mut c = b.bb().st.pool.get().unwrap();
        let p = NewPlatform { name: "甲".into(), api_url: "https://a.example.com/v1".into(), model: "m1".into(), ..Default::default() };
        let id = platforms::create(&c, &p).unwrap();
        keys::add_many(&mut c, id, secret, "zh").unwrap();
        config::local_key(&c).unwrap()
    };
    assert!(b.check().await.unwrap());
    assert_eq!(
        b.view().unwrap(),
        json!({ "version": "0.2.0", "notes": "甲\n乙", "size": 12_345_678, "got": 0, "phase": "found", "reason": "" })
    );
    // 只请求了版本文件，里面没有 Key、平台和使用数据
    let seen = b.site.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "/latest.json");
    let mut names: Vec<&str> = seen[0].1.keys().map(|k| k.as_str()).collect();
    names.sort();
    assert!(names.iter().all(|n| ["accept", "accept-encoding", "host", "user-agent"].contains(n)), "{names:?}");
    let all = format!("{seen:?}");
    assert!(!all.contains(secret) && !all.contains(&local) && !all.contains("a.example.com"));
}

#[tokio::test]
async fn nothing_shows_when_up_to_date_or_the_site_is_unreachable() {
    let b = Bed::new().await;
    for old in ["0.1.0", "0.0.9"] {
        b.publish(old);
        assert!(!b.check().await.unwrap());
        assert!(b.view().is_none());
    }
    // 这次没有给这个系统打包
    b.manifest(json!({ "version": "0.2.0", "platforms": { "other-os": { "url": "http://a/", "signature": "x" } } }).to_string());
    assert!(!b.check().await.unwrap());
    // 文件不存在、内容不对、连不上：都只是报错，界面上什么都没有
    *b.site.manifest.lock().unwrap() = None;
    assert!(b.check().await.is_err());
    b.manifest("<html>404</html>");
    assert!(b.check().await.is_err());
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let up = builder(b.app.handle()).unwrap().executable_path(b.bin()).endpoints(vec![format!("http://{dead}/latest.json").parse().unwrap()]).unwrap();
    assert!(b.bb().check_update(up).await.is_err());
    assert!(b.view().is_none());
    // 已经显示的新版本，不会因为后来没网而消失
    b.publish("0.2.0");
    assert!(b.check().await.unwrap());
    *b.site.manifest.lock().unwrap() = None;
    assert!(b.check().await.is_err());
    assert_eq!(b.phase(), is("found", ""));
}

#[tokio::test]
async fn bad_signature_is_never_installed() {
    let b = Bed::new().await;
    b.check().await.unwrap();
    b.send(Send::Tampered);
    b.bb().download_update().await;
    assert_eq!(b.phase(), is("failed", "signature"));
    assert!(!b.bb().install_update(WAIT).await);
    // 签名是真的，但其实是 0.2.0 的包，冒充 0.9.0
    b.send(Send::Good);
    b.publish("0.9.0");
    b.check().await.unwrap();
    b.bb().download_update().await;
    assert_eq!(b.phase(), is("failed", "signature"));
    assert!(!b.bb().install_update(WAIT).await);
    // 没填公钥时也装不了
    b.publish("0.2.0");
    b.bb().check_update(builder(b.app.handle()).unwrap().executable_path(b.bin()).pubkey("")).await.unwrap();
    b.bb().download_update().await;
    assert_eq!(b.phase(), is("failed", "signature"));
    assert_eq!(b.installed(), "旧版");
}

#[tokio::test]
async fn broken_or_cancelled_download_leaves_the_old_version_working() {
    let b = Bed::new().await;
    b.bb().start().await.unwrap();
    b.check().await.unwrap();
    for how in [Send::Cut, Send::Missing] {
        b.send(how);
        b.bb().download_update().await;
        assert_eq!(b.phase(), is("failed", "network"));
    }
    // 下到一半点取消
    b.send(Send::Stuck);
    let cancel = async {
        while b.view().unwrap()["got"] == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(b.phase(), is("downloading", ""));
        assert_eq!(b.view().unwrap()["size"], PACKAGE.len(), "真正下载时用实际大小");
        // 正在下载时大桥照常能用，再点一次下载、再查一次都不会重来
        assert!(b.healthy().await);
        b.bb().download_update().await;
        assert!(b.check().await.unwrap());
        assert_eq!(b.phase(), is("downloading", ""));
        b.bb().cancel_update();
    };
    let bb = b.bb();
    tokio::join!(bb.download_update(), cancel);
    assert_eq!((b.phase(), b.view().unwrap()["got"].as_u64()), (is("found", ""), Some(0)));
    assert!(!b.bb().install_update(WAIT).await, "没下完不能装");
    assert_eq!(b.installed(), "旧版");
    assert!(b.healthy().await);
    // 再试一次就好了
    b.send(Send::Good);
    b.bb().download_update().await;
    assert_eq!(b.phase(), is("ready", ""));
    assert_eq!(b.installed(), "旧版", "没点重新打开之前不会安装");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn waits_for_running_requests_then_installs_and_keeps_data() {
    // 一个回答要 0.5 秒的假平台
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow = format!("http://{}/v1", l.local_addr().unwrap());
    let answer = || async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        axum::Json(json!({"id":"x","object":"chat.completion","model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"说完了"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":5,"total_tokens":8}}))
    };
    tokio::spawn(async move { axum::serve(l, Router::new().fallback(answer)).await.unwrap() });

    let b = Bed::new().await;
    let local = {
        let mut c = b.bb().st.pool.get().unwrap();
        let id = platforms::create(&c, &NewPlatform { name: "慢".into(), api_url: slow, model: "m".into(), ..Default::default() }).unwrap();
        keys::add_many(&mut c, id, "sk-abcdefghijklmnop9f2c", "zh").unwrap();
        config::local_key(&c).unwrap()
    };
    b.bb().start().await.unwrap();
    b.check().await.unwrap();
    b.bb().download_update().await;
    assert_eq!(b.phase(), is("ready", ""));

    let url = format!("http://127.0.0.1:{}/v1/chat/completions", b.bb().settings().unwrap().port);
    let client = reqwest::Client::builder().no_proxy().pool_max_idle_per_host(0).build().unwrap();
    let ask = || client.post(&url).bearer_auth(&local).json(&json!({"model":"auto","messages":[{"role":"user","content":"hi"}]})).send();
    let ended = Mutex::new(None);
    let before = AtomicUsize::new(0);
    let running = async {
        let r = ask().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(r.text().await.unwrap().contains("说完了"));
        *ended.lock().unwrap() = Some(Instant::now());
    };
    let install = async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        before.store(b.told.load(Ordering::SeqCst), Ordering::SeqCst);
        assert!(b.bb().install_update(WAIT).await);
        assert!(ended.lock().unwrap().is_some(), "先等它说完才装");
        assert_eq!(b.installed(), NEW_APP);
    };
    let refused = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(b.phase(), is("installing", ""));
        assert!(b.told.load(Ordering::SeqCst) > before.load(Ordering::SeqCst), "一点就要告诉界面，不能等请求结束才变");
        assert_eq!(b.installed(), "旧版");
        assert!(ask().await.is_err(), "不再接新请求");
    };
    tokio::join!(running, install, refused);
    assert!(just_updated(&b.bb()) && !just_updated(&b.bb()), "只在更新后第一次打开时显示窗口");
    // 等于重新打开：数据都在
    let c = store::open(&b.dir.path().join("bigbridge.db")).unwrap();
    let c = c.get().unwrap();
    assert_eq!(keys::list_all(&c).unwrap()[0].api_key, "sk-abcdefghijklmnop9f2c");
    assert_eq!(config::local_key(&c).unwrap(), local);
    assert_eq!(serde_json::to_value(tokens::totals(&c).unwrap()).unwrap()["all"], 8);
}

#[tokio::test]
async fn waits_no_longer_than_the_limit_and_recovers_when_install_fails() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let never = format!("http://{}/v1", l.local_addr().unwrap());
    let b = Bed::new().await;
    let local = {
        let mut c = b.bb().st.pool.get().unwrap();
        let id = platforms::create(&c, &NewPlatform { name: "不回".into(), api_url: never, model: "m".into(), ..Default::default() }).unwrap();
        keys::add_many(&mut c, id, "sk-abcdefghijklmnop9f2c", "zh").unwrap();
        config::local_key(&c).unwrap()
    };
    b.bb().start().await.unwrap();
    b.check().await.unwrap();
    b.bb().download_update().await;
    // 旧软件不见了（比如被挪走），这次装不上
    std::fs::remove_dir_all(b.dir.path().join("BigBridge.app")).unwrap();
    let url = format!("http://127.0.0.1:{}/v1/chat/completions", b.bb().settings().unwrap().port);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let stuck = client.post(&url).bearer_auth(&local).json(&json!({"model":"auto","messages":[]})).send();
    let install = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let t = Instant::now();
        assert!(!b.bb().install_update(Duration::from_millis(400)).await);
        assert!((400..3000).contains(&t.elapsed().as_millis()), "{:?}", t.elapsed());
    };
    let _ = tokio::join!(tokio::time::timeout(Duration::from_secs(5), stuck), install);
    assert_eq!(b.phase(), is("failed", "disk"));
    // 没装上：大桥接着能用，也不会当成刚更新过
    assert!(b.bb().status().running && b.healthy().await);
    assert!(!just_updated(&b.bb()));
}

#[test]
fn checks_at_start_and_then_once_a_day() {
    assert!(due(None, 0));
    assert!(!due(Some(1000), 1000 + EVERY_MS - 1));
    assert!(due(Some(1000), 1000 + EVERY_MS));
    // 用户把电脑时间往回调了很多，也不会一直不查
    assert!(due(Some(10 * EVERY_MS), 0));
}
