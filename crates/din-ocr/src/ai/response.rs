//! 从各协议的响应体中取出模型回复或错误说明。

use din_core::trf;

use super::json::{JsonVal, MiniJson};
use super::AiApiProtocol;

/// 统一解析 OpenAI / Ollama / Anthropic 三种协议的文本响应体。
pub fn parse_ai_response_content(protocol: AiApiProtocol, json: &str) -> Option<String> {
    let mut parser = MiniJson::new(json);
    let val = parser.parse_value()?;
    match protocol {
        AiApiProtocol::Anthropic => {
            if let Some(content) = val.get("content") {
                if let Some(text) = extract_content_value(content) {
                    return Some(text);
                }
            }
        }
        AiApiProtocol::Ollama => {
            if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
                if let Some(text) = extract_content_value(content) {
                    return Some(text);
                }
            }
            if let Some(text) = val.get("response").and_then(JsonVal::as_str) {
                if !text.trim().is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        AiApiProtocol::OpenAi => {}
    }

    if let Some(choices) = val.get("choices").and_then(JsonVal::as_array) {
        if let Some(first) = choices.first() {
            if let Some(content) = first.get("message").and_then(|m| m.get("content")) {
                if let Some(text) = extract_content_value(content) {
                    return Some(text);
                }
            }
            if let Some(text) = first.get("text").and_then(JsonVal::as_str) {
                if !text.trim().is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }
    if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
        if let Some(text) = extract_content_value(content) {
            return Some(text);
        }
    }
    if let Some(text) = val.get("output_text").and_then(JsonVal::as_str) {
        if !text.trim().is_empty() {
            return Some(text.to_string());
        }
    }
    None
}

pub fn extract_error_message(json: &str) -> Option<String> {
    let mut parser = MiniJson::new(json);
    let val = parser.parse_value()?;
    if let Some(err) = val.get("error") {
        if let Some(s) = err.as_str() {
            return Some(s.to_string());
        }
        if let Some(s) = err.get("message").and_then(JsonVal::as_str) {
            return Some(s.to_string());
        }
    }
    val.get("message")
        .and_then(JsonVal::as_str)
        .map(ToOwned::to_owned)
}

pub fn extract_content_value(val: &JsonVal) -> Option<String> {
    match val {
        JsonVal::Str(s) => (!s.trim().is_empty()).then(|| s.clone()),
        JsonVal::Array(items) => {
            let mut joined = String::new();
            for item in items {
                if let Some(t) = item.get("text").and_then(JsonVal::as_str) {
                    if !joined.is_empty() {
                        joined.push('\n');
                    }
                    joined.push_str(t);
                }
            }
            (!joined.trim().is_empty()).then_some(joined)
        }
        _ => None,
    }
}

pub fn strip_markdown_fence(text: &str) -> String {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        if let Some(first_nl) = rest.find('\n') {
            let body = &rest[first_nl + 1..];
            if let Some(end) = body.rfind("```") {
                return body[..end].trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

pub fn format_http_error(status: u32, resp: &str) -> String {
    if let Some(msg) = extract_error_message(resp) {
        return trf!("HTTP {status}：{msg}", "HTTP {status}: {msg}");
    }
    let snippet: String = resp.trim().chars().take(160).collect();
    if snippet.is_empty() {
        trf!(
            "AI 接口返回 HTTP {status}",
            "The AI service returned HTTP {status}"
        )
    } else {
        trf!("HTTP {status}：{snippet}", "HTTP {status}: {snippet}")
    }
}
