//! 设置和本地访问 Key。

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};

pub const DEFAULT_PORT: u16 = 8866;
const LOCAL_KEY: &str = "localKey";
/// 有没有别的软件用大桥成功过
pub const CONNECTED: &str = "connected";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub port: u16,
    /// 关闭窗口时留在托盘
    pub close_to_tray: bool,
    /// Key 快到期时发系统通知
    pub remind_expiry: bool,
    pub proxy_enabled: bool,
    pub proxy_url: String,
    /// zh | en
    pub language: String,
    /// system | light | dark
    pub theme: String,
    /// rotate（轮着用）| drain（用完再换）
    pub strategy: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsPatch {
    pub port: Option<u16>,
    pub close_to_tray: Option<bool>,
    pub remind_expiry: Option<bool>,
    pub proxy_enabled: Option<bool>,
    pub proxy_url: Option<String>,
    pub language: Option<String>,
    pub theme: Option<String>,
    pub strategy: Option<String>,
}

pub fn get_value(c: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT value FROM app_config WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

pub fn set_value(c: &Connection, key: &str, value: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO app_config(key, value) VALUES(?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

pub fn settings(c: &Connection) -> AppResult<Settings> {
    let get = |k: &str| get_value(c, k);
    let one_of = |v: Option<String>, all: &[&str]| -> String {
        v.filter(|v| all.contains(&v.as_str())).unwrap_or_else(|| all[0].to_string())
    };
    Ok(Settings {
        port: get("port")?.and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_PORT),
        close_to_tray: get("closeToTray")?.as_deref() != Some("0"),
        remind_expiry: get("remindExpiry")?.as_deref() != Some("0"),
        proxy_enabled: get("proxyEnabled")?.as_deref() == Some("1"),
        proxy_url: get("proxyUrl")?.unwrap_or_default(),
        language: one_of(get("language")?, &["zh", "en"]),
        theme: one_of(get("theme")?, &["system", "light", "dark"]),
        strategy: one_of(get("strategy")?, &["rotate", "drain"]),
    })
}

/// 检查并保存改动，返回新设置。端口能不能用由调用方先试。
pub fn save_settings(c: &Connection, p: &SettingsPatch) -> AppResult<Settings> {
    let old = settings(c)?;
    if p.port.is_some_and(|n| n < 1024) {
        return msg("端口请填 1024 到 65535 之间的数字");
    }
    let url = p.proxy_url.as_deref().map(str::trim);
    if let Some(u) = url.filter(|u| !u.is_empty()) {
        let ok = ["http://", "https://", "socks5://", "socks5h://"].iter().any(|s| u.starts_with(s))
            && reqwest::Proxy::all(u).is_ok();
        if !ok {
            return msg("代理地址不对，例子：http://127.0.0.1:7890");
        }
    }
    if p.proxy_enabled == Some(true) && url.unwrap_or(&old.proxy_url).is_empty() {
        return msg("先填代理地址，再打开");
    }
    let bit = |b: bool| if b { "1" } else { "0" }.to_string();
    let pairs = [
        ("port", p.port.map(|v| v.to_string())),
        ("closeToTray", p.close_to_tray.map(bit)),
        ("remindExpiry", p.remind_expiry.map(bit)),
        ("proxyUrl", url.map(str::to_string)),
        // 地址清空时顺手关掉代理
        ("proxyEnabled", if url == Some("") { Some(bit(false)) } else { p.proxy_enabled.map(bit) }),
        ("language", p.language.clone()),
        ("theme", p.theme.clone()),
        ("strategy", p.strategy.clone()),
    ];
    for (k, v) in pairs {
        if let Some(v) = v {
            set_value(c, k, &v)?;
        }
    }
    settings(c)
}

/// 本地访问 Key：第一次用时生成。
pub fn local_key(c: &Connection) -> AppResult<String> {
    match get_value(c, LOCAL_KEY)? {
        Some(k) if !k.is_empty() => Ok(k),
        _ => new_local_key(c),
    }
}

pub fn new_local_key(c: &Connection) -> AppResult<String> {
    let key = format!("bb-{}{}", uuid::Uuid::new_v4().simple(), &uuid::Uuid::new_v4().simple().to_string()[..8]);
    set_value(c, LOCAL_KEY, &key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_pool;

    #[test]
    fn defaults_and_validation() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let s = settings(&c).unwrap();
        assert_eq!((s.port, s.close_to_tray, s.strategy.as_str(), s.language.as_str()), (8866, true, "rotate", "zh"));
        let save = |p: SettingsPatch| save_settings(&c, &p);
        assert!(save(SettingsPatch { port: Some(80), ..Default::default() }).is_err());
        assert!(save(SettingsPatch { proxy_enabled: Some(true), ..Default::default() }).is_err());
        assert!(save(SettingsPatch { proxy_url: Some("127.0.0.1:7890".into()), ..Default::default() }).is_err());
        let s = save(SettingsPatch {
            proxy_url: Some(" http://127.0.0.1:7890 ".into()),
            proxy_enabled: Some(true),
            port: Some(9000),
            ..Default::default()
        })
        .unwrap();
        assert_eq!((s.proxy_url.as_str(), s.proxy_enabled, s.port), ("http://127.0.0.1:7890", true, 9000));
        let s = save(SettingsPatch { proxy_url: Some("".into()), ..Default::default() }).unwrap();
        assert!(!s.proxy_enabled);
    }

    #[test]
    fn local_key_is_stable_until_regenerated() {
        let (_d, pool) = test_pool();
        let c = pool.get().unwrap();
        let k = local_key(&c).unwrap();
        assert!(k.starts_with("bb-") && k.len() == 43);
        assert_eq!(local_key(&c).unwrap(), k);
        assert_ne!(new_local_key(&c).unwrap(), k);
        assert_ne!(local_key(&c).unwrap(), k);
    }
}
