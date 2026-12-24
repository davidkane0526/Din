//! 按协议拼接请求地址与请求体。

use super::json::escape_json;
use super::AiApiProtocol;

/// 按所选协议自动补全基础 URL 的默认路径（若用户已填写完整端点路径则原样保留）。
pub fn normalize_endpoint(protocol: AiApiProtocol, raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    match protocol {
        AiApiProtocol::OpenAi => {
            if lower.ends_with("/chat/completions")
                || lower.ends_with("/completions")
                || lower.ends_with("/responses")
            {
                trimmed.to_string()
            } else {
                format!("{trimmed}/chat/completions")
            }
        }
        AiApiProtocol::Ollama => {
            if lower.ends_with("/api/chat") || lower.ends_with("/api/generate") {
                trimmed.to_string()
            } else {
                format!("{trimmed}/api/chat")
            }
        }
        AiApiProtocol::Anthropic => {
            if lower.ends_with("/messages") {
                trimmed.to_string()
            } else if lower.ends_with("/v1") {
                format!("{trimmed}/messages")
            } else {
                format!("{trimmed}/v1/messages")
            }
        }
    }
}

pub fn build_vision_request_body(
    protocol: AiApiProtocol,
    model: &str,
    prompt: &str,
    png_b64: &str,
) -> String {
    match protocol {
        AiApiProtocol::OpenAi => format!(
            r#"{{"model":"{}","temperature":0,"messages":[{{"role":"user","content":[{{"type":"text","text":"{}"}},{{"type":"image_url","image_url":{{"url":"data:image/png;base64,{}"}}}}]}}]}}"#,
            escape_json(model),
            escape_json(prompt),
            png_b64
        ),
        AiApiProtocol::Ollama => format!(
            r#"{{"model":"{}","stream":false,"messages":[{{"role":"user","content":"{}","images":["{}"]}}]}}"#,
            escape_json(model),
            escape_json(prompt),
            png_b64
        ),
        AiApiProtocol::Anthropic => format!(
            r#"{{"model":"{}","max_tokens":4096,"messages":[{{"role":"user","content":[{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{}"}}}},{{"type":"text","text":"{}"}}]}}]}}"#,
            escape_json(model),
            png_b64,
            escape_json(prompt)
        ),
    }
}

pub fn build_text_request_body(
    protocol: AiApiProtocol,
    model: &str,
    prompt: &str,
    max_tokens: Option<u32>,
) -> String {
    match protocol {
        AiApiProtocol::OpenAi => {
            if let Some(mt) = max_tokens {
                format!(
                    r#"{{"model":"{}","max_tokens":{mt},"temperature":0.1,"messages":[{{"role":"user","content":"{}"}}]}}"#,
                    escape_json(model),
                    escape_json(prompt)
                )
            } else {
                format!(
                    r#"{{"model":"{}","temperature":0.1,"messages":[{{"role":"user","content":"{}"}}]}}"#,
                    escape_json(model),
                    escape_json(prompt)
                )
            }
        }
        AiApiProtocol::Ollama => format!(
            r#"{{"model":"{}","stream":false,"messages":[{{"role":"user","content":"{}"}}]}}"#,
            escape_json(model),
            escape_json(prompt)
        ),
        AiApiProtocol::Anthropic => {
            let mt = max_tokens.unwrap_or(4096);
            format!(
                r#"{{"model":"{}","max_tokens":{mt},"messages":[{{"role":"user","content":"{}"}}]}}"#,
                escape_json(model),
                escape_json(prompt)
            )
        }
    }
}
