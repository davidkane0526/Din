//! 识别与翻译的后台任务。

use super::{TranslateWinState, WM_TRANS_READY};
use din_core::tr;
use din_ocr::{
    auto_target_lang, AiTranslator, AiTranslatorConfig, FreeWebTranslator, OcrProviderKind,
    OcrResult, PluginTranslator, TranslateRequest, Translator,
};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetWindowTextW};

/// 窗口标题带上实际用的引擎。
pub fn set_title(hwnd: HWND, st: &TranslateWinState) {
    let name = tr!("文字识别", "Text recognition");
    let title = HSTRING::from(if st.provider.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {}", st.provider)
    });
    unsafe {
        let _ = SetWindowTextW(hwnd, &title);
    }
}

pub struct OcrPayload {
    pub provider: String,
    pub result: Result<OcrResult, String>,
}

pub struct TransPayload {
    pub full_translated: Result<String, String>,
    pub line_translations: Vec<String>,
}

/// 按需启动后台翻译（只在用户要看译文时触发；上次失败了会再试一次）。
pub fn trigger_translation_if_needed(hwnd: HWND, st: &mut TranslateWinState) {
    if st.ui.trans_loading
        || !st.ui.full_translated.is_empty()
        || st.ui.source_full_text.trim().is_empty()
    {
        return;
    }
    st.ui.trans_loading = true;
    st.ui.trans_error = None;

    let hwnd_raw = hwnd.0 as isize;
    let ocr_config = st.ocr_config.clone();
    let full_text = st.ui.source_full_text.clone();
    let line_texts: Vec<String> = st.ui.lines.iter().map(|l| l.text.clone()).collect();

    din_core::background(move || {
        let prefer_ai_trans = ocr_config.provider == OcrProviderKind::AiVision;
        let ai_translator = AiTranslator::new(AiTranslatorConfig {
            protocol: ocr_config.ai_vision.protocol,
            endpoint: ocr_config.ai_vision.endpoint.clone(),
            api_key: ocr_config.ai_vision.api_key.clone(),
            model: ocr_config.ai_vision.model.clone(),
        });
        let target = auto_target_lang(&full_text);
        let req = TranslateRequest {
            text: full_text,
            source_lang: "auto".into(),
            target_lang: target.into(),
        };
        let web_translator = FreeWebTranslator::default();
        let used_ai = prefer_ai_trans && ai_translator.is_available();
        // 选了插件就只用插件：用户可能正是不想把内容发到网上。
        let plugin = ocr_config.translator.map(PluginTranslator);
        let one_by_one = !used_ai && plugin.is_none();
        let full_translated = if let Some(plugin) = &plugin {
            plugin.translate(&req)
        } else if used_ai {
            ai_translator
                .translate(&req)
                .or_else(|_| web_translator.translate(&req))
        } else {
            web_translator.translate(&req).or_else(|e| {
                if ai_translator.is_available() {
                    ai_translator.translate(&req)
                } else {
                    Err(e)
                }
            })
        };

        let full_translated = full_translated.map_err(|e| e.to_string());
        let whole = full_translated.as_deref().unwrap_or_default();
        let mut line_translations: Vec<String> = whole.lines().map(ToOwned::to_owned).collect();
        if one_by_one
            && full_translated.is_ok()
            && line_translations.len() != line_texts.len()
            && line_texts.len() <= 16
        {
            line_translations = line_texts
                .iter()
                .map(|lt| {
                    web_translator
                        .translate(&TranslateRequest {
                            text: lt.clone(),
                            source_lang: "auto".into(),
                            target_lang: target.into(),
                        })
                        .unwrap_or_else(|_| lt.clone())
                })
                .collect();
        }

        let tp = Box::into_raw(Box::new(TransPayload {
            full_translated,
            line_translations,
        }));
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_TRANS_READY,
                WPARAM(0),
                LPARAM(tp as isize),
            );
        }
    });
}

pub fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}
