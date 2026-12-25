use std::path::PathBuf;

use din_core::{find_plugins, PluginKind, PLUGIN_PREFIX};
use din_ocr::{
    AiApiProtocol, AiVisionOcrConfig, LocalOcrConfig, OcrConfig, OcrProviderKind, PpOcrConfig,
    SystemOcrConfig,
};

use crate::config::AppConfig;

/// 将应用持久化配置转换为 `din-ocr` 运行时配置。
pub fn ocr_config(config: &AppConfig) -> OcrConfig {
    let provider = match config.ocr_engine.as_str() {
        "windows" => OcrProviderKind::SystemNative,
        "pp_ocr" => OcrProviderKind::PpOcr,
        "ai" => OcrProviderKind::AiVision,
        key if key.starts_with(PLUGIN_PREFIX) => OcrProviderKind::Plugin,
        _ => OcrProviderKind::LocalOcr,
    };
    let plugins = find_plugins(&AppConfig::plugins_dir());
    let plugin = |kind, key: &str| {
        let mut all = plugins.iter();
        all.find(|p| p.kind == kind && p.key == key).cloned()
    };
    let opt_path = |s: &str| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    };
    OcrConfig {
        provider,
        fallback_to_system: config.ocr_fallback_windows,
        local: LocalOcrConfig {
            ocr_exe_path: opt_path(&config.local_ocr_exe),
            runtime_dir: opt_path(&config.local_ocr_dir),
            bridge_exe: opt_path(&config.local_ocr_bridge),
        },
        system: SystemOcrConfig::default(),
        pp_ocr: PpOcrConfig {
            worker_exe: opt_path(&config.pp_ocr_worker),
            model_dir: opt_path(&config.pp_ocr_models),
            ..PpOcrConfig::default()
        },
        ai_vision: AiVisionOcrConfig {
            protocol: AiApiProtocol::from_key(&config.ai_ocr_protocol),
            endpoint: config.ai_ocr_endpoint.trim().to_string(),
            api_key: config.ai_ocr_api_key.trim().to_string(),
            model: config.ai_ocr_model.trim().to_string(),
            ..AiVisionOcrConfig::default()
        },
        plugin: plugin(PluginKind::Ocr, &config.ocr_engine),
        translator: plugin(PluginKind::Translate, &config.translate_engine),
    }
}
