//! 大模型接口：三种协议的请求、响应与视觉识别引擎，识别和翻译共用。

pub(crate) mod json;
mod request;
mod response;
#[cfg(test)]
mod tests;
mod vision;

use din_core::{trf, HttpClient, HttpError, HttpRequest, HttpResponse, HttpTimeouts};

pub(crate) use self::json::{JsonVal, MiniJson};
pub(crate) use self::request::{build_text_request_body, normalize_endpoint};
pub(crate) use self::response::{extract_error_message, parse_ai_response_content};
pub use self::vision::{AiVisionOcrConfig, AiVisionOcrEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiApiProtocol {
    /// OpenAI Chat Completions 兼容协议（`/v1/chat/completions`）
    #[default]
    OpenAi,
    /// Ollama 原生对话协议（`/api/chat`）
    Ollama,
    /// Anthropic Messages 协议（`/v1/messages`）
    Anthropic,
}

impl AiApiProtocol {
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "ollama" => Self::Ollama,
            "anthropic" | "claude" => Self::Anthropic,
            _ => Self::OpenAi,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Ollama => "ollama",
            Self::Anthropic => "anthropic",
        }
    }
}

/// 接收时限放宽到 60 秒，适配视觉模型的推理耗时。
const TIMEOUTS: HttpTimeouts = HttpTimeouts {
    resolve: 10_000,
    connect: 10_000,
    send: 20_000,
    receive: 60_000,
};

pub(crate) fn post_json(
    http: &dyn HttpClient,
    protocol: AiApiProtocol,
    url: &str,
    api_key: &str,
    body: &[u8],
) -> Result<HttpResponse, HttpError> {
    let mut headers = vec![
        ("Content-Type", "application/json".to_string()),
        ("Accept", "application/json".to_string()),
    ];
    if protocol == AiApiProtocol::Anthropic {
        headers.push(("anthropic-version", "2023-06-01".to_string()));
    }
    let key = api_key.trim();
    if !key.is_empty() {
        headers.push(match protocol {
            AiApiProtocol::Anthropic => ("x-api-key", key.to_string()),
            AiApiProtocol::OpenAi | AiApiProtocol::Ollama => {
                ("Authorization", format!("Bearer {key}"))
            }
        });
    }
    http.send(&HttpRequest {
        url,
        headers,
        body: Some(body),
        timeouts: Some(TIMEOUTS),
    })
}

pub(crate) fn request_error(err: HttpError) -> String {
    match err {
        HttpError::InvalidUrl(reason) => reason,
        HttpError::Setup(call) => trf!("{call} 失败", "{call} failed"),
        HttpError::Network(detail) => trf!(
            "AI 接口网络请求失败（{detail}），请检查地址、网络或代理",
            "Network request to the AI service failed ({detail}). Check the address, network or proxy."
        ),
    }
}
