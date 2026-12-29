//! 平台表：名称、地址、格式和默认模型。模型列表怎么合并见 model_list.rs。

use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};

use super::model_list::{Note, Own};
use super::{choice, model_list, now_ms, together};
use crate::error::{msg, AppResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Platform {
    pub id: i64,
    /// 内置平台的代号；自定义平台为空
    pub preset: String,
    pub name: String,
    pub api_url: String,
    /// openai | claude
    pub format: String,
    pub enabled: bool,
    /// 默认模型：别的软件填 auto 时用它
    pub model: String,
    /// 平台返回的模型
    #[serde(skip)]
    pub listed: Vec<String>,
    /// 粘贴内容里写的和用户手动加的
    #[serde(skip)]
    pub own: Vec<Own>,
    /// 上次向平台要列表的时间；0 是还没要过
    #[serde(skip)]
    pub models_at: i64,
    /// 确认能用过的默认模型。和 model 不一样时，要找机会测一次
    #[serde(skip)]
    pub model_ok: String,
    /// 默认模型被自动换掉了，要提示用户一次
    pub model_note: Option<Note>,
    /// 平台级提示，目前只有 model_missing（默认模型可能不对）
    pub last_error: String,
    /// 这个平台不认“顺便告诉我用量”的参数，以后不带
    #[serde(skip)]
    pub no_usage: bool,
}

impl Platform {
    /// 还没保存、只用来测试的平台。
    pub fn draft(url: &str, claude: bool) -> Self {
        Self {
            id: 0,
            preset: String::new(),
            name: String::new(),
            api_url: url.into(),
            format: if claude { "claude" } else { "openai" }.into(),
            enabled: true,
            model: String::new(),
            listed: vec![],
            own: vec![],
            models_at: 0,
            model_ok: String::new(),
            model_note: None,
            last_error: String::new(),
            no_usage: false,
        }
    }

    pub fn is_claude(&self) -> bool {
        self.format == "claude"
    }

    /// 平台提供的全部模型，默认模型排最前，不分大小写去重。
    pub fn all_models(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for m in std::iter::once(&self.model).chain(&self.listed).chain(self.own.iter().map(|o| &o.name)) {
            let m = m.trim();
            if !m.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(m)) {
                out.push(m);
            }
        }
        out
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewPlatform {
    pub preset: String,
    pub name: String,
    pub api_url: String,
    pub format: String,
    pub model: String,
    /// 平台返回的模型
    pub models: Vec<String>,
    /// 粘贴内容里写的模型
    pub asked: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlatformPatch {
    pub name: Option<String>,
    pub api_url: Option<String>,
    pub enabled: Option<bool>,
}

fn from_row(r: &Row) -> rusqlite::Result<Platform> {
    let mut p = Platform {
        id: r.get("id")?,
        preset: r.get("preset")?,
        name: r.get("name")?,
        api_url: r.get("api_url")?,
        format: r.get("format")?,
        enabled: r.get("enabled")?,
        model: r.get("model")?,
        listed: serde_json::from_str(&r.get::<_, String>("models")?).unwrap_or_default(),
        own: serde_json::from_str(&r.get::<_, String>("own_models")?).unwrap_or_default(),
        models_at: r.get("models_at")?,
        model_ok: r.get("model_ok")?,
        model_note: serde_json::from_str(&r.get::<_, String>("model_note")?).ok(),
        last_error: r.get("last_error")?,
        no_usage: r.get("no_usage")?,
    };
    // 旧版本手填的默认模型没进列表，换成别的就找不回来了
    p.keep_default();
    Ok(p)
}

pub fn list(c: &Connection) -> AppResult<Vec<Platform>> {
    let mut st = c.prepare_cached("SELECT * FROM platforms ORDER BY sort_order, id")?;
    let rows = st.query_map([], from_row)?.collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn get(c: &Connection, id: i64) -> AppResult<Platform> {
    Ok(c.query_row("SELECT * FROM platforms WHERE id = ?1", [id], from_row)?)
}

/// 检查并整理用户填的地址。
pub fn clean_url(url: &str) -> AppResult<String> {
    let u = url.trim().trim_end_matches('/');
    // 有人会把完整的请求地址贴进来，去掉末尾的接口路径
    let u = ["/chat/completions", "/messages", "/responses", "/models"]
        .iter()
        .find_map(|s| u.strip_suffix(s))
        .unwrap_or(u);
    match reqwest::Url::parse(u) {
        Ok(p) if matches!(p.scheme(), "http" | "https") && p.host_str().is_some() => {
            if !p.username().is_empty() || p.password().is_some() || p.query().is_some() {
                return msg("地址里不要带账号、密码或 ? 后面的内容");
            }
            Ok(u.to_string())
        }
        _ => msg("地址不对，要以 http:// 或 https:// 开头"),
    }
}

fn clean_name(name: &str) -> AppResult<String> {
    let n = crate::secret::short(name, 40);
    if n.is_empty() {
        return msg("请填平台名称");
    }
    Ok(n)
}

pub fn create(c: &Connection, p: &NewPlatform) -> AppResult<i64> {
    let format = if p.format == "claude" { "claude" } else { "openai" };
    c.execute(
        "INSERT INTO platforms(preset, name, api_url, format, created_at, sort_order)
         VALUES(?1, ?2, ?3, ?4, ?5, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM platforms))",
        params![
            p.preset,
            clean_name(&p.name)?,
            clean_url(&p.api_url)?,
            format,
            now_ms()
        ],
    )?;
    let id = c.last_insert_rowid();
    model_list::take_in(c, id, p)?;
    Ok(id)
}

pub fn update(c: &Connection, id: i64, p: &PlatformPatch) -> AppResult<()> {
    let mut cur = get(c, id)?;
    if let Some(v) = &p.name {
        cur.name = clean_name(v)?;
    }
    if let Some(v) = &p.api_url {
        cur.api_url = clean_url(v)?;
    }
    if let Some(v) = p.enabled {
        cur.enabled = v;
    }
    // 改了地址，之前的“模型不存在”提示就作废
    if p.api_url.is_some() {
        cur.last_error.clear();
    }
    c.execute(
        "UPDATE platforms SET name=?2, api_url=?3, enabled=?4, last_error=?5 WHERE id=?1",
        params![id, cur.name, cur.api_url, cur.enabled, cur.last_error],
    )?;
    Ok(())
}

pub fn set_last_error(c: &Connection, id: i64, code: &str) -> AppResult<bool> {
    Ok(c.execute("UPDATE platforms SET last_error=?2 WHERE id=?1 AND last_error<>?2", params![id, code])? > 0)
}

pub fn set_no_usage(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("UPDATE platforms SET no_usage=1 WHERE id=?1", [id])?;
    Ok(())
}

/// 比较两个网址是不是同一个平台：不管大小写、末尾的斜杠和 /v1。
fn same_place(url: &str) -> String {
    let u = url.trim().to_lowercase();
    let u = u.trim_end_matches(['#', '/']);
    u.strip_suffix("/v1").unwrap_or(u).trim_end_matches('/').to_string()
}

/// 已经加过的同一个平台。
pub fn find_same(c: &Connection, url: &str, format: &str) -> AppResult<Option<Platform>> {
    let want = same_place(url);
    Ok(list(c)?.into_iter().find(|p| p.format == format && same_place(&p.api_url) == want))
}

pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    together(c, || {
        choice::deleting_platform(c, id)?;
        c.execute("DELETE FROM platforms WHERE id = ?1", [id])?;
        Ok(())
    })
}

pub fn reorder(c: &mut Connection, ids: &[i64]) -> AppResult<()> {
    let tx = c.transaction()?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute("UPDATE platforms SET sort_order=?2 WHERE id=?1", params![id, i as i64])?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{keys, test_pool};

    fn new(name: &str) -> NewPlatform {
        NewPlatform { name: name.into(), api_url: "https://a.com/v1".into(), ..Default::default() }
    }

    #[test]
    fn create_update_reorder_delete() {
        let (_d, pool) = test_pool();
        let mut c = pool.get().unwrap();
        let (a, b) = (create(&c, &new("甲")).unwrap(), create(&c, &new("乙")).unwrap());
        reorder(&mut c, &[b, a]).unwrap();
        assert_eq!(list(&c).unwrap().iter().map(|p| p.id).collect::<Vec<_>>(), [b, a]);
        set_last_error(&c, a, "model_missing").unwrap();
        update(&c, a, &PlatformPatch { enabled: Some(false), ..Default::default() }).unwrap();
        assert_eq!(get(&c, a).unwrap().last_error, "model_missing");
        model_list::set_default(&c, a, "m2", true).unwrap();
        let p = get(&c, a).unwrap();
        assert_eq!((p.last_error.as_str(), p.model.as_str(), p.enabled), ("", "m2", false));
        keys::add_many(&mut c, a, "sk-123456789", "zh").unwrap();
        delete(&c, a).unwrap();
        assert!(keys::list_all(&c).unwrap().is_empty(), "删平台连同它的 Key 一起删");
    }

    #[test]
    fn urls_are_cleaned_and_checked() {
        for (i, want) in [
            (" https://a.com/v1/ ", "https://a.com/v1"),
            ("https://a.com/api/paas/v4/chat/completions", "https://a.com/api/paas/v4"),
            ("http://127.0.0.1:11434/v1", "http://127.0.0.1:11434/v1"),
        ] {
            assert_eq!(clean_url(i).unwrap(), want);
        }
        for bad in ["", "a.com", "ftp://a.com", "https://u:p@a.com", "https://a.com/v1?key=abc"] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn all_models_puts_default_first_without_duplicates() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let id = create(&c, &NewPlatform { model: "B".into(), models: vec!["a".into(), "b".into(), " ".into()], ..new("甲") }).unwrap();
        assert_eq!(get(&c, id).unwrap().all_models(), ["B", "a"]);
    }
}
