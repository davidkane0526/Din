//! 用大模型翻译。

use din_core::{
    tr, trf, HttpClient, HttpResponse, TranslateError, TranslateRequest, Translator, TranslatorKind,
};

use super::auto_target_lang;
use crate::ai::{
    build_text_request_body, extract_error_message, normalize_endpoint, parse_ai_response_content,
    post_json, request_error, AiApiProtocol,
};
use crate::http::{is_local_endpoint, system_client};

#[derive(Debug, Clone)]
pub struct AiTranslatorConfig {
    pub protocol: AiApiProtocol,
    pub endpoint: String,
    pub api_key: String,
    pub model: String,
}

impl Default for AiTranslatorConfig {
    fn default() -> Self {
        Self {
            protocol: AiApiProtocol::OpenAi,
            endpoint: String::new(),
            api_key: String::new(),
            model: String::new(),
        }
    }
}

pub struct AiTranslator {
    config: AiTranslatorConfig,
    http: &'static dyn HttpClient,
}

impl AiTranslator {
    pub fn new(config: AiTranslatorConfig) -> Self {
        Self::with_http(config, system_client())
    }

    pub fn with_http(config: AiTranslatorConfig, http: &'static dyn HttpClient) -> Self {
        Self { config, http }
    }

    pub fn config(&self) -> &AiTranslatorConfig {
        &self.config
    }
}

impl Translator for AiTranslator {
    fn kind(&self) -> TranslatorKind {
        TranslatorKind::AiChat
    }

    fn name(&self) -> &'static str {
        tr!("AI 模型翻译", "AI translation")
    }

    fn is_available(&self) -> bool {
        let ep = self.config.endpoint.trim();
        let model = self.config.model.trim();
        if ep.is_empty() || model.is_empty() {
            return false;
        }
        self.config.protocol == AiApiProtocol::Ollama
            || is_local_endpoint(ep)
            || !self.config.api_key.trim().is_empty()
    }

    fn translate(&self, req: &TranslateRequest) -> Result<String, TranslateError> {
        if !self.is_available() {
            return Err(TranslateError::NotConfigured(
                tr!(
                    "尚未配置 AI 翻译的 Endpoint / API Key / Model",
                    "The endpoint, API key or model for AI translation isn't set"
                )
                .into(),
            ));
        }
        if req.text.trim().is_empty() {
            return Ok(String::new());
        }
        let target = if req.target_lang.is_empty() || req.target_lang == "auto" {
            auto_target_lang(&req.text)
        } else {
            req.target_lang.as_str()
        };
        let target_desc = match target {
            "zh-CN" | "zh" => "简体中文",
            "en" => "英文",
            other => other,
        };
        let prompt = format!(
            "将以下内容准确翻译为{target_desc}，严格保持原有行数与换行结构，仅输出译文，不要解释：\n\n{}",
            req.text
        );
        let endpoint = normalize_endpoint(self.config.protocol, self.config.endpoint.trim());
        let body = build_text_request_body(
            self.config.protocol,
            self.config.model.trim(),
            &prompt,
            None,
        );
        let HttpResponse { status, body: resp } = post_json(
            self.http,
            self.config.protocol,
            &endpoint,
            self.config.api_key.trim(),
            body.as_bytes(),
        )
        .map_err(|err| TranslateError::Failed(request_error(err)))?;
        if !(200..300).contains(&status) {
            let detail = extract_error_message(&resp).unwrap_or_else(|| format!("HTTP {status}"));
            return Err(TranslateError::Failed(trf!(
                "AI 翻译请求失败：{detail}",
                "AI translation request failed: {detail}"
            )));
        }
        parse_ai_response_content(self.config.protocol, &resp).ok_or_else(|| {
            TranslateError::Failed(
                tr!(
                    "未能从 AI 响应中解析出译文",
                    "Couldn't find a translation in the AI response"
                )
                .into(),
            )
        })
    }
}
