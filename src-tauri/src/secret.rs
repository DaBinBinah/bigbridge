//! 遮住 Key：界面、日志、错误信息和请求记录都只能出现遮过的样子。

use once_cell::sync::Lazy;
use regex::Regex;

/// 只留开头和结尾，如 `sk-a…9f2c`。太短的多遮一些。
pub fn mask(key: &str) -> String {
    let c: Vec<char> = key.chars().collect();
    let keep = match c.len() {
        0..=8 => return "••••".into(),
        9..=15 => 2,
        _ => 4,
    };
    let head: String = c[..keep].iter().collect();
    let tail: String = c[c.len() - keep..].iter().collect();
    format!("{head}…{tail}")
}

static LOOKS_LIKE_KEY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)\b(?:sk|gsk|pk|ak|bb|ms|csk|nvapi|tp|hf)[-_][a-z0-9_\-]{12,}|\bAIza[a-z0-9_\-]{12,}|\b[a-f0-9]{32}\.[a-z0-9]{8,}|\bbearer\s+[a-z0-9._~+/=\-]{12,}",
    )
    .expect("key regex")
});

/// 把文字里的已知 Key 和“长得像 Key”的内容遮掉。
pub fn redact(text: &str, known: &[String]) -> String {
    let mut out = text.to_string();
    for k in known.iter().filter(|k| k.len() >= 4) {
        if out.contains(k.as_str()) {
            out = out.replace(k.as_str(), &mask(k));
        }
    }
    LOOKS_LIKE_KEY
        .replace_all(&out, |c: &regex::Captures| mask(&c[0]))
        .into_owned()
}

/// 截到最多 `max` 个字，并压成一行。
pub fn short(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    one_line.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_keeps_only_both_ends() {
        assert_eq!(mask("sk-abcdefghijkl9f2c"), "sk-a…9f2c");
        assert_eq!(mask("123456789abc"), "12…bc");
        assert_eq!(mask("short"), "••••");
        assert_eq!(mask(""), "••••");
    }

    #[test]
    fn redact_hides_known_and_key_like_text() {
        let zhipu = "0123456789abcdef0123456789abcdef.AbCdEfGhIjKl";
        let t = redact(
            &format!("a plain-odd-key b sk-proj-abcdefghijklmnop c {zhipu} d Bearer abcdefghijklmnop"),
            &["plain-odd-key".into()],
        );
        for bad in ["plain-odd-key", "abcdefghijklmnop", "AbCdEfGhIjKl"] {
            assert!(!t.contains(bad), "{t}");
        }
        assert_eq!(redact("model glm-4.7-flash not found", &[]), "model glm-4.7-flash not found");
    }

    #[test]
    fn short_cuts_by_characters() {
        assert_eq!(short("大桥 \n 通了", 10), "大桥 通了");
        assert_eq!(short("一二三四", 2), "一二…");
    }
}
