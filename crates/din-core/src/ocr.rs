//! 文字识别的结果与引擎接口。各平台的识别引擎都实现 [`OcrEngine`]。

use thiserror::Error;

use crate::{trf, CapturedFrame, PhysicalRect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrWord {
    pub text: String,
    pub bounds: PhysicalRect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrLine {
    pub text: String,
    pub bounds: PhysicalRect,
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OcrResult {
    pub lines: Vec<OcrLine>,
}

impl OcrResult {
    /// 按行拼接全部识别文本，便于一键复制。
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("{}", trf!("无效的图像数据：{}", "Invalid image data: {}", .0))]
    InvalidImage(String),
    #[error("{}", trf!("OCR 引擎不可用：{}", "OCR engine unavailable: {}", .0))]
    Unavailable(String),
    #[error("{}", trf!("OCR 识别失败：{}", "OCR failed: {}", .0))]
    Failed(String),
    #[error("{}", trf!("该引擎尚未完成本地组件配置：{}", "This engine isn't set up yet: {}", .0))]
    NotConfigured(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrProviderKind {
    /// 本地客户端 OCR（默认首选，可配置指向本地 OCR 组件）
    LocalOcr,
    /// 操作系统自带的离线 OCR（Windows 上是 `Windows.Media.Ocr`）
    SystemNative,
    /// PP-OCRv4 离线模型引擎（按需下载独立模型/子进程）
    PpOcr,
    /// 多模态 AI 视觉模型 OCR（支持 OpenAI 兼容接口）
    AiVision,
    /// 用户装的插件
    Plugin,
}

/// 统一 OCR 引擎抽象接口，便于后续在设置中心动态切换与扩展实现。
pub trait OcrEngine: Send + Sync {
    fn kind(&self) -> OcrProviderKind;
    fn name(&self) -> &str;
    fn is_available(&self) -> bool;
    fn recognize(&self, frame: &CapturedFrame) -> Result<OcrResult, OcrError>;
}
