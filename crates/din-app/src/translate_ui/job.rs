//! 识别与翻译的后台任务。

use super::{TranslateWinState, WM_TRANS_READY};
use din_core::{tr, trf};
use din_ocr::{
    auto_target_lang, AiTranslator, AiTranslatorConfig, FreeWebTranslator, OcrProviderKind,
    OcrResult, PluginTranslator, TranslateRequest, Translator,
};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetWindowTextW};

/// 识别结束后的窗口标题，以及原文框、译文框里的结果或提示。
pub unsafe fn set_ocr_texts(hwnd: HWND, st: &TranslateWinState) {
    let name = tr!("Din 文字识别与翻译", "Din text recognition and translation");
    let title = HSTRING::from(if st.provider.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {}", st.provider)
    });
    let _ = SetWindowTextW(hwnd, &title);
    if let Some(e) = &st.ui.ocr_error {
        let hint = trf!(
            "识别失败：{e}\r\n\r\n排查建议：\r\n1. 打开托盘「设置中心 → 文字识别」\r\n2. 勾选「自动回退至 Windows 原生 OCR」或切换为 Windows 原生 OCR / AI 视觉模型 OCR",
            "Recognition failed: {e}\r\n\r\nThings to try:\r\n1. Open \"Settings → Text recognition\" from the tray\r\n2. Turn on \"Fall back to Windows OCR on failure\", or switch to Windows OCR or AI vision OCR"
        );
        let _ = SetWindowTextW(st.source_edit, &HSTRING::from(hint));
        let _ = SetWindowTextW(st.trans_edit, w!(""));
    } else if st.ui.source_full_text.trim().is_empty() {
        let _ = SetWindowTextW(
            st.source_edit,
            trw!("未在选区内识别到文字。", "No text found in the selection."),
        );
        let _ = SetWindowTextW(
            st.trans_edit,
            trw!(
                "请尝试放大选区或选择更清晰的文字区域。",
                "Try a larger selection or an area with clearer text."
            ),
        );
    } else {
        let _ = SetWindowTextW(
            st.source_edit,
            &HSTRING::from(to_crlf(&st.ui.source_full_text)),
        );
    }
}

pub struct OcrPayload {
    pub provider: String,
    pub result: Result<OcrResult, String>,
}

pub struct TransPayload {
    pub full_translated: String,
    pub line_translations: Vec<String>,
}

/// 按需启动后台翻译（仅当用户主动点击「显示译文」或「译文覆盖」时触发）。
pub fn trigger_translation_if_needed(hwnd: HWND, st: &mut TranslateWinState) {
    if st.ui.trans_loading
        || !st.ui.full_translated.is_empty()
        || st.ui.source_full_text.trim().is_empty()
    {
        return;
    }
    st.ui.trans_loading = true;
    unsafe {
        let _ = SetWindowTextW(st.trans_edit, trw!("正在翻译...", "Translating..."));
    }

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
            plugin
                .translate(&req)
                .unwrap_or_else(|e| trf!("翻译失败：{e}", "Translation failed: {e}"))
        } else if used_ai {
            ai_translator
                .translate(&req)
                .or_else(|_| web_translator.translate(&req))
                .unwrap_or_else(|e| trf!("翻译失败：{e}", "Translation failed: {e}"))
        } else {
            web_translator
                .translate(&req)
                .or_else(|e| {
                    if ai_translator.is_available() {
                        ai_translator.translate(&req)
                    } else {
                        Err(e)
                    }
                })
                .unwrap_or_else(|e| trf!("翻译失败：{e}", "Translation failed: {e}"))
        };

        let mut line_translations: Vec<String> =
            full_translated.lines().map(ToOwned::to_owned).collect();
        if one_by_one && line_translations.len() != line_texts.len() && line_texts.len() <= 16 {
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
