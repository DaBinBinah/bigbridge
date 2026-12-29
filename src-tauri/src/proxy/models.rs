//! 平台的模型列表：向平台要、测试一个模型、检查默认模型。

use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use serde::Serialize;
use serde_json::Value;

use super::failure::{self, Kind};
use super::forward::{auth_headers, ProxyState};
use super::probe::{pick, say_hi};
use super::upstream_url::join_upstream_url;
use crate::error::{msg, AppResult};
use crate::store::keys::{self, PlatformKey};
use crate::store::platforms::{self, Platform};
use crate::store::{model_list, now_ms, records};

const DAY: i64 = 24 * 3600 * 1000;
/// 连着测好几个模型时，总共最多等这么久
const TOTAL_TIME: Duration = Duration::from_secs(90);
/// 默认模型不能用时，最多挑几个来试
const MAX_TRIES: usize = 8;

/// 用平台的哪把 Key 去问：能用的优先，正在休息的也行；过期、失效和关掉的不用。
fn key_for(st: &ProxyState, id: i64) -> AppResult<Option<PlatformKey>> {
    let now = now_ms();
    let mut mine: Vec<_> = keys::list_all(&*st.pool.get()?)?
        .into_iter()
        .filter(|k| k.platform_id == id && k.enabled && k.status != "invalid" && !k.expired(now))
        .collect();
    mine.sort_by_key(|k| k.rest_ms(now));
    Ok(mine.into_iter().next())
}

fn load(st: &ProxyState, id: i64) -> AppResult<Platform> {
    platforms::get(&*st.pool.get()?, id)
}

/// 拉一次模型列表。不是用户点的（force=false），离上次不到 24 小时就不拉。
/// 返回没拿到的原因代号；拿到了或不用拉是 None。没拿到时原来的列表和默认模型都不动。
pub async fn refresh(st: &ProxyState, id: i64, force: bool) -> AppResult<Option<&'static str>> {
    let _one = st.model_job.lock().await;
    let p = load(st, id)?;
    if !force && (0..DAY).contains(&(now_ms() - p.models_at)) {
        return Ok(None);
    }
    let Some(key) = key_for(st, id)? else {
        return if force { msg("没有能用的 Key，先加一把或打开一把") } else { Ok(None) };
    };
    let got = list(st, &p.api_url, p.is_claude(), &key.api_key).await;
    let c = st.pool.get()?;
    let why = match got {
        Ok(l) if !l.is_empty() => {
            model_list::set_listed(&c, id, l)?;
            None
        }
        Ok(_) => Some("empty"),
        Err((k, status, _)) => {
            tracing::info!(平台 = %p.name, 状态码 = status, 原因 = k.code(), "没拿到模型列表");
            Some(k.code())
        }
    };
    // 平台明确给不出来，24 小时内不再自动问；断网、限流这类下次打开再试
    if matches!(why, Some("empty" | "model_missing" | "bad_request" | "forbidden")) {
        model_list::nothing_listed(&c, id)?;
    }
    st.changed();
    Ok(why)
}

/// 测一个模型的结果。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    Works,
    /// 平台明确说没有
    Missing,
    /// 限流、超时等，测不准。true：这把 Key 或网络现在不行，换个模型也一样
    Unsure(bool),
}

async fn try_model(st: &ProxyState, p: &Platform, key: &PlatformKey, model: &str) -> Verdict {
    match say_hi(st, &p.api_url, p.is_claude(), &key.api_key, model).await {
        Ok(()) => Verdict::Works,
        Err(f) if f.no_such_model() => Verdict::Missing,
        Err(f) => Verdict::Unsure(!matches!(f.kind, Kind::ModelMissing | Kind::BadRequest | Kind::Forbidden | Kind::Server)),
    }
}

/// 检查默认模型。已经确认能用过的不再测；平台明确说没有它，就换成一个测试通过的。
pub async fn check_default(st: &ProxyState, id: i64) -> AppResult<()> {
    let _one = st.model_job.lock().await;
    let p = load(st, id)?;
    let bad = p.model.clone();
    if !bad.is_empty() && p.model_ok == bad && p.last_error != "model_missing" {
        return Ok(());
    }
    let Some(key) = key_for(st, id)? else { return Ok(()) };
    if !bad.is_empty() {
        match try_model(st, &p, &key, &bad).await {
            Verdict::Works => {
                model_list::default_works(&*st.pool.get()?, id, &bad)?;
                st.changed();
                return Ok(());
            }
            Verdict::Unsure(_) => return Ok(()),
            Verdict::Missing => {}
        }
    }
    // 先试这个平台以前真的用成功过的，再从列表里挑能聊天的
    let mut others = records::worked(&*st.pool.get()?, &p.name)?;
    let all: Vec<String> = p.all_models().into_iter().map(str::to_string).collect();
    others.extend(pick(&all));
    let (started, mut tried, mut unsure) = (Instant::now(), vec![bad.to_lowercase()], false);
    let mut good = String::new();
    for m in others {
        if tried.contains(&m.to_lowercase()) {
            continue;
        }
        if tried.len() > MAX_TRIES || started.elapsed() > TOTAL_TIME {
            break;
        }
        tried.push(m.to_lowercase());
        match try_model(st, &p, &key, &m).await {
            Verdict::Works => {
                good = m;
                break;
            }
            Verdict::Missing => {}
            Verdict::Unsure(stop) => {
                unsure = true;
                if stop {
                    break;
                }
            }
        }
    }
    let c = st.pool.get()?;
    if good.is_empty() && (unsure || bad.is_empty()) {
        // 现在测不准，先不动，下次再看
        if !bad.is_empty() {
            platforms::set_last_error(&c, id, "model_missing")?;
        }
    } else {
        model_list::replace_bad(&c, id, &bad, &good)?;
    }
    st.changed();
    Ok(())
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Added {
    pub name: String,
    /// ok | missing（平台没有，没加） | unsure（测不准，加了并标“未测试”） | known（已经有了）
    pub result: &'static str,
}

/// 手动加模型：一个一个测，通过才算数。
pub async fn add(st: &ProxyState, id: i64, names: Vec<String>) -> AppResult<Vec<Added>> {
    // 粘错了东西时，不能把 Key 当成模型名发出去
    let known: Vec<String> = keys::list_all(&*st.pool.get()?)?.into_iter().map(|k| k.api_key).collect();
    if names.iter().any(|n| crate::secret::redact(n, &known) != *n) {
        return msg("这里面像是有 Key，没有发出去。这里只填模型名。");
    }
    let Some(key) = key_for(st, id)? else { return msg("没有能用的 Key，先加一把或打开一把") };
    let (started, mut down) = (Instant::now(), false);
    let mut out = vec![];
    for name in names {
        let p = load(st, id)?;
        let result = if p.find_model(&name).is_some() && !p.untested(&name) {
            "known"
        } else {
            let v = if down || started.elapsed() > TOTAL_TIME { Verdict::Unsure(true) } else { try_model(st, &p, &key, &name).await };
            // 断网、超时时不用让用户一个个等
            down |= v == Verdict::Unsure(true);
            let c = st.pool.get()?;
            match v {
                Verdict::Works => model_list::add(&c, id, &name, false)?,
                Verdict::Missing => model_list::drop_missing(&c, id, &name)?,
                Verdict::Unsure(_) => model_list::add(&c, id, &name, true)?,
            }
            st.changed();
            match v {
                Verdict::Works => "ok",
                Verdict::Missing => "missing",
                Verdict::Unsure(_) => "unsure",
            }
        };
        out.push(Added { name, result });
    }
    Ok(out)
}

/// 换默认模型，只能换成列表里有的。标着“未测试”的先测，通过才换。返回 ok | missing | unsure。
pub async fn set_default(st: &ProxyState, id: i64, name: &str) -> AppResult<&'static str> {
    let p = load(st, id)?;
    let Some(name) = p.find_model(name) else { return msg("列表里没有这个模型") };
    let untested = p.untested(&name);
    if untested {
        let Some(key) = key_for(st, id)? else { return msg("没有能用的 Key，先加一把或打开一把") };
        match try_model(st, &p, &key, &name).await {
            Verdict::Works => {}
            Verdict::Missing => {
                model_list::drop_missing(&*st.pool.get()?, id, &name)?;
                st.changed();
                return Ok("missing");
            }
            Verdict::Unsure(_) => return Ok("unsure"),
        }
    }
    model_list::set_default(&*st.pool.get()?, id, &name, untested)?;
    st.changed();
    Ok("ok")
}

/// 出错时返回（哪种问题，状态码，平台的说明）。
pub async fn list(st: &ProxyState, api_url: &str, claude: bool, key: &str) -> Result<Vec<String>, (Kind, u16, String)> {
    let mut h = HeaderMap::new();
    auth_headers(&mut h, claude, key);
    if claude {
        h.insert("anthropic-version", "2023-06-01".parse().unwrap());
    }
    let req = st
        .client()
        .get(join_upstream_url(api_url, "/v1/models"))
        .headers(h)
        .header("user-agent", concat!("BigBridge/", env!("CARGO_PKG_VERSION")))
        .timeout(st.header_timeout(false).min(Duration::from_secs(20)));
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
