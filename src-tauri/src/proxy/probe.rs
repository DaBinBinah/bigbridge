//! 保存之前先自动试一试：网址要不要补 `/v1`、是哪种格式、用哪个模型。
//!
//! 一把 Key 只发给用户给的那一个网站，绝不拿去别处试。

use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::failure::Kind;
use super::forward::{self, Fail, ProxyState, Reply};
use super::models;
use super::select::Candidate;
use super::tokens::Meter;
use super::upstream_url::has_api_version;
use crate::error::AppResult;
use crate::store::{keys::PlatformKey, platforms};

const TOTAL_TIME: Duration = Duration::from_secs(60);
const ONE_TRY: Duration = Duration::from_secs(25);
/// 不知道用哪个模型时，最多挑几个试
const MAX_MODELS: usize = 4;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Input {
    pub api_url: String,
    pub key: String,
    /// openai | claude | unknown
    pub format: String,
    /// 粘贴内容里写了的模型
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub ok: bool,
    /// 试出来的完整网址
    pub api_url: String,
    pub format: &'static str,
    pub model: String,
    pub models: Vec<String>,
    /// 平台明确说没有的模型，不要存
    pub missing: Vec<String>,
    /// 多久收到回答
    pub ms: u64,
    /// 没通过的原因代号；need_model 表示要用户告诉模型名
    pub reason: String,
    /// 平台的原话，放在“查看详情”里；没有完整 Key
    pub detail: String,
}

/// 能聊天、又可能免费的排前面。
pub fn pick(list: &[String]) -> Vec<String> {
    static NOT_CHAT: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)embed|rerank|whisper|tts|speech|audio|voice|asr|transcri|realtime|image|dall-?e|flux|diffusion|kolors|cogview|cogvideo|video|sora|veo|wan-?\d|moderation|guard|ocr|bge|bce|clip|aqa|lyria|reward").expect("regex")
    });
    let score = |m: &str| {
        let m = m.to_lowercase();
        let has = |a: &[&str]| a.iter().any(|w| m.contains(w)) as i32;
        5 * has(&["free"]) + 2 * has(&["flash", "mini", "lite", "turbo", "small", "8b", "7b", "9b", "instant"]) + has(&["chat", "instruct", "-it"])
            - 2 * has(&["preview", "exp", "think", "reason", "-r1", "vision", "-vl", "vl-", "base", "coder"])
    };
    let mut out: Vec<String> = list.iter().filter(|m| !NOT_CHAT.is_match(m)).cloned().collect();
    out.sort_by_key(|m| -score(m));
    out
}

/// 网址里没写版本时，先试加上 /v1 的，再试原样的（末尾的 # 表示不要再补）。
fn addresses(url: &str) -> Vec<String> {
    if has_api_version(url) || url.ends_with('#') {
        vec![url.to_string()]
    } else {
        vec![format!("{url}/v1"), format!("{url}#")]
    }
}

/// 同时有几种失败时，告诉用户最有用的那种。
fn weight(reason: &str) -> u8 {
    match reason {
        "rate_limit" | "quota" => 6,
        "forbidden" => 5,
        "invalid" => 4,
        "need_model" => 3,
        "model_missing" | "bad_request" => 2,
        _ => 1,
    }
}

pub async fn probe(st: &ProxyState, i: Input) -> AppResult<Outcome> {
    let url = platforms::clean_url(&i.api_url)?;
    let started = Instant::now();
    let formats: &[bool] = match i.format.as_str() {
        "openai" => &[false],
        "claude" => &[true],
        _ => &[false, true],
    };
    let mut worst = Outcome::default();
    for &claude in formats {
        for base in addresses(&url) {
            let mut out = Outcome { api_url: base.clone(), format: if claude { "claude" } else { "openai" }, ..Default::default() };
            let mut note = |mut o: Outcome, reason: &str, detail: String| {
                o.reason = reason.into();
                o.detail = crate::secret::short(&crate::secret::redact(&detail, &[i.key.clone()]), 300);
                if weight(reason) > weight(&worst.reason) || worst.reason.is_empty() {
                    worst = o;
                }
            };
            let listed = models::list(st, &base, claude, &i.key).await;
            let list_error = match listed {
                Ok(l) => {
                    out.models = l;
                    None
                }
                // 整个网站都连不上，换格式也没用
                Err((k @ (Kind::Network | Kind::Timeout), ..)) => {
                    note(out, k.code(), String::new());
                    return Ok(worst);
                }
                Err(e) => Some(e),
            };
            let mut tries = i.models.clone();
            tries.extend(pick(&out.models).into_iter().take(MAX_MODELS).filter(|m| !i.models.contains(m)));
            if tries.is_empty() {
                match list_error {
                    Some((Kind::Invalid, code, text)) => note(out, "invalid", format!("{code} {text}")),
                    Some((_, code, text)) => note(out, "need_model", format!("{code} {text}")),
                    None => note(out, "need_model", String::new()),
                }
                continue;
            }
            for model in tries {
                if started.elapsed() > TOTAL_TIME {
                    note(out, "timeout", String::new());
                    return Ok(worst);
                }
                out.model = model.clone();
                let sent = Instant::now();
                match say_hi(st, &base, claude, &i.key, &model).await {
                    Ok(()) => {
                        out.ok = true;
                        out.ms = sent.elapsed().as_millis() as u64;
                        return Ok(out);
                    }
                    Err(f) => {
                        if f.no_such_model() {
                            out.missing.push(model);
                        }
                        note(out.clone(), f.kind.code(), format!("{} {}", f.status, f.text()));
                        // 这个模型不能用就换一个；别的问题换模型也没用
                        let other_model_may_work = matches!(f.kind, Kind::ModelMissing | Kind::BadRequest | Kind::Forbidden | Kind::Quota { .. });
                        if !other_model_may_work || (out.models.is_empty() && i.models.len() < 2) {
                            break;
                        }
                    }
                }
            }
        }
    }
    Ok(worst)
}

/// 发一句很短的话，能收到回答就算通。用掉的 Token 算进总数。
pub async fn say_hi(st: &ProxyState, url: &str, claude: bool, key: &str, model: &str) -> Result<(), Fail> {
    let body = json!({"model":model,"max_tokens":16,"messages":[{"role":"user","content":"hi"}]});
    let x = Candidate {
        platform: platforms::Platform::draft(url, claude),
        key: PlatformKey::draft(key),
        soon: None,
    };
    let headers = forward::outbound_headers(&HeaderMap::new(), &x, "");
    let r = tokio::time::timeout(ONE_TRY, forward::send(st, &x, headers, &body, false)).await;
    match r.unwrap_or_else(|_| Err(Fail::new(Kind::Timeout))) {
        Ok(Reply::Whole(v, _)) => {
            let mut m = Meter::new(&body);
            m.see(&v);
            st.count_tokens(m.total().0);
            Ok(())
        }
        Ok(Reply::Stream(_)) => Ok(()),
        Err(f) => {
            st.count_tokens(f.tokens());
            Err(f)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_chat_models_and_prefers_free_ones() {
        let l: Vec<String> = ["bge-large", "big-pro", "gpt-image-1", "glm-4.5-flash", "x/y:free", "text-embedding-3", "deep-r1"].map(String::from).into();
        assert_eq!(pick(&l), ["x/y:free", "glm-4.5-flash", "big-pro", "deep-r1"]);
    }

    #[test]
    fn address_candidates() {
        assert_eq!(addresses("https://a.com"), ["https://a.com/v1", "https://a.com#"]);
        for u in ["https://a.com/v1", "https://a.com/api/paas/v4", "https://a.com/v1beta/openai"] {
            assert_eq!(addresses(u), [u]);
        }
    }
}
