//! 识别引擎的配置与创建。

use std::path::PathBuf;

use din_core::{OcrEngine, OcrProviderKind, Plugin};

use crate::{AiVisionOcrConfig, AiVisionOcrEngine, PluginOcr, PpOcrConfig, PpOcrEngine};

#[derive(Debug, Clone, Default)]
pub struct LocalOcrConfig {
    /// 本地 OCR 可执行文件路径（可指向任意兼容的本地客户端 OCR 组件）
    pub ocr_exe_path: Option<PathBuf>,
    /// 本地运行库目录
    pub runtime_dir: Option<PathBuf>,
    /// 可选自定义外部桥接命令路径（输入图像路径，stdout 输出纯文本或 JSON）
    pub bridge_exe: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct SystemOcrConfig {
    /// 可选 BCP-47 语言标签（如 `"zh-Hans-CN"`、`"en-US"`）；为 `None` 时自动挑选：
    /// 已安装简体中文识别包就用简体中文（同样能认英文），否则用繁体中文，再否则用系统用户语言。
    pub language_tag: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OcrConfig {
    pub provider: OcrProviderKind,
    /// 首选引擎不可用时是否自动回退到系统自带引擎
    pub fallback_to_system: bool,
    pub local: LocalOcrConfig,
    pub system: SystemOcrConfig,
    pub pp_ocr: PpOcrConfig,
    pub ai_vision: AiVisionOcrConfig,
    /// 选中的识别插件。
    pub plugin: Option<Plugin>,
    /// 选中的翻译插件，没选就用在线翻译。
    pub translator: Option<Plugin>,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            provider: OcrProviderKind::LocalOcr,
            fallback_to_system: true,
            local: LocalOcrConfig::default(),
            system: SystemOcrConfig::default(),
            pp_ocr: PpOcrConfig::default(),
            ai_vision: AiVisionOcrConfig::default(),
            plugin: None,
            translator: None,
        }
    }
}

/// 根据配置构建对应的 OCR 引擎实例。
pub fn create_engine(config: &OcrConfig) -> Box<dyn OcrEngine> {
    match config.provider {
        OcrProviderKind::LocalOcr => local_engine(&config.local),
        OcrProviderKind::SystemNative => system_engine(&config.system),
        OcrProviderKind::PpOcr => Box::new(PpOcrEngine::new(config.pp_ocr.clone())),
        OcrProviderKind::AiVision => Box::new(AiVisionOcrEngine::new(config.ai_vision.clone())),
        OcrProviderKind::Plugin => Box::new(PluginOcr(config.plugin.clone())),
    }
}

#[cfg(windows)]
fn local_engine(config: &LocalOcrConfig) -> Box<dyn OcrEngine> {
    Box::new(crate::LocalOcrEngine::new(config.clone()))
}

#[cfg(windows)]
pub(crate) fn system_engine(config: &SystemOcrConfig) -> Box<dyn OcrEngine> {
    Box::new(crate::WindowsOcrEngine::new(config.clone()))
}

#[cfg(not(windows))]
fn local_engine(_: &LocalOcrConfig) -> Box<dyn OcrEngine> {
    Box::new(crate::missing::MissingEngine(OcrProviderKind::LocalOcr))
}

#[cfg(not(windows))]
pub(crate) fn system_engine(_: &SystemOcrConfig) -> Box<dyn OcrEngine> {
    Box::new(crate::missing::MissingEngine(OcrProviderKind::SystemNative))
}
