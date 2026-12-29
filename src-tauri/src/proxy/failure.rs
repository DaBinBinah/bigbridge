//! 看懂平台返回的错误，决定这把 Key 怎么办、要不要换下一把。

use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::header::HeaderMap;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 限流：这把 Key 休息，换下一把
    RateLimit { retry_after_ms: Option<i64> },
    /// 额度用完：休息 1 小时
    Quota { retry_after_ms: Option<i64> },
    /// Key 失效：不再自动使用
    Invalid,
    /// 其他 403：休息 10 分钟
    Forbidden,
    /// 平台没有这个模型：换下一个平台，不怪 Key
    ModelMissing,
    /// 平台出错：换下一个平台，计入熔断
    Server,
    Timeout,
    Network,
    /// 请求本身有问题：直接返回，不换
    BadRequest,
}

impl Kind {
    /// 记在请求记录里的代号，界面负责翻译。
    pub fn code(self) -> &'static str {
        match self {
            Kind::RateLimit { .. } => "rate_limit",
            Kind::Quota { .. } => "quota",
            Kind::Invalid => "invalid",
            Kind::Forbidden => "forbidden",
            Kind::ModelMissing => "model_missing",
            Kind::Server => "server_error",
            Kind::Timeout => "timeout",
            Kind::Network => "network",
            Kind::BadRequest => "bad_request",
        }
    }
    /// 问题出在平台，不用再试它的其他 Key。
    pub fn is_platform_wide(self) -> bool {
        matches!(self, Kind::ModelMissing | Kind::Server | Kind::Timeout | Kind::Network)
    }
}

/// 这个状态要不要换下一把再试。只有请求本身有问题时才不换。
pub fn should_retry_status(status: u16) -> bool {
    !matches!(status, 200..=299 | 400 | 402..=499) || matches!(status, 402 | 403 | 404 | 408 | 409 | 410 | 425 | 429)
}

macro_rules! re {
    ($name:ident, $($p:expr),+ $(,)?) => {
        static $name: Lazy<Regex> = Lazy::new(|| Regex::new(&format!("(?i){}", [$($p),+].join("|"))).expect("regex"));
    };
}

re!(
    QUOTA,
    r"insufficient[_ ](?:user[_ ])?(?:quota|balance|credit|fund)",
    r"balance (?:is )?(?:insufficient|not enough)",
    r"exceed\w*.{0,30}\bquota",
    r"\bquota.{0,20}(?:exceed|exhaust|used up)",
    r"(?:out of|requires more|not enough|no) credits",
    r"credit balance",
    r"arrearage",
    r"余额不足|余额已|额度不足|额度已|额度用|配额不足|配额已|欠费|无可用资源包|使用上限|调用次数上限",
);
re!(
    BAD_KEY,
    r"(?:invalid|incorrect|wrong|expired|valid|revoked)[_ ]api[_ -]?key",
    r"api[_ -]?key[_ ](?:is )?(?:not valid|invalid|expired|not found|revoked|disabled)",
    r"(?:令牌|密钥|key|api ?key).{0,6}(?:过期|无效|不正确|失效|错误)",
);
// 这些说法在普通 400 里可能指别的东西，只在 401/403 时才当成 Key 无效
re!(BAD_TOKEN, r"invalid token|token is invalid|token (?:has )?expired|unauthenticated|authentication (?:fail|error)|身份验证失败|鉴权失败");
re!(
    NO_MODEL,
    r"model[_ ](?:not[_ ](?:found|exist|supported)|disabled)",
    r"model.{0,80}(?:does not exist|not found|not exist|decommissioned|end of life|no longer (?:available|supported)|is not (?:available|supported))",
    r"(?:invalid|unknown|no such|unsupported) model",
    r"not a valid model",
    r"model (?:is )?disabled",
    r"no endpoints found",
    r"模型.{0,40}(?:不存在|未找到|已下线|不可用|不支持)",
);

re!(AT_ONCE, r"concurren|simultaneous|parallel requests|in parallel|并发|同时");
re!(PER_TIME, r"per[ _-]?(?:minute|hour|day|month)", r"\b[rt]p[mhd]\b", r"每(?:分钟|小时|天|日|月)", r"分钟内|小时内");

/// 平台说“太多了”，有没有可能是同时太多。明说每分钟、每天的，或者要等很久的，不是。
pub fn maybe_at_once(kind: Kind, text: &str) -> bool {
    let Kind::RateLimit { retry_after_ms } = kind else { return false };
    AT_ONCE.is_match(text) || !PER_TIME.is_match(text) && retry_after_ms.is_none_or(|m| m <= 10_000)
}

/// 从错误内容里挑出说明文字和代号。不看其他字段，免得被回显的聊天内容误导。
fn describe(v: &Value) -> (Vec<String>, Vec<String>) {
    fn walk(v: &Value, depth: u8, text: &mut Vec<String>, codes: &mut Vec<String>) {
        match v {
            Value::Array(a) if depth < 4 => a.iter().take(1).for_each(|x| walk(x, depth + 1, text, codes)),
            Value::String(s) if depth > 0 => text.push(s.clone()),
            Value::Object(o) if depth < 4 => {
                for (k, x) in o {
                    match k.as_str() {
                        "error" | "errors" | "detail" | "metadata" | "base_resp" => walk(x, depth + 1, text, codes),
                        "message" | "msg" | "title" | "raw" | "reason" | "status_msg" => {
                            if let Some(s) = x.as_str() {
                                text.push(s.into());
                            }
                        }
                        "code" | "type" | "status" => match x {
                            Value::String(s) => codes.push(s.clone()),
                            Value::Number(n) => codes.push(n.to_string()),
                            _ => {}
                        },
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let (mut t, mut c) = (vec![], vec![]);
    walk(v, 0, &mut t, &mut c);
    (t, c)
}

/// 错误里最适合给人看的一句话。
pub fn message_of(body: &[u8]) -> String {
    let raw = String::from_utf8_lossy(body);
    let t = serde_json::from_slice::<Value>(body).ok().map(|v| describe(&v).0.join("；"));
    match t {
        Some(t) if !t.is_empty() => t,
        // 整页网页没有参考价值
        _ if raw.trim_start().starts_with('<') => String::new(),
        _ => raw.into_owned(),
    }
}

fn parse_retry_after(headers: &HeaderMap, body: &Value) -> Option<i64> {
    let head = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(str::trim);
    if let Some(ms) = head("retry-after-ms").and_then(|v| v.parse::<f64>().ok()) {
        return Some(ms as i64);
    }
    if let Some(v) = head("retry-after") {
        if let Ok(s) = v.parse::<f64>() {
            return Some((s * 1000.0) as i64);
        }
        if let Ok(t) = chrono::DateTime::parse_from_rfc2822(v) {
            return Some((t.timestamp_millis() - chrono::Utc::now().timestamp_millis()).max(0));
        }
    }
    // Gemini 把时间写在内容里："retryDelay": "35s"
    let root = if let Value::Array(a) = body { a.first()? } else { body };
    root.pointer("/error/details")?.as_array()?.iter().find_map(|d| {
        let s = d.get("retryDelay")?.as_str()?.strip_suffix('s')?.parse::<f64>().ok()?;
        Some((s * 1000.0) as i64)
    })
}

fn says_no_model(all: &str, codes: &[String]) -> bool {
    NO_MODEL.is_match(all) || codes.iter().any(|c| ["1211", "20012", "model_not_found"].contains(&c.as_str()))
}

/// 平台有没有明确说“没有这个模型”。光一个 404 不算，可能是网址的问题。
pub fn names_no_model(body: &[u8]) -> bool {
    let (text, codes) = serde_json::from_slice(body).map_or_else(|_| (vec![message_of(body)], vec![]), |v| describe(&v));
    says_no_model(&crate::secret::short(&[text, codes.clone()].concat().join(" | "), 2000), &codes)
}

/// 判断一次失败属于哪种情况。
pub fn classify(status: u16, headers: &HeaderMap, body: &[u8]) -> Kind {
    let json: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let (text, codes) = if json.is_null() { (vec![message_of(body)], vec![]) } else { describe(&json) };
    let all = crate::secret::short(&[text, codes.clone()].concat().join(" | "), 2000);
    let has_code = |list: &[&str]| codes.iter().any(|c| list.contains(&c.as_str()));

    let quota = QUOTA.is_match(&all) || has_code(&["1113", "30001"]);
    if status == 429 {
        let retry_after_ms = parse_retry_after(headers, &json);
        // 有的平台把“每分钟太快”也叫 quota：给了很短的恢复时间就当限流
        let soon = retry_after_ms.is_some_and(|m| m < 10 * 60_000);
        return if quota && !soon { Kind::Quota { retry_after_ms } } else { Kind::RateLimit { retry_after_ms } };
    }
    if status == 402 || (quota && matches!(status, 400 | 401 | 403)) {
        return Kind::Quota { retry_after_ms: None };
    }
    if status == 401 {
        return Kind::Invalid;
    }
    let no_model = says_no_model(&all, &codes);
    if matches!(status, 400 | 403 | 422) && no_model {
        return Kind::ModelMissing;
    }
    if matches!(status, 400 | 403) && BAD_KEY.is_match(&all) || status == 403 && BAD_TOKEN.is_match(&all) {
        return Kind::Invalid;
    }
    match status {
        403 => Kind::Forbidden,
        404 | 410 => Kind::ModelMissing,
        s if should_retry_status(s) => Kind::Server,
        _ => Kind::BadRequest,
    }
}

/// 拒绝的原因像是“不认识我们加的用量参数”。
pub fn dislikes_extra_field(body: &[u8]) -> bool {
    static RE: Lazy<Regex> = Lazy::new(|| {
        Regex::new(r"(?i)stream_options|include_usage|unknown|unrecognized|unexpected|\bextra\b|unsupported|not (?:supported|permitted|allowed)|invalid.{0,12}(?:param|argument|field|request)|参数|字段|不支持").expect("regex")
    });
    RE.is_match(&message_of(body))
}

/// 有的平台状态码写 200，内容却是错误。是错误就返回（应当按哪个状态处理）。
pub fn embedded_error(v: &Value) -> Option<u16> {
    let err = match v.get("error") {
        Some(e) if !e.is_null() && e != "" => Some(e),
        _ => None,
    };
    let typed = v.get("type").and_then(Value::as_str) == Some("error");
    let has_reply = v.get("choices").is_some() || v.get("content").is_some() || v.get("type").is_some();
    let bare = !has_reply && v.get("code").is_some() && (v.get("message").is_some() || v.get("msg").is_some());
    if err.is_none() && !typed && !bare {
        return None;
    }
    let code = err.and_then(|e| e.get("code").or_else(|| e.get("status"))).or_else(|| v.get("code"));
    let n = code.and_then(|c| c.as_u64().or_else(|| c.as_str()?.parse().ok()));
    if let Some(n) = n.filter(|n| (400..600).contains(n)) {
        return Some(n as u16);
    }
    let (t, c) = describe(v);
    let all = [t, c].concat().join(" ");
    let low = all.to_lowercase();
    Some(if QUOTA.is_match(&all) || low.contains("rate limit") || low.contains("rate_limit") || low.contains("overloaded") {
        429
    } else if BAD_KEY.is_match(&all) || BAD_TOKEN.is_match(&all) {
        401
    } else if NO_MODEL.is_match(&all) {
        404
    } else {
        502
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_once_or_too_often() {
        let limit = |ms| Kind::RateLimit { retry_after_ms: ms };
        for (kind, text, want) in [
            (limit(None), "您当前使用该API的并发数过高，请降低并发", true),
            (limit(Some(60_000)), "Too many concurrent requests", true),
            (limit(None), "Too Many Requests", true),
            (limit(Some(2_000)), "Too Many Requests", true),
            (limit(Some(35_000)), "Too Many Requests", false),
            (limit(None), "Rate limit reached: requests per minute", false),
            (limit(None), "TPM limit reached.", false),
            (limit(None), "每分钟请求次数超过限制", false),
            (Kind::Quota { retry_after_ms: None }, "并发", false),
        ] {
            assert_eq!(maybe_at_once(kind, text), want, "{text}");
        }
    }
    use serde_json::json;

    fn k(status: u16, body: Value) -> Kind {
        classify(status, &HeaderMap::new(), body.to_string().as_bytes())
    }
    const QUOTA: Kind = Kind::Quota { retry_after_ms: None };
    const LIMIT: Kind = Kind::RateLimit { retry_after_ms: None };

    #[test]
    fn retry_status_table() {
        for s in [301, 401, 402, 403, 404, 408, 409, 429, 500, 502, 503, 504, 529] {
            assert!(should_retry_status(s), "{s} 要换");
        }
        for s in [200, 400, 405, 413, 415, 422] {
            assert!(!should_retry_status(s), "{s} 不换");
        }
    }

    /// 各平台真实返回过的错误。
    #[test]
    fn real_platform_errors() {
        // 智谱
        assert_eq!(k(401, json!({"error":{"code":"401","message":"令牌已过期或验证不正确"}})), Kind::Invalid);
        assert_eq!(k(429, json!({"error":{"code":"1113","message":"余额不足或无可用资源包,请充值。"}})), QUOTA);
        assert_eq!(k(429, json!({"error":{"code":"1302","message":"您的账户已达到速率限制，请您控制请求频率"}})), LIMIT);
        assert_eq!(k(400, json!({"error":{"code":"1211","message":"模型不存在，请检查模型代码。"}})), Kind::ModelMissing);
        // 硅基流动
        assert_eq!(k(401, json!({"code":30014,"message":"Token is invalid."})), Kind::Invalid);
        assert_eq!(k(403, json!({"code":30001,"message":"Sorry, your account balance is insufficient","data":null})), QUOTA);
        assert_eq!(k(400, json!({"code":20012,"message":"Model does not exist. Please check it carefully.","data":null})), Kind::ModelMissing);
        assert_eq!(k(403, json!({"code":30003,"message":"Model disabled.","data":null})), Kind::ModelMissing);
        // 魔搭
        assert_eq!(k(400, json!({"error":{"message":"Invalid model id: x","request_id":"1"}})), Kind::ModelMissing);
        assert_eq!(k(429, json!({"errors":{"message":"You have exceeded today's quota for model x, please try again tomorrow"}})), QUOTA);
        // 云开发
        assert_eq!(k(403, json!({"code":"AI_MODEL_NOT_SUPPORTED","message":"x","requestId":"1"})), Kind::ModelMissing);
        assert_eq!(k(400, json!({"code":"AI_MODEL_PARAM_INVALID","message":"messages is required"})), Kind::BadRequest);
        // Groq
        assert_eq!(k(400, json!({"error":{"message":"The model `x` has been decommissioned and is no longer supported","code":"model_decommissioned"}})), Kind::ModelMissing);
        // Gemini：用 400 表示 Key 无效，外面还包一层数组
        assert_eq!(k(400, json!([{"error":{"code":400,"message":"Please pass a valid API key","status":"INVALID_ARGUMENT"}}])), Kind::Invalid);
        assert_eq!(k(400, json!({"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}})), Kind::Invalid);
        assert_eq!(k(400, json!({"error":{"code":400,"message":"API key expired. Please renew the API key."}})), Kind::Invalid);
        assert_eq!(
            k(429, json!([{"error":{"code":429,"message":"You exceeded your current quota, please check your plan","status":"RESOURCE_EXHAUSTED",
                "details":[{"@type":"x"},{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"35s"}]}}])),
            Kind::RateLimit { retry_after_ms: Some(35_000) }
        );
        // Cerebras、Mistral、NVIDIA、OpenRouter
        assert_eq!(k(401, json!({"message":"Wrong API Key","type":"invalid_request_error","param":"api_key","code":"wrong_api_key"})), Kind::Invalid);
        assert_eq!(k(401, json!({"detail":"Invalid API Key"})), Kind::Invalid);
        assert_eq!(k(410, json!({"title":"Gone","status":410,"detail":"The model 'x' has reached its end of life"})), Kind::ModelMissing);
        assert_eq!(classify(404, &HeaderMap::new(), b"404 page not found"), Kind::ModelMissing);
        assert_eq!(k(402, json!({"error":{"message":"This request requires more credits","code":402}})), QUOTA);
    }

    #[test]
    fn only_a_clear_answer_means_no_such_model() {
        for v in [json!({"error":{"message":"The model `333` does not exist"}}), json!({"code":20012,"message":"x"}), json!({"code":"AI_MODEL_NOT_SUPPORTED"})] {
            assert!(names_no_model(v.to_string().as_bytes()), "{v}");
        }
        for b in ["404 page not found", "<html>404</html>", "", r#"{"error":{"message":"Not Found"}}"#] {
            assert!(!names_no_model(b.as_bytes()), "{b}");
        }
    }

    #[test]
    fn plain_bad_requests_are_not_blamed_on_key_or_model() {
        for m in [
            "max_tokens is too large",
            "This model's maximum context length is 8192 tokens",
            "Invalid token '<' in JSON at position 3",
            "messages: at least one message is required",
        ] {
            assert_eq!(k(400, json!({"error":{"message":m,"type":"invalid_request_error"}})), Kind::BadRequest, "{m}");
        }
        // 回显的聊天内容里有这些词也不能误判
        assert_eq!(k(400, json!({"error":{"message":"bad input"},"input":"invalid api key insufficient_quota"})), Kind::BadRequest);
        assert_eq!(k(403, json!({"error":{"message":"Access denied for this region"}})), Kind::Forbidden);
        assert_eq!(k(500, json!({"error":{"message":"invalid api key cache"}})), Kind::Server);
        assert_eq!(k(422, json!({"detail":[{"msg":"extra fields not permitted"}]})), Kind::BadRequest);
    }

    #[test]
    fn retry_after_formats() {
        let with = |k: &'static str, v: String| {
            let mut h = HeaderMap::new();
            h.insert(k, v.parse().unwrap());
            parse_retry_after(&h, &Value::Null)
        };
        assert_eq!(with("retry-after", "12".into()), Some(12_000));
        assert_eq!(with("retry-after", "0.5".into()), Some(500));
        assert_eq!(with("retry-after-ms", "1500".into()), Some(1500));
        let t = chrono::Utc::now() + chrono::Duration::seconds(90);
        let ms = with("retry-after", t.format("%a, %d %b %Y %H:%M:%S GMT").to_string()).unwrap();
        assert!((88_000..=90_000).contains(&ms));
        assert_eq!(with("retry-after", "soon".into()), None);
    }

    #[test]
    fn errors_hidden_in_200() {
        assert_eq!(embedded_error(&json!({"error":{"code":429,"message":"x"},"choices":[]})), Some(429));
        assert_eq!(embedded_error(&json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}})), Some(429));
        assert_eq!(embedded_error(&json!({"code":"1113","msg":"余额不足"})), Some(429));
        assert_eq!(embedded_error(&json!({"error":"something broke"})), Some(502));
        assert_eq!(embedded_error(&json!({"error":null,"choices":[{}]})), None);
        assert_eq!(embedded_error(&json!({"type":"message","content":[]})), None);
        assert_eq!(embedded_error(&json!({"choices":[],"usage":{}})), None);
    }
}
