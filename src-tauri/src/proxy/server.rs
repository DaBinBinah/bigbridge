//! 本地服务：只监听 127.0.0.1，检查本地访问 Key，再交给 forward 处理。

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, Method, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::forward::{self, error_reply, Api, ProxyState};
use crate::error::{AppError, AppResult};
use crate::store::{config, keys, platforms};

#[derive(Clone)]
struct Ctx {
    st: Arc<ProxyState>,
    stop: CancellationToken,
}

pub struct ProxyHandle {
    /// 实际监听的端口，只有测试要看
    #[cfg_attr(not(test), allow(dead_code))]
    pub port: u16,
    /// 不再接新请求
    close: CancellationToken,
    /// 连正在进行的回答也停掉
    stop: CancellationToken,
    join: JoinHandle<()>,
}

impl ProxyHandle {
    /// 停止服务并释放端口，正在进行的回答也会停下。
    pub async fn stop(self) {
        self.stop.cancel();
        self.close.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(2), self.join).await;
    }
    /// 不再接新请求，等正在进行的回答说完；等太久就停掉。返回是不是都说完了。
    pub async fn finish(mut self, wait: Duration) -> bool {
        self.close.cancel();
        let done = tokio::time::timeout(wait, &mut self.join).await.is_ok();
        if !done {
            self.stop().await;
        }
        done
    }
    /// 换端口时用：不再接新请求，正在进行的回答让它说完。
    pub fn retire(self) {
        self.close.cancel();
    }
}

pub async fn start_proxy(st: Arc<ProxyState>, port: u16) -> AppResult<ProxyHandle> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| {
        AppError::Msg(match e.kind() {
            std::io::ErrorKind::AddrInUse => format!("端口 {port} 被别的软件占用了，请在设置里换一个，比如 {}", port.wrapping_add(1).max(1024)),
            _ => format!("端口 {port} 打不开：{e}"),
        })
    })?;
    let port = listener.local_addr()?.port();
    let (close, stop) = (CancellationToken::new(), CancellationToken::new());
    let ctx = Ctx { st, stop: stop.clone() };
    let app = Router::new()
        .fallback(route)
        .layer(middleware::from_fn_with_state(ctx.clone(), check_key))
        .route("/health", get(|| async { Json(json!({"status":"ok"})) }))
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024))
        .with_state(ctx);
    let wait = close.clone();
    let join = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(async move { wait.cancelled().await }).await {
            tracing::error!("本地服务退出：{e}");
        }
    });
    tracing::info!(端口 = port, "本地服务已启动");
    Ok(ProxyHandle { port, close, stop, join })
}

/// 逐字节比完再下结论，不让人靠回应快慢猜 Key。
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// `Authorization: Bearer` 和 `x-api-key` 都认。
fn key_matches(h: &HeaderMap, key: &str) -> bool {
    let head = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("").trim();
    let auth = head("authorization");
    let bearer = match auth.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("bearer ") => auth[7..].trim(),
        _ => "",
    };
    same(bearer, key) || same(head("x-api-key"), key)
}

async fn check_key(State(ctx): State<Ctx>, req: Request, next: Next) -> Response {
    let key = match ctx.st.pool.get().map_err(AppError::from).and_then(|c| config::local_key(&c)) {
        Ok(k) => k,
        Err(e) => return error_reply(500, &e.to_string()),
    };
    if key_matches(req.headers(), &key) {
        return next.run(req).await;
    }
    error_reply(401, "大桥的 Key 不对。请打开大桥，点“连接别的软件”，把 Key 重新复制到这个软件里")
}

/// 有人会把地址多填或少填一段 /v1，都认。
fn tidy_path(path: &str) -> &str {
    let mut p = path.trim_end_matches('/');
    while let Some(rest) = p.strip_prefix("/v1").filter(|r| r.is_empty() || r.starts_with('/')) {
        p = rest;
    }
    p
}

async fn route(State(ctx): State<Ctx>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let path = tidy_path(uri.path());
    if path == "/models" && method == Method::GET {
        return models(&ctx.st, &headers).unwrap_or_else(|e| error_reply(500, &e.to_string()));
    }
    let api = match path {
        "/chat/completions" => Api::Chat,
        "/messages" => Api::Claude,
        "/responses" => Api::Responses,
        "/models" => return error_reply(405, "这个地址只支持 GET"),
        _ => return error_reply(404, "大桥没有这个地址。支持 /v1/chat/completions、/v1/responses、/v1/messages、/v1/models"),
    };
    if method != Method::POST {
        return error_reply(405, "这个地址只支持 POST");
    }
    forward::handle(ctx.st, ctx.stop, api, headers, body).await
}

/// 第一个是 auto，后面是所有启用平台（至少有一把启用的 Key）的模型。
fn models(st: &ProxyState, headers: &HeaderMap) -> AppResult<Response> {
    let c = st.pool.get()?;
    let with_key: Vec<i64> = keys::list_all(&c)?.into_iter().filter(|k| k.enabled).map(|k| k.platform_id).collect();
    let mut ids: Vec<(String, String)> = vec![("auto".into(), "BigBridge".into())];
    for p in platforms::list(&c)?.iter().filter(|p| p.enabled && with_key.contains(&p.id)) {
        for m in p.all_models() {
            if !ids.iter().any(|(i, _)| i.eq_ignore_ascii_case(m)) {
                ids.push((m.to_string(), p.name.clone()));
            }
        }
    }
    let v: Value = if headers.contains_key("anthropic-version") {
        let data: Vec<Value> = ids
            .iter()
            .map(|(i, _)| json!({"type":"model","id":i,"display_name":i,"created_at":"2026-01-01T00:00:00Z"}))
            .collect();
        json!({"data":data,"has_more":false,"first_id":ids[0].0,"last_id":ids[ids.len() - 1].0})
    } else {
        let data: Vec<Value> =
            ids.iter().map(|(i, by)| json!({"id":i,"object":"model","created":1767225600,"owned_by":by})).collect();
        json!({"object":"list","data":data})
    };
    Ok(Json(v).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_variants() {
        for p in ["/v1/messages", "/messages", "/v1/v1/messages", "/v1/messages/"] {
            assert_eq!(tidy_path(p), "/messages");
        }
        assert_eq!(tidy_path("/v10/messages"), "/v10/messages");
        assert_eq!(tidy_path("/v1"), "");
    }

    #[test]
    fn key_compare() {
        assert!(same("bb-1", "bb-1"));
        assert!(!same("bb-1", "bb-2") && !same("", "bb-1") && !same("bb-11", "bb-1"));
    }
}
