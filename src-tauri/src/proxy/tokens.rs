// 本文件的估算部分来自 ccMesh（Copyright 2026 VkRainB，Apache-2.0），已由大桥 BigBridge 修改。
//! 一次请求用了多少 Token：优先用平台返回的数字，没有才按内容估算。

use serde_json::Value;

use crate::transform::usage::output_with_reasoning;

/// 文本估算：按前 500 字的中文占比调整（英文约 4 个字母一个，中文约 1.5 个字一个）。
fn estimate_text(text: &str) -> i64 {
    if text.is_empty() {
        return 0;
    }
    let (mut n, mut cjk) = (0f64, 0f64);
    for c in text.chars().take(500) {
        n += 1.0;
        cjk += ('\u{4E00}'..='\u{9FFF}').contains(&c) as u8 as f64;
    }
    ((text.chars().count() as f64 / (4.0 - 2.5 * cjk / n)) as i64).max(1)
}

fn estimate_any(v: &Value) -> i64 {
    match v {
        Value::Null => 0,
        Value::String(s) => estimate_text(s),
        Value::Array(a) => a.iter().map(estimate_block).sum(),
        other => (other.to_string().len() as i64 / 4).max(1),
    }
}

fn estimate_block(b: &Value) -> i64 {
    match b.get("type").and_then(Value::as_str) {
        Some("text") => b.get("text").and_then(Value::as_str).map_or(0, estimate_text),
        // 图片是一大串编码，不能按长度算
        Some("image" | "image_url") => 85,
        Some("tool_result") => b.get("content").map_or(10, estimate_any),
        _ => (b.to_string().len() as i64 / 4).max(1),
    }
}

/// 发给平台的内容大约多少 Token。
fn estimate_input(body: &Value) -> i64 {
    let system = body.get("system").map_or(0, |s| estimate_any(s) + 5);
    let messages = body.get("messages").and_then(Value::as_array).map_or(0, |a| {
        a.iter()
            .map(|m| {
                let calls = m.get("tool_calls").map_or(0, estimate_any);
                10 + m.get("content").map_or(0, estimate_any) + calls
            })
            .sum()
    });
    10 + system + messages + body.get("tools").map_or(0, estimate_any)
}

/// 平台返回的（输入，输出）。没给或全是 0 就是 None。
fn usage_of(v: &Value) -> (Option<i64>, Option<i64>) {
    let Some(u) = v.get("usage").or_else(|| v.pointer("/message/usage")).filter(|u| u.is_object()) else {
        return (None, None);
    };
    let n = |k: &str| u.get(k).and_then(Value::as_i64).filter(|n| *n >= 0);
    // Claude 把读写缓存的部分单独列，也是输入
    let input = n("prompt_tokens").or_else(|| {
        n("input_tokens").map(|i| i + n("cache_creation_input_tokens").unwrap_or(0) + n("cache_read_input_tokens").unwrap_or(0))
    });
    let output = n("completion_tokens").or_else(|| n("output_tokens")).map(|o| output_with_reasoning(u, o));
    if input.unwrap_or(0) + output.unwrap_or(0) == 0 {
        // 有的平台只给一个总数
        return match n("total_tokens").filter(|t| *t > 0) {
            Some(t) => (Some(t), Some(0)),
            None => (None, None),
        };
    }
    (input, output)
}

/// 失败的回答里平台也报了用量时才算。
pub fn reported(v: &Value) -> i64 {
    let (i, o) = usage_of(v);
    i.unwrap_or(0) + o.unwrap_or(0)
}

/// 边收边数。文字只在内存里用来估算，不保存、不写日志。
pub struct Meter {
    guess_input: i64,
    input: Option<i64>,
    output: Option<i64>,
    text: String,
}

impl Meter {
    pub fn new(request: &Value) -> Self {
        Self { guess_input: estimate_input(request), input: None, output: None, text: String::new() }
    }

    /// 看一眼平台发来的一段（流式）或整个回答。
    pub fn see(&mut self, v: &Value) {
        let (i, o) = usage_of(v);
        // 有的平台每段都报一次累计数，取最大的，不能相加
        self.input = self.input.max(i);
        // Claude 开头那段的输出数只是占位，最后一段才是真的
        if v.get("type").and_then(Value::as_str) != Some("message_start") {
            self.output = self.output.max(o);
        }
        let mut take = |v: Option<&Value>| match v {
            Some(Value::String(s)) => self.text.push_str(s),
            Some(Value::Array(a)) => a.iter().filter_map(|b| b.get("text")?.as_str()).for_each(|s| self.text.push_str(s)),
            _ => {}
        };
        for part in ["/choices/0/delta", "/choices/0/message"] {
            let Some(d) = v.pointer(part) else { continue };
            for k in ["content", "reasoning_content", "reasoning"] {
                take(d.get(k));
            }
            for call in d.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
                take(call.pointer("/function/arguments"));
            }
        }
        for k in ["text", "thinking", "partial_json"] {
            take(v.pointer("/delta").and_then(|d| d.get(k)));
        }
        if v.get("choices").is_none() {
            take(v.get("content"));
        }
    }

    /// （Token 数，是不是估算的）
    pub fn total(&self) -> (i64, bool) {
        let guessed = self.input.is_none() || self.output.is_none();
        (self.input.unwrap_or(self.guess_input) + self.output.unwrap_or_else(|| estimate_text(&self.text)), guessed)
    }
}

/// 只带用量、没有内容的那一段。软件没要过，就不转给它，免得有的软件看不懂。
pub fn only_usage(v: &Value) -> bool {
    v.get("usage").is_some_and(Value::is_object) && v.get("choices").and_then(Value::as_array).is_some_and(Vec::is_empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn estimates_by_language() {
        assert_eq!(estimate_text("aaaaaaaa"), 2);
        assert_eq!(estimate_text("你好世界"), 2);
        assert_eq!(estimate_text(""), 0);
        let img = json!({"messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":"x".repeat(100_000)}}]}]});
        assert!(estimate_input(&img) < 200, "图片不能按编码长度算");
    }

    #[test]
    fn whole_answers() {
        let m = |v: Value| {
            let mut m = Meter::new(&json!({"messages":[{"role":"user","content":"hi"}]}));
            m.see(&v);
            m.total()
        };
        assert_eq!(m(json!({"choices":[{"message":{"content":"a"}}],"usage":{"prompt_tokens":3,"completion_tokens":5,"total_tokens":8}})), (8, false));
        assert_eq!(m(json!({"content":[{"type":"text","text":"a"}],"usage":{"input_tokens":3,"output_tokens":5,"cache_read_input_tokens":100}})), (108, false));
        assert_eq!(m(json!({"choices":[{"message":{"content":"a"}}],"usage":{"total_tokens":9}})), (9, false));
        // 没返回，或返回全 0：估算
        for v in [json!({"choices":[{"message":{"content":"aaaaaaaa"}}]}), json!({"choices":[{"message":{"content":"aaaaaaaa"}}],"usage":{"prompt_tokens":0,"completion_tokens":0}})] {
            assert_eq!(m(v), (10 + 10 + 1 + 2, true));
        }
    }

    #[test]
    fn stream_takes_last_total_and_ignores_placeholder() {
        let mut m = Meter::new(&json!({}));
        // 每段都报累计数
        for n in 1..=3 {
            m.see(&json!({"choices":[{"delta":{"content":"a"}}],"usage":{"prompt_tokens":10,"completion_tokens":n}}));
        }
        assert_eq!(m.total(), (13, false));

        let mut m = Meter::new(&json!({}));
        m.see(&json!({"type":"message_start","message":{"usage":{"input_tokens":20,"output_tokens":1}}}));
        m.see(&json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"aaaaaaaa"}}));
        assert_eq!(m.total(), (22, true), "中途断开：输入是真的，输出靠估算");
        m.see(&json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}));
        assert_eq!(m.total(), (27, false));
    }
}
