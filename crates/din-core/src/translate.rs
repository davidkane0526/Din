//! 翻译的请求、结果与引擎接口。

use thiserror::Error;

use crate::{trf, OcrError, OcrLine};

#[derive(Debug, Error)]
pub enum TranslateError {
    #[error("{}", trf!("OCR 识别失败：{}", "OCR failed: {}", .0))]
    Ocr(#[from] OcrError),
    #[error("{}", trf!("翻译引擎尚未配置：{}", "Translation isn't set up: {}", .0))]
    NotConfigured(String),
    #[error("{}", trf!("翻译请求失败：{}", "Translation request failed: {}", .0))]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateRequest {
    pub text: String,
    /// 源语言（如 `"auto"`、`"en"`、`"zh-CN"`）
    pub source_lang: String,
    /// 目标语言（如 `"zh-CN"`、`"en"`）
    pub target_lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateLine {
    pub original: OcrLine,
    pub translated: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranslateResult {
    pub source_text: String,
    pub translated_text: String,
    pub lines: Vec<TranslateLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslatorKind {
    /// 免 Key 在线翻译（自动走系统代理）
    FreeWeb,
    /// OpenAI 兼容大模型翻译（支持 DeepSeek / OpenAI / 本地 Ollama 等）
    AiChat,
    /// 自定义外部翻译接口
    CustomEndpoint,
    /// 用户装的插件
    Plugin,
}

/// 统一翻译引擎抽象接口，支持在截图翻译流程中自由替换后端。
pub trait Translator: Send + Sync {
    fn kind(&self) -> TranslatorKind;
    fn name(&self) -> &str;
    fn is_available(&self) -> bool;
    fn translate(&self, req: &TranslateRequest) -> Result<String, TranslateError>;
}
