//! 协议互转：Claude ↔ OpenAI Chat、Responses ↔ OpenAI Chat。

pub mod claude_openai;
mod gpt_reasoning_effort;
mod json_canonical;
pub mod responses_chat;
pub mod streaming;
mod types;
pub mod usage;
