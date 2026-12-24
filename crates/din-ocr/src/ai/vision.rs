//! 用多模态模型识别图片中的文字。

use din_core::{
    tr, trf, CapturedFrame, HttpClient, HttpResponse, OcrEngine, OcrError, OcrProviderKind,
    OcrResult,
};

use super::request::{build_text_request_body, build_vision_request_body, normalize_endpoint};
use super::response::{
    extract_error_message, format_http_error, parse_ai_response_content, strip_markdown_fence,
};
use super::{post_json, request_error, AiApiProtocol};
use crate::cli::lines_to_result;
use crate::http::{is_local_endpoint, parse_url, system_client};

#[derive(Debug, Clone)]
pub struct AiVisionOcrConfig {
    /// 接口协议类型（OpenAI 兼容 / Ollama 原生 / Anthropic）
    pub protocol: AiApiProtocol,
    /// API 接口地址（由用户自行填写完整地址或基础路径）
    pub endpoint: String,
    /// API Key（本机 Ollama 等无需鉴权时可留空）
    pub api_key: String,
    /// 视觉模型名称（由用户自行填写）
    pub model: String,
    /// 识别提示词，可按需自定义排版或语言要求
    pub prompt: String,
}

impl Default for AiVisionOcrConfig {
    fn default() -> Self {
        Self {
            protocol: AiApiProtocol::OpenAi,
            endpoint: String::new(),
            api_key: String::new(),
            model: String::new(),
            prompt: "请准确识别图片中的所有文字，保持原有换行与段落结构，仅输出识别到的纯文本，不要添加任何解释或 Markdown 代码块标记。".into(),
        }
    }
}

/// 基于多模态 AI 模型的 OCR 引擎实现。
pub struct AiVisionOcrEngine {
    config: AiVisionOcrConfig,
    http: &'static dyn HttpClient,
}

impl AiVisionOcrEngine {
    pub fn new(config: AiVisionOcrConfig) -> Self {
        Self::with_http(config, system_client())
    }

    /// 指定网络实现，供测试或自带网络栈的平台使用。
    pub fn with_http(config: AiVisionOcrConfig, http: &'static dyn HttpClient) -> Self {
        Self { config, http }
    }

    pub fn config(&self) -> &AiVisionOcrConfig {
        &self.config
    }

    /// 将截帧编码为 `data:image/png;base64,...` 载荷，供多模态接口直接发送。
    pub fn encode_frame_data_url(frame: &CapturedFrame) -> Result<String, OcrError> {
        let b64 = Self::encode_frame_base64(frame)?;
        Ok(format!("data:image/png;base64,{b64}"))
    }

    fn encode_frame_base64(frame: &CapturedFrame) -> Result<String, OcrError> {
        let png_bytes = frame.encode_png().map_err(|e| {
            OcrError::Failed(trf!("PNG 编码失败: {e}", "Couldn't encode the PNG: {e}"))
        })?;
        Ok(encode_base64(&png_bytes))
    }

    /// 发送轻量文本握手请求，验证当前协议、Endpoint、模型名与 API Key 是否可用。
    pub fn test_connection(&self) -> Result<String, OcrError> {
        if !self.is_available() {
            return Err(OcrError::NotConfigured(
                tr!("请先填写 API Endpoint、模型名称与 API Key（本地/Ollama 接口可留空 Key）", "Fill in the API endpoint, model name and API key first (the key is optional for local/Ollama)").into(),
            ));
        }
        let endpoint = normalize_endpoint(self.config.protocol, self.config.endpoint.trim());
        let body = build_text_request_body(
            self.config.protocol,
            self.config.model.trim(),
            "Reply OK",
            Some(16),
        );
        let HttpResponse { status, body: resp } = post_json(
            self.http,
            self.config.protocol,
            &endpoint,
            self.config.api_key.trim(),
            body.as_bytes(),
        )
        .map_err(|err| OcrError::Failed(request_error(err)))?;
        if !(200..300).contains(&status) {
            return Err(OcrError::Failed(format_http_error(status, &resp)));
        }
        let reply = parse_ai_response_content(self.config.protocol, &resp).ok_or_else(|| {
            OcrError::Failed(
                tr!(
                    "接口已响应，但未解析到模型回复内容",
                    "The API answered, but the reply had no model output"
                )
                .into(),
            )
        })?;
        Ok(reply.trim().to_string())
    }
}

impl OcrEngine for AiVisionOcrEngine {
    fn kind(&self) -> OcrProviderKind {
        OcrProviderKind::AiVision
    }

    fn name(&self) -> &'static str {
        tr!("AI 视觉模型 OCR", "AI vision OCR")
    }

    fn is_available(&self) -> bool {
        let endpoint = self.config.endpoint.trim();
        let model = self.config.model.trim();
        if endpoint.is_empty() || model.is_empty() {
            return false;
        }
        if parse_url(&normalize_endpoint(self.config.protocol, endpoint)).is_err() {
            return false;
        }
        self.config.protocol == AiApiProtocol::Ollama
            || is_local_endpoint(endpoint)
            || !self.config.api_key.trim().is_empty()
    }

    fn recognize(&self, frame: &CapturedFrame) -> Result<OcrResult, OcrError> {
        if !self.is_available() {
            return Err(OcrError::NotConfigured(
                tr!(
                    "尚未配置 AI 视觉模型的 Endpoint / API Key / Model",
                    "The endpoint, API key or model for AI vision isn't set"
                )
                .into(),
            ));
        }

        let endpoint = normalize_endpoint(self.config.protocol, self.config.endpoint.trim());
        let b64 = Self::encode_frame_base64(frame)?;
        let body = build_vision_request_body(
            self.config.protocol,
            self.config.model.trim(),
            self.config.prompt.trim(),
            &b64,
        );
        let HttpResponse { status, body: resp } = post_json(
            self.http,
            self.config.protocol,
            &endpoint,
            self.config.api_key.trim(),
            body.as_bytes(),
        )
        .map_err(|err| OcrError::Failed(request_error(err)))?;
        if !(200..300).contains(&status) {
            return Err(OcrError::Failed(format_http_error(status, &resp)));
        }

        if let Some(content) = parse_ai_response_content(self.config.protocol, &resp) {
            let cleaned = strip_markdown_fence(&content);
            let lines = cleaned
                .lines()
                .map(str::trim_end)
                .filter(|l| !l.trim().is_empty())
                .map(ToOwned::to_owned)
                .collect();
            return Ok(lines_to_result(lines));
        }

        if let Some(msg) = extract_error_message(&resp) {
            return Err(OcrError::Failed(trf!(
                "AI 接口返回错误：{msg}",
                "The AI service returned an error: {msg}"
            )));
        }
        Err(OcrError::Failed(
            tr!(
                "未能从 AI 响应中解析出识别文本",
                "Couldn't find recognized text in the AI response"
            )
            .into(),
        ))
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
