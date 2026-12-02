use crate::message::{Message, ToolCall};
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    NoAccess(String),
    ContextLength,
    Api { status: u16, code: String, message: String },
    Network(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Unauthorized => write!(
                f,
                "ยังไม่ได้ล็อกอินหรือ token หมดอายุ — รัน `minnix login` (not logged in or token expired)"
            ),
            ApiError::NoAccess(m) => write!(
                f,
                "บัญชีนี้ยังไม่ได้รับอนุมัติให้ใช้ MinNix (ต้องได้รับอนุมัติ trial ก่อน) / MinNix trial approval is required. {m}"
            ),
            ApiError::ContextLength => write!(f, "บริบทยาวเกินขีดจำกัดของโมเดล (context_length)"),
            ApiError::Api { status, code, message } => write!(f, "เซิร์ฟเวอร์ตอบ {status} {code}: {message}"),
            ApiError::Network(m) => write!(f, "เชื่อมต่อเซิร์ฟเวอร์ไม่ได้: {m}"),
        }
    }
}

impl std::error::Error for ApiError {}

pub fn parse_error(status: u16, body: &str) -> ApiError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let code = v["error"]["code"].as_str().unwrap_or("").to_string();
    let message = v["error"]["message"].as_str().unwrap_or("").to_string();
    match (status, code.as_str()) {
        (401, _) => ApiError::Unauthorized,
        (403, "no_access") => ApiError::NoAccess(message),
        (422, "context_length") => ApiError::ContextLength,
        _ => ApiError::Api {
            status,
            code: if code.is_empty() { "error".into() } else { code },
            message: if message.is_empty() { body.chars().take(300).collect() } else { message },
        },
    }
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub id: String,
    pub available: bool,
    pub context_limit: Option<u64>,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<&'a str>,
    messages: &'a [Message],
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<&'a [Value]>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
}

pub enum Delta {
    Text(String),
    Reasoning(String),
    ToolArgs { index: usize, name: String, progress: crate::partial::Progress },
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
pub struct StreamAccumulator {
    pub content: String,
    pub reasoning: String,
    pub usage_total: Option<u64>,
    pub finish_reason: Option<String>,
    calls: BTreeMap<usize, PartialCall>,
    last_args: Option<std::time::Instant>,
}

impl StreamAccumulator {
    pub fn feed(&mut self, chunk: &Value) -> Vec<Delta> {
        let mut out = Vec::new();
        if let Some(t) = chunk["usage"]["total_tokens"].as_u64() {
            self.usage_total = Some(t);
        }
        let choice = &chunk["choices"][0];
        if let Some(r) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(r.to_string());
        }
        let delta = &choice["delta"];
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.content.push_str(t);
            out.push(Delta::Text(t.to_string()));
        }
        let reasoning = delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str());
        if let Some(t) = reasoning.filter(|t| !t.is_empty()) {
            self.reasoning.push_str(t);
            out.push(Delta::Reasoning(t.to_string()));
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            let mut touched = Vec::new();
            for (pos, tc) in calls.iter().enumerate() {
                let index = tc["index"].as_u64().map(|i| i as usize).unwrap_or(pos);
                let entry = self.calls.entry(index).or_default();
                if let Some(id) = tc["id"].as_str().filter(|s| !s.is_empty()) {
                    entry.id = id.to_string();
                }
                if let Some(n) = tc["function"]["name"].as_str() {
                    entry.name.push_str(n);
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    entry.arguments.push_str(a);
                }
                touched.push(index);
            }
            let due = self.last_args.map(|t| t.elapsed() >= std::time::Duration::from_millis(60)).unwrap_or(true);
            if due {
                for index in touched {
                    let call = &self.calls[&index];
                    if let Some(progress) = crate::partial::progress(&call.name, &call.arguments, 8) {
                        self.last_args = Some(std::time::Instant::now());
                        out.push(Delta::ToolArgs { index, name: call.name.clone(), progress });
                    }
                }
            }
        }
        out
    }

    pub fn tool_calls(&self) -> Vec<ToolCall> {
        self.calls
            .iter()
            .filter(|(_, c)| !c.name.is_empty())
            .map(|(i, c)| {
                let id = if c.id.is_empty() { format!("call_{i}") } else { c.id.clone() };
                ToolCall::new(id, c.name.clone(), c.arguments.clone())
            })
            .collect()
    }
}

pub enum SseEvent {
    Done,
    Data(Value),
}

pub fn parse_sse_line(line: &str) -> Option<SseEvent> {
    let rest = line.trim_end().strip_prefix("data:")?.trim_start();
    if rest == "[DONE]" {
        return Some(SseEvent::Done);
    }
    serde_json::from_str(rest).ok().map(SseEvent::Data)
}

pub struct ChatResponse {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage_total: Option<u64>,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

impl Client {
    pub fn new(base: String, token: Option<String>) -> Self {
        Client { http: reqwest::Client::new(), base, token }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(t) = &self.token {
            req = req.bearer_auth(t);
        }
        req
    }

    pub async fn post_raw(&self, path: &str, body: &Value) -> Result<(StatusCode, Value), ApiError> {
        let resp = self
            .request(reqwest::Method::POST, path)
            .json(body)
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| ApiError::Network(e.to_string()))?;
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }

    async fn get_json(&self, path: &str) -> Result<Value, ApiError> {
        let resp = self
            .request(reqwest::Method::GET, path)
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        let text = resp.text().await.map_err(|e| ApiError::Network(e.to_string()))?;
        if !status.is_success() {
            return Err(parse_error(status.as_u16(), &text));
        }
        serde_json::from_str(&text).map_err(|e| ApiError::Network(e.to_string()))
    }

    pub async fn me(&self) -> Result<String, ApiError> {
        let v = self.get_json("/api/cli/v1/me").await?;
        Ok(v["email"].as_str().unwrap_or("").to_string())
    }

    pub async fn revoke_token(&self) -> Result<(), ApiError> {
        let resp = self
            .request(reqwest::Method::DELETE, "/api/cli/v1/token")
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        let text = resp.text().await.unwrap_or_default();
        Err(parse_error(status.as_u16(), &text))
    }

    pub async fn models(&self) -> Result<Vec<ModelInfo>, ApiError> {
        let v = self.get_json("/api/cli/v1/models").await?;
        Ok(v["models"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| ModelInfo {
                        id: m["id"].as_str().unwrap_or("").to_string(),
                        available: m["available"].as_bool().unwrap_or(true),
                        context_limit: m["contextLimit"].as_u64(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn chat_stream(
        &self,
        model: Option<&str>,
        messages: &[Message],
        tools: &[Value],
        effort: Option<&str>,
        on_delta: &mut dyn FnMut(&Delta),
    ) -> Result<ChatResponse, ApiError> {
        let body = ChatRequest {
            model,
            messages,
            tools: if tools.is_empty() { None } else { Some(tools) },
            stream: true,
            effort,
            max_tokens: None,
        };
        let resp = self
            .request(reqwest::Method::POST, "/api/cli/v1/chat/completions")
            .json(&body)
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(parse_error(status.as_u16(), &text));
        }
        let mut acc = StreamAccumulator::default();
        let mut stream = resp.bytes_stream();
        let mut buf: Vec<u8> = Vec::new();
        'outer: while let Some(chunk) = stream.next().await {
            buf.extend_from_slice(&chunk.map_err(|e| ApiError::Network(e.to_string()))?);
            while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let raw: Vec<u8> = buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&raw);
                match parse_sse_line(&line) {
                    Some(SseEvent::Done) => break 'outer,
                    Some(SseEvent::Data(v)) => {
                        if v.get("error").is_some() {
                            return Err(parse_error(502, &v.to_string()));
                        }
                        for d in acc.feed(&v) {
                            on_delta(&d);
                        }
                    }
                    None => {}
                }
            }
        }
        Ok(ChatResponse {
            tool_calls: acc.tool_calls(),
            content: acc.content,
            usage_total: acc.usage_total,
        })
    }

    pub async fn chat_once(
        &self,
        model: Option<&str>,
        messages: &[Message],
        max_tokens: u32,
    ) -> Result<String, ApiError> {
        let mut body = serde_json::to_value(ChatRequest {
            model,
            messages,
            tools: None,
            stream: false,
            effort: Some("low"),
            max_tokens: Some(max_tokens),
        })
        .map_err(|e| ApiError::Network(e.to_string()))?;
        body["stream"] = json!(false);
        let (status, v) = self.post_raw("/api/cli/v1/chat/completions", &body).await?;
        if !status.is_success() {
            return Err(parse_error(status.as_u16(), &v.to_string()));
        }
        Ok(v["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(v: Value) -> Value {
        v
    }

    #[test]
    fn accumulates_tool_call_deltas_across_chunks() {
        let mut acc = StreamAccumulator::default();
        acc.feed(&chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"read_file","arguments":""}}]}}]})));
        acc.feed(&chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]})));
        acc.feed(&chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"c2","function":{"name":"list_dir","arguments":"{}"}}]}}]})));
        acc.feed(&chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.rs\"}"}}]}}]})));
        acc.feed(&chunk(json!({"choices":[],"usage":{"total_tokens":1234}})));
        let calls = acc.tool_calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].id, "c1");
        assert_eq!(calls[0].function.name, "read_file");
        assert_eq!(calls[0].function.arguments, "{\"path\":\"a.rs\"}");
        assert_eq!(calls[1].function.name, "list_dir");
        assert_eq!(acc.usage_total, Some(1234));
    }

    #[test]
    fn missing_ids_are_generated_and_text_collected() {
        let mut acc = StreamAccumulator::default();
        let d = acc.feed(&chunk(json!({"choices":[{"delta":{"content":"hi","reasoning_content":"hm"}}]})));
        assert_eq!(d.len(), 2);
        acc.feed(&chunk(json!({"choices":[{"delta":{"tool_calls":[{"index":2,"function":{"name":"glob","arguments":"{}"}}]}}]})));
        assert_eq!(acc.content, "hi");
        assert_eq!(acc.tool_calls()[0].id, "call_2");
    }

    #[test]
    fn sse_lines() {
        assert!(matches!(parse_sse_line("data: [DONE]"), Some(SseEvent::Done)));
        assert!(matches!(parse_sse_line("data:{\"a\":1}\r"), Some(SseEvent::Data(_))));
        assert!(parse_sse_line(": keepalive").is_none());
        assert!(parse_sse_line("").is_none());
    }

    #[test]
    fn error_mapping() {
        assert!(matches!(parse_error(401, "{}"), ApiError::Unauthorized));
        assert!(matches!(
            parse_error(403, r#"{"error":{"code":"no_access","message":"x"}}"#),
            ApiError::NoAccess(_)
        ));
        assert!(matches!(
            parse_error(422, r#"{"error":{"code":"context_length","message":"x"}}"#),
            ApiError::ContextLength
        ));
        assert!(matches!(parse_error(502, r#"{"error":{"code":"upstream","message":"x"}}"#), ApiError::Api { .. }));
    }
}
