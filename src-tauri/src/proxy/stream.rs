//! 边收边发的回答。
//!
//! 先读到第一段真正的内容才开始发给用户，在那之前出错还能换下一把；
//! 发出内容之后出错只能报错，绝不换，避免内容重复。

use std::time::Duration;

use axum::body::{Body, Bytes};
use futures::stream::BoxStream;
use futures::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

use super::failure::embedded_error;
use super::tokens::{only_usage, Meter};
use crate::transform::responses_chat::ResponsesStreamConverter;
use crate::transform::streaming::StreamConverter;

/// 迟迟没有内容时最多等这么久，之后就不再考虑换了。
const PEEK_TIME: Duration = Duration::from_secs(60);
const PEEK_BYTES: usize = 256 * 1024;
/// 单个事件的上限，防止异常平台撑爆内存。
const MAX_EVENT: usize = 32 * 1024 * 1024;

#[derive(Debug)]
enum Data {
    /// 心跳或空事件
    Nothing,
    Done,
    Json(Value),
}

#[derive(Debug)]
pub struct Event {
    raw: Vec<u8>,
    data: Data,
}

impl Event {
    fn parse(raw: Vec<u8>) -> Self {
        // 到这里已经是完整的一段，不会把一个汉字从中间切开
        let text = String::from_utf8_lossy(&raw);
        let joined = text
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n");
        let data = match joined.as_str() {
            "" => Data::Nothing,
            "[DONE]" => Data::Done,
            s => serde_json::from_str(s).map(Data::Json).unwrap_or(Data::Nothing),
        };
        Self { raw, data }
    }

    /// 有没有真正的内容（文字、思考、工具调用或正常结束）。
    fn meaningful(&self) -> bool {
        let Data::Json(v) = &self.data else { return false };
        if let Some(t) = v.get("type").and_then(Value::as_str) {
            return matches!(t, "content_block_delta" | "message_delta" | "message_stop")
                || t == "content_block_start" && v.pointer("/content_block/type").and_then(Value::as_str) == Some("tool_use");
        }
        let filled = |v: Option<&Value>| match v {
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(o)) => !o.is_empty(),
            _ => false,
        };
        let d = v.pointer("/choices/0/delta");
        ["content", "reasoning_content", "reasoning", "tool_calls", "function_call", "refusal"]
            .iter()
            .any(|k| filled(d.and_then(|d| d.get(k))))
            || self.finished()
    }

    /// 平台说“我说完了”。
    fn finished(&self) -> bool {
        match &self.data {
            Data::Done => true,
            Data::Json(v) => {
                v.get("type").and_then(Value::as_str) == Some("message_stop")
                    || v.pointer("/choices/0/finish_reason").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
            }
            Data::Nothing => false,
        }
    }

    fn error(&self) -> Option<(u16, Vec<u8>)> {
        let Data::Json(v) = &self.data else { return None };
        embedded_error(v).map(|code| (code, v.to_string().into_bytes()))
    }
}

/// 把网络上零碎的数据拼成一个个完整事件。
struct Reader {
    src: BoxStream<'static, reqwest::Result<Bytes>>,
    buf: Vec<u8>,
    scanned: usize,
    ended: bool,
}

impl Reader {
    fn take_event(&mut self) -> Option<Event> {
        let from = self.scanned.saturating_sub(3);
        let hit = (from..self.buf.len()).find_map(|i| {
            let rest = &self.buf[i..];
            if rest.starts_with(b"\r\n\r\n") {
                Some((i, 4))
            } else if rest.starts_with(b"\n\n") {
                Some((i, 2))
            } else {
                None
            }
        });
        let Some((at, sep)) = hit else {
            self.scanned = self.buf.len();
            return None;
        };
        let raw = self.buf[..at].to_vec();
        self.buf.drain(..at + sep);
        self.scanned = 0;
        Some(Event::parse(raw))
    }

    /// 下一个事件；Ok(None) 表示正常读完。中途被取消也不会丢数据。
    async fn next(&mut self) -> Result<Option<Event>, Broken> {
        loop {
            if let Some(e) = self.take_event() {
                return Ok(Some(e));
            }
            if self.ended {
                let tail = std::mem::take(&mut self.buf);
                self.scanned = 0;
                return Ok((!tail.trim_ascii().is_empty()).then(|| Event::parse(tail)));
            }
            match self.src.next().await {
                Some(Ok(b)) => self.buf.extend_from_slice(&b),
                Some(Err(e)) => return Err(if e.is_timeout() { Broken::Timeout } else { Broken::Network }),
                None => self.ended = true,
            }
            if self.buf.len() > MAX_EVENT {
                return Err(Broken::Network);
            }
        }
    }
}

#[derive(Debug)]
pub enum Broken {
    Timeout,
    Network,
    /// 什么都没说就结束了
    Empty,
    /// 平台在回答里夹带了错误（应按哪个状态处理，内容）
    Said(u16, Vec<u8>),
}

/// 已经等到第一段内容、可以开始发给用户的回答。
pub struct Opened {
    reader: Reader,
    first: Vec<Event>,
}

pub async fn open(src: BoxStream<'static, reqwest::Result<Bytes>>) -> Result<Opened, Broken> {
    let mut reader = Reader { src, buf: Vec::new(), scanned: 0, ended: false };
    let (mut first, mut size) = (Vec::new(), 0);
    let deadline = Instant::now() + PEEK_TIME;
    while size < PEEK_BYTES {
        let e = match tokio::time::timeout_at(deadline, reader.next()).await {
            Err(_) => break,
            Ok(r) => r?.ok_or(Broken::Empty)?,
        };
        if let Some((code, body)) = e.error() {
            return Err(Broken::Said(code, body));
        }
        if matches!(e.data, Data::Done) {
            return Err(Broken::Empty);
        }
        let ready = e.meaningful();
        size += e.raw.len();
        first.push(e);
        if ready {
            break;
        }
    }
    Ok(Opened { reader, first })
}

/// 发给用户时要不要换格式。
pub enum Mode {
    /// 原样：OpenAI Chat
    Chat,
    /// 原样：Claude
    Claude,
    ToClaude(StreamConverter),
    ToResponses(ResponsesStreamConverter),
}

impl Mode {
    fn feed(&mut self, e: Event) -> Vec<u8> {
        let texts = match (self, &e.data) {
            (Mode::Chat | Mode::Claude, _) => {
                let mut raw = e.raw;
                raw.extend_from_slice(b"\n\n");
                return raw;
            }
            (Mode::ToClaude(c), Data::Json(v)) => c.process_chunk(v),
            (Mode::ToResponses(c), Data::Json(v)) => c.process_chunk(v),
            // 心跳照样传下去，免得软件以为断了
            (_, Data::Nothing) => return b": ping\n\n".to_vec(),
            (_, Data::Done) => return vec![],
        };
        texts.concat().into_bytes()
    }

    fn finish(&mut self, saw_done: bool) -> Vec<u8> {
        match self {
            Mode::Chat if !saw_done => b"data: [DONE]\n\n".to_vec(),
            Mode::Chat | Mode::Claude => vec![],
            Mode::ToClaude(c) => c.finish().concat().into_bytes(),
            Mode::ToResponses(c) => c.finish().concat().into_bytes(),
        }
    }

    fn error(&self, text: &str) -> Vec<u8> {
        let (event, v) = match self {
            Mode::Chat => ("", json!({"error":{"message":text,"type":"upstream_error","code":"stream_interrupted"}})),
            Mode::Claude | Mode::ToClaude(_) => {
                ("event: error\n", json!({"type":"error","error":{"type":"api_error","message":text}}))
            }
            Mode::ToResponses(_) => (
                "event: response.failed\n",
                json!({"type":"response.failed","response":{"object":"response","status":"failed",
                    "error":{"code":"server_error","message":text}}}),
            ),
        };
        format!("{event}data: {v}\n\n").into_bytes()
    }
}

/// 发完之后的结局。
pub enum Ending {
    Ok,
    /// 用户的软件自己断开了
    Cancelled,
    /// 大桥停止了服务
    Stopped,
    Broken(Broken),
}

/// 把回答发给用户。结束后调用一次 `done`。
///
/// `meter` 顺路数 Token。`hide_usage`：软件没要用量，是大桥自己要的，那一段不转给它。
pub fn relay(
    mut o: Opened,
    mut mode: Mode,
    stop: CancellationToken,
    mut meter: Meter,
    hide_usage: bool,
    done: impl FnOnce(Ending, Meter) + Send + 'static,
) -> Body {
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(32);
    tokio::spawn(async move {
        let (mut finished, mut saw_done) = (false, false);
        let mut queue = std::mem::take(&mut o.first).into_iter();
        let ending = loop {
            let e = match queue.next() {
                Some(e) => e,
                None => {
                    let next = tokio::select! {
                        n = o.reader.next() => n,
                        _ = tx.closed() => break if finished { Ending::Ok } else { Ending::Cancelled },
                        _ = stop.cancelled() => break Ending::Stopped,
                    };
                    match next {
                        Ok(Some(e)) => e,
                        // 说完了才算完；没说完就断开，不能装作正常结束
                        _ if finished => break Ending::Ok,
                        Ok(None) => break Ending::Broken(Broken::Network),
                        Err(b) => break Ending::Broken(b),
                    }
                }
            };
            if let Some((code, body)) = e.error() {
                break Ending::Broken(Broken::Said(code, body));
            }
            finished |= e.finished();
            if let Data::Json(v) = &e.data {
                meter.see(v);
                if hide_usage && matches!(mode, Mode::Chat) && only_usage(v) {
                    continue;
                }
            }
            saw_done |= matches!(e.data, Data::Done);
            let out = mode.feed(e);
            if !out.is_empty() && tx.send(Ok(out.into())).await.is_err() {
                break if finished { Ending::Ok } else { Ending::Cancelled };
            }
            if saw_done {
                break Ending::Ok;
            }
        };
        match &ending {
            Ending::Ok => {
                let tail = mode.finish(saw_done);
                if !tail.is_empty() {
                    let _ = tx.send(Ok(tail.into())).await;
                }
            }
            Ending::Cancelled => {}
            Ending::Stopped | Ending::Broken(_) => {
                let why = match &ending {
                    Ending::Stopped => "大桥已停止，回答中断了",
                    _ => "平台中途断开，回答没有说完，请重试",
                };
                let _ = tx.send(Ok(mode.error(why).into())).await;
                // 让说明先送到，再断开连接；马上断开会连说明一起丢掉
                tokio::time::sleep(Duration::from_millis(50)).await;
                let _ = tx.send(Err(std::io::Error::other("回答中断"))).await;
            }
        }
        done(ending, meter);
    });
    Body::from_stream(ReceiverStream::new(rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(parts: Vec<&'static str>) -> Reader {
        let src = futures::stream::iter(parts.into_iter().map(|p| Ok(Bytes::from(p)))).boxed();
        Reader { src, buf: vec![], scanned: 0, ended: false }
    }

    #[tokio::test]
    async fn events_split_anywhere_are_reassembled() {
        // 换行符被切开、\r\n 写法、多行 data、结尾没有空行
        let mut r = reader(vec!["data: {\"a\":1}\r", "\n\r\ndata: {\"b\":\n", "data: 2}\n", "\n: hi\n\ndata: [DONE]"]);
        let mut got = vec![];
        while let Some(e) = r.next().await.unwrap() {
            got.push(match e.data {
                Data::Json(v) => v.to_string(),
                Data::Done => "done".into(),
                Data::Nothing => "-".into(),
            });
        }
        assert_eq!(got, ["{\"a\":1}", "{\"b\":2}", "-", "done"]);
    }

    #[test]
    fn meaningful_and_finished() {
        let e = |s: &str| Event::parse(format!("data: {s}").into_bytes());
        for s in [
            r#"{"choices":[{"delta":{"content":"a"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":"a"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0}]}}]}"#,
            r#"{"type":"content_block_delta","delta":{}}"#,
        ] {
            assert!(e(s).meaningful() && !e(s).finished(), "{s}");
        }
        for s in [
            r#"{"choices":[{"delta":{"role":"assistant","content":""},"finish_reason":""}]}"#,
            r#"{"choices":[{"delta":{"content":null},"finish_reason":null}]}"#,
            r#"{"type":"message_start","message":{}}"#,
            r#"{"type":"ping"}"#,
        ] {
            assert!(!e(s).meaningful(), "{s}");
        }
        for s in [r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#, r#"{"type":"message_stop"}"#] {
            assert!(e(s).meaningful() && e(s).finished(), "{s}");
        }
    }
}
