//! 文字识别、翻译与二维码。引擎接口在 `din-core`；这里只有带 `cfg(windows)` 的模块调用系统。

mod ai;
mod cli;
mod config;
mod http;
#[cfg(windows)]
mod local_ocr;
mod manager;
#[cfg(not(windows))]
mod missing;
#[cfg(windows)]
pub mod mmmojo_ocr;
mod plugin;
mod pp_ocr;
mod qr;
mod translate;
#[cfg(windows)]
mod windows_native;

pub use ai::{AiApiProtocol, AiVisionOcrConfig, AiVisionOcrEngine};
pub use config::{create_engine, LocalOcrConfig, OcrConfig, SystemOcrConfig};
#[cfg(windows)]
pub use local_ocr::{
    detect_local_ocr_paths, prewarm_local_ocr_detection, DetectedLocalOcr, LocalOcrEngine,
};
pub use manager::OcrManager;
pub use plugin::{PluginOcr, PluginTranslator};
pub use pp_ocr::{PpOcrConfig, PpOcrEngine};
pub use qr::decode_qr_bgra;
pub use translate::{
    auto_target_lang, ocr_and_translate, AiTranslator, AiTranslatorConfig, FreeWebTranslator,
};
#[cfg(windows)]
pub use windows_native::WindowsOcrEngine;

pub use din_core::{
    OcrEngine, OcrError, OcrLine, OcrProviderKind, OcrResult, OcrWord, TranslateError,
    TranslateLine, TranslateRequest, TranslateResult, Translator, TranslatorKind,
};
