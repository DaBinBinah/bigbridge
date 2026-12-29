// 本文件来自 ccMesh（Copyright 2026 VkRainB，Apache-2.0），已由大桥 BigBridge 修改。
//! 从平台返回的用量里取输出数量（有的平台把思考部分单独计）。

use serde_json::Value;

fn field(usage: Option<&Value>, key: &str) -> i64 {
    usage
        .and_then(|u| u.get(key))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
}

fn nested_field(usage: Option<&Value>, path: &[&str]) -> i64 {
    let mut value = usage;
    for key in path {
        value = value.and_then(|v| v.get(*key));
    }
    value.and_then(|v| v.as_i64()).unwrap_or(0)
}

fn first_field(usage: Option<&Value>, keys: &[&str]) -> i64 {
    keys.iter()
        .map(|key| field(usage, key))
        .find(|v| *v > 0)
        .unwrap_or(0)
}

/// xAI 把 reasoning 记在 output 之外，OpenAI 已经折进 completion/output。
/// 只有 `total_tokens` 对不上 `input + output` 时才把差额补进输出。
/// 口径来自 sub2api `xai.IncludeIndependentReasoningTokens`。
/// ponytail: 不把 cache 从 gap 里再扣一次。Claude 通常没有 total/reasoning，不受影响；
/// 若某家同时把 cache 和独立 reasoning 塞进 total，会多算一截，升级路径是先减 cache 再比 gap。
pub fn output_with_reasoning(usage: &Value, output: i64) -> i64 {
    let reasoning = [
        nested_field(
            Some(usage),
            &["completion_tokens_details", "reasoning_tokens"],
        ),
        nested_field(Some(usage), &["output_tokens_details", "reasoning_tokens"]),
    ]
    .into_iter()
    .find(|v| *v > 0)
    .unwrap_or(0);
    let raw_input = first_field(Some(usage), &["prompt_tokens", "input_tokens"]);
    let total = field(Some(usage), "total_tokens");
    include_independent_reasoning(raw_input, output, total, reasoning)
}

fn include_independent_reasoning(raw_input: i64, output: i64, total: i64, reasoning: i64) -> i64 {
    if raw_input < 0 || output < 0 || reasoning <= 0 || total <= 0 {
        return output;
    }
    if total == raw_input + output {
        return output;
    }
    let gap = total - raw_input - output;
    if gap <= 0 {
        return output;
    }
    output + gap.min(reasoning)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn independent_reasoning_is_added_only_when_total_excludes_it() {
        for (usage, output, want) in [
            // 思考部分单独计：total 135 = 32 + 9 + 94
            (json!({"prompt_tokens":32,"completion_tokens":9,"total_tokens":135,"completion_tokens_details":{"reasoning_tokens":94}}), 9, 103),
            // 输出里已经含思考
            (json!({"input_tokens":32,"output_tokens":103,"total_tokens":135,"output_tokens_details":{"reasoning_tokens":94}}), 103, 103),
            (json!({"input_tokens":10000,"output_tokens":500,"total_tokens":10800,"output_tokens_details":{"reasoning_tokens":300}}), 500, 800),
        ] {
            assert_eq!(output_with_reasoning(&usage, output), want);
        }
    }
}
