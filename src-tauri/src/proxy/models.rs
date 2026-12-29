//! 用 Key 向平台要模型列表。

use std::time::Duration;

use axum::http::HeaderMap;
use serde_json::Value;

use super::failure::{self, Kind};
use super::forward::auth_headers;
use super::upstream_url::join_upstream_url;
use crate::error::{msg, AppResult};

/// 给界面用：出错时是一句能直接看的话。
pub async fn fetch(client: &reqwest::Client, api_url: &str, claude: bool, key: &str) -> AppResult<Vec<String>> {
    match list(client, api_url, claude, key).await {
        Ok(l) if !l.is_empty() => Ok(l),
        Ok(_) => msg("平台没有给出模型列表，可以直接手填模型名"),
        Err((Kind::Timeout, ..)) => msg("平台没有回应，请检查网络，或直接手填模型名"),
        Err((Kind::Network, ..)) => msg("连不上这个平台，请检查网址和网络，或直接手填模型名"),
        Err((Kind::Invalid, ..)) => msg("平台说这把 Key 无效，请检查有没有复制完整"),
        Err(_) => msg("平台没有给出模型列表，可以直接手填模型名"),
    }
}

/// 出错时返回（哪种问题，状态码，平台的说明）。
pub async fn list(client: &reqwest::Client, api_url: &str, claude: bool, key: &str) -> Result<Vec<String>, (Kind, u16, String)> {
    let mut h = HeaderMap::new();
    auth_headers(&mut h, claude, key);
    if claude {
        h.insert("anthropic-version", "2023-06-01".parse().unwrap());
    }
    let req = client
        .get(join_upstream_url(api_url, "/v1/models"))
        .headers(h)
        .header("user-agent", concat!("BigBridge/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20));
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return Err((Kind::Timeout, 0, String::new())),
        Err(_) => return Err((Kind::Network, 0, String::new())),
    };
    let (status, head) = (resp.status().as_u16(), resp.headers().clone());
    let body = resp.bytes().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err((failure::classify(status, &head, &body), status, failure::message_of(&body)));
    }
    Ok(parse(&serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

fn parse(v: &Value) -> Vec<String> {
    let Some(a) = v.get("data").or_else(|| v.get("models")).unwrap_or(v).as_array() else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for m in a {
        let id = m.get("id").or_else(|| m.get("name")).unwrap_or(m).as_str().unwrap_or("").trim();
        let id = id.strip_prefix("models/").unwrap_or(id);
        if !id.is_empty() && !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out.sort_by_key(|s| s.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_common_shapes() {
        assert_eq!(parse(&json!({"data":[{"id":"b"},{"id":"models/A"},{"id":"b"},{"id":" "},{"id":4}]})), ["A", "b"]);
        assert_eq!(parse(&json!({"models":[{"name":"x"}]})), ["x"]);
        assert_eq!(parse(&json!(["y"])), ["y"]);
        assert!(parse(&json!({"ok":true})).is_empty());
    }
}
