//! 认出“同一段对话”，让它一直用同一把 Key：平台能记住前面发过的内容（缓存），又快又省。
//!
//! 软件每次请求都会带上前面聊过的全部内容，所以看用户说的第一句话就能认出来。
//! 只在内存里记一个算出来的数字，不记内容，关掉软件就没了。

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use serde_json::Value;

/// 这么久没接着聊，平台多半也忘了，按新对话算。
const KEEP: Duration = Duration::from_secs(3600);
const MOST: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Talk {
    id: u64,
    /// AI 已经回答过，是接着聊
    going_on: bool,
}

/// 三种请求格式都认。认不出来就是 None，照常轮流。
pub fn read(body: &Value) -> Option<Talk> {
    let list = body.get("messages").or_else(|| body.get("input"))?.as_array()?;
    let role = |m: &Value| m.get("role").and_then(Value::as_str).map(str::to_string);
    let first = list.iter().position(|m| role(m).as_deref() == Some("user"))?;
    let mut h = DefaultHasher::new();
    let content = list[first].get("content")?;
    // 只看文字：同一句话有时写成一段文字，有时写成列表，还可能多带缓存标记
    let texts: Vec<&str> = match content {
        Value::String(s) => vec![s],
        Value::Array(a) => a.iter().filter_map(|b| b.get("text")?.as_str()).collect(),
        _ => vec![],
    };
    if texts.is_empty() {
        content.to_string().hash(&mut h);
    }
    texts.concat().hash(&mut h);
    let going_on = list[first + 1..].iter().any(|m| !matches!(role(m).as_deref(), Some("user" | "system" | "developer")));
    Some(Talk { id: h.finish(), going_on })
}

/// 每段对话上次用的是哪把 Key。
#[derive(Default)]
pub struct Talks(HashMap<u64, (i64, Instant)>);

impl Talks {
    /// 接着聊的才有；新对话是 None。
    pub fn key_of(&self, t: Option<Talk>, now: Instant) -> Option<i64> {
        let t = t.filter(|t| t.going_on)?;
        self.0.get(&t.id).filter(|(_, at)| now.duration_since(*at) < KEEP).map(|(k, _)| *k)
    }

    pub fn set(&mut self, t: Option<Talk>, key_id: i64, now: Instant) {
        let Some(t) = t else { return };
        if self.0.len() >= MOST {
            self.0.retain(|_, (_, at)| now.duration_since(*at) < KEEP);
        }
        if self.0.len() >= MOST {
            self.0.clear();
        }
        self.0.insert(t.id, (key_id, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn same_talk_in_all_formats() {
        let u = json!({"role":"user","content":"甲"});
        let new = read(&json!({"messages":[{"role":"system","content":"现在 9:00"}, u]})).unwrap();
        assert!(!new.going_on, "第一句是新对话");
        let marked = json!({"role":"user","content":[{"type":"text","text":"甲","cache_control":{"type":"ephemeral"}}]});
        let bot = json!({"role":"assistant","content":"好"});
        for body in [
            json!({"messages":[{"role":"system","content":"现在 9:01"}, u, bot, {"role":"user","content":"乙"}]}),
            json!({"system":"x","messages":[marked, bot]}),
            json!({"instructions":"x","input":[{"role":"developer","content":"d"}, {"role":"user","content":[{"type":"input_text","text":"甲"}]}, {"type":"function_call","name":"f"}]}),
        ] {
            assert_eq!(read(&body), Some(Talk { id: new.id, going_on: true }), "{body}");
        }
        assert_ne!(read(&json!({"messages":[{"role":"user","content":"丙"}]})).unwrap().id, new.id);
        let image = |u: &str| read(&json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":u}}]}]})).unwrap().id;
        assert_ne!(image("a"), image("b"), "没有文字时看整段内容");
        for none in [json!({}), json!({"input":"甲"}), json!({"messages":[]}), json!({"messages":[bot]}), json!({"messages":[{"role":"user"}]})] {
            assert_eq!(read(&none), None);
        }
    }

    #[test]
    fn forgets_after_an_hour_and_never_grows_too_big() {
        let (t, now) = (|id, going_on| Some(Talk { id, going_on }), Instant::now());
        let mut all = Talks::default();
        all.set(t(1, false), 7, now);
        assert_eq!(all.key_of(t(1, true), now), Some(7));
        assert_eq!(all.key_of(t(1, false), now), None, "一样的第一句再发一遍，是新对话");
        assert_eq!(all.key_of(t(1, true), now + KEEP), None);
        for i in 0..MOST as u64 * 2 + 5 {
            all.set(t(i, true), 1, now);
        }
        assert!(all.0.len() <= MOST);
        all.set(None, 1, now);
        assert_eq!(all.key_of(None, now), None);
    }
}
