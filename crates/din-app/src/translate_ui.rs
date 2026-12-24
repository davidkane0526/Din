use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

use din_core::{tr, trf, CapturedFrame};
use din_ocr::{
    auto_target_lang, AiTranslator, AiTranslatorConfig, FreeWebTranslator, OcrConfig, OcrManager,
    OcrProviderKind, OcrResult, TranslateRequest, Translator,
};
use din_platform::{write_text_to_clipboard, PlatformError, SurfaceRole};
use din_ui_core::translate::{BtnId, SelectableWord, TranslateModel};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, GetStockObject,
    InvalidateRect, SetBkColor, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics,
    GetWindowLongPtrW, PostMessageW, RegisterClassW, SendMessageW, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_READONLY, GWLP_USERDATA, HTCLIENT, MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW,
    WM_CTLCOLORSTATIC, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SETFONT, WM_SIZE, WM_USER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, apply_window_app_icon, blit_surface_with_texts_mode, mouse_point,
    track_mouse_leave, CursorKind, WM_MOUSELEAVE,
};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::FontSet;
use din_ui_core::window::FloatingWindow;

const WM_OCR_DONE: u32 = WM_USER + 41;
const WM_TRANS_READY: u32 = WM_USER + 42;

static REGISTER_CLASS: Once = Once::new();
static ACTIVE_TRANSLATE_COUNT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static OPEN_TRANSLATE_HWNDS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// 返回当前处于打开状态的文字识别/翻译窗口数量。
pub fn active_count() -> usize {
    ACTIVE_TRANSLATE_COUNT.load(Ordering::Relaxed)
}

/// 当全局材质或深浅主题变更时，同步刷新全部已打开的识别与翻译窗口。
pub fn refresh_material_if_open() {
    let hwnds: Vec<HWND> = OPEN_TRANSLATE_HWNDS.with(|list| list.borrow().clone());
    for hwnd in hwnds {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslateWinState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.material.refresh();
                let new_brush = create_edit_bg_brush(st.material.is_translucent());
                let old = std::mem::replace(&mut st.edit_bg_brush, new_brush);
                if !old.is_invalid() {
                    let _ = DeleteObject(old);
                }
                apply_edit_theme(st.source_edit, st.material.is_translucent());
                apply_edit_theme(st.trans_edit, st.material.is_translucent());
                let _ = InvalidateRect(st.source_edit, None, true);
                let _ = InvalidateRect(st.trans_edit, None, true);
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
}

/// 界面语言切换后更新窗口标题与两侧文本框里的提示；识别、翻译出来的内容不动。
pub fn refresh_language_if_open() {
    let hwnds: Vec<HWND> = OPEN_TRANSLATE_HWNDS.with(|list| list.borrow().clone());
    for hwnd in hwnds {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslateWinState;
            if ptr.is_null() {
                continue;
            }
            let st = &mut *ptr;
            st.ui.toast = None;
            // 引擎名是识别时的语言，切换后不再显示，免得标题里两种语言混着。
            st.provider.clear();
            if !st.ui.ocr_loading {
                set_ocr_texts(hwnd, st);
            }
        }
    }
}

/// 界面快照脚本用：展开译文一栏（不发起翻译）。
pub fn debug_show_translation() {
    for hwnd in OPEN_TRANSLATE_HWNDS.with(|list| list.borrow().clone()) {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslateWinState;
            if !ptr.is_null() {
                (*ptr).ui.show_translation_pane = true;
                (*ptr).sync_compare_edits();
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
}

/// 识别结束后的窗口标题，以及原文框、译文框里的结果或提示。
unsafe fn set_ocr_texts(hwnd: HWND, st: &TranslateWinState) {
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

/// 让系统 EDIT 的滚动条跟随深浅主题（深色用 DarkMode_Explorer）。
fn apply_edit_theme(edit: HWND, translucent: bool) {
    let dark = active_palette(translucent).is_dark;
    unsafe {
        let _ = windows::Win32::UI::Controls::SetWindowTheme(
            edit,
            if dark {
                w!("DarkMode_Explorer")
            } else {
                w!("Explorer")
            },
            None,
        );
    }
}

fn create_edit_bg_brush(translucent: bool) -> HBRUSH {
    let colorref = active_palette(translucent).edit_bg_colorref;
    unsafe { CreateSolidBrush(COLORREF(colorref)) }
}

struct OcrPayload {
    provider: String,
    result: Result<OcrResult, String>,
}

struct TransPayload {
    full_translated: String,
    line_translations: Vec<String>,
}

struct TranslateWinState {
    material: WindowMaterial,
    edit_bg_brush: HBRUSH,
    fonts: FontSet,
    edit_font: HFONT,
    source_edit: HWND,
    trans_edit: HWND,
    bgra: Vec<u8>,
    ocr_config: OcrConfig,
    provider: String,
    tracking: bool,
    ui: TranslateModel,
}

impl TranslateWinState {
    /// 仅在窗口初始化、尺寸变化或切换对照/译文开关时同步无边框编辑框位置。
    fn sync_compare_edits(&self) {
        let Some((_, card1, card2_opt)) = self.ui.compute_compare_layout() else {
            unsafe {
                let _ = ShowWindow(self.source_edit, SW_HIDE);
                let _ = ShowWindow(self.trans_edit, SW_HIDE);
            }
            return;
        };
        let s = self.ui.scale;
        let hdr_h = (36.0 * s).round() as i32;
        let inner_pad = (12.0 * s).round() as i32;
        unsafe {
            crate::glass_host::move_child(
                self.source_edit,
                card1.x + inner_pad,
                card1.y + hdr_h,
                (card1.width as i32 - inner_pad * 2).max(40),
                (card1.height as i32 - hdr_h - inner_pad).max(30),
            );
            let _ = ShowWindow(self.source_edit, SW_SHOW);
            if let Some(card2) = card2_opt {
                crate::glass_host::move_child(
                    self.trans_edit,
                    card2.x + inner_pad,
                    card2.y + hdr_h,
                    (card2.width as i32 - inner_pad * 2).max(40),
                    (card2.height as i32 - hdr_h - inner_pad).max(30),
                );
                let _ = ShowWindow(self.trans_edit, SW_SHOW);
            } else {
                let _ = ShowWindow(self.trans_edit, SW_HIDE);
            }
        }
    }
}

/// 打开「左：原图划选复制 / 右：原文与译文对照栏」双栏交互浮窗。
pub fn spawn_translate_window(
    frame: CapturedFrame,
    ocr_config: OcrConfig,
) -> Result<(), PlatformError> {
    let hinstance = unsafe { GetModuleHandleW(None)? };
    let class_name = w!("Din.TranslateWindow");

    REGISTER_CLASS.call_once(|| unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(translate_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });

    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let scale = Win32Window(HWND::default()).scale_factor();
    let footer_h = (64.0 * scale).round() as i32;
    let compare_w = (330.0 * scale).round() as i32;
    let pad = (20.0 * scale).round() as i32;
    let max_w = ((sx as f32 * 0.86).round() as i32).max(760);
    let max_h = ((sy as f32 * 0.82).round() as i32).max(460);
    let min_w = (820.0 * scale).round() as i32;
    let min_h = (480.0 * scale).round() as i32;

    let want_w = (frame.width() as i32 + compare_w + pad * 2 + 24).clamp(min_w, max_w);
    let want_h = (frame.height() as i32 + pad * 2 + footer_h + 44).clamp(min_h, max_h);
    let x = ((sx - want_w) / 2).max(16);
    let y = ((sy - want_h) / 2).max(16);

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            class_name,
            trw!(
                "Din 文字识别与翻译 · 识别中...",
                "Din text recognition and translation · Reading..."
            ),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            want_w,
            want_h,
            None,
            None,
            hinstance,
            None,
        )?
    };
    apply_window_app_icon(hwnd);

    let scale = Win32Window(hwnd).scale_factor();
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let edit_font = unsafe {
        CreateFontW(
            -(14.5 * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Microsoft YaHei UI"),
        )
    };
    let edit_style = WS_CHILD
        | WS_VISIBLE
        | WS_VSCROLL
        | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32,
        );

    let (source_edit, trans_edit) = unsafe {
        let e1 = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            trw!("正在识别图中文字...", "Reading the text in the image..."),
            edit_style,
            0,
            0,
            100,
            100,
            hwnd,
            None,
            hinstance,
            None,
        )?;
        let e2 = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            trw!("等待翻译...", "Waiting to translate..."),
            edit_style,
            0,
            0,
            100,
            100,
            hwnd,
            None,
            hinstance,
            None,
        )?;
        SendMessageW(e1, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));
        SendMessageW(e2, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));
        // 宿主切到分层透明叠加层后，系统 EDIT 的 GDI 像素需回写 Alpha 才不会被材质"透穿"。
        crate::glass_host::install_opaque_child(e1);
        crate::glass_host::install_opaque_child(e2);
        (e1, e2)
    };

    let frame_for_ocr = frame.clone();
    let ocr_config_for_thread = ocr_config.clone();
    let material = WindowMaterial::new_panel(hwnd, SurfaceRole::MainPanel);
    let edit_bg_brush = create_edit_bg_brush(material.is_translucent());
    apply_edit_theme(source_edit, material.is_translucent());
    apply_edit_theme(trans_edit, material.is_translucent());
    let state = Box::new(TranslateWinState {
        material,
        edit_bg_brush,
        fonts: FontSet::new(scale),
        edit_font,
        source_edit,
        trans_edit,
        bgra: vec![0u8; (cw as usize) * (ch as usize) * 4],
        ocr_config,
        provider: String::new(),
        tracking: false,
        ui: TranslateModel::new(frame, scale, cw, ch),
    });
    state.sync_compare_edits();

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        ACTIVE_TRANSLATE_COUNT.fetch_add(1, Ordering::Relaxed);
        OPEN_TRANSLATE_HWNDS.with(|list| list.borrow_mut().push(hwnd));
        // 先换成自绘标题栏并备好首帧再显示，不会先闪一下系统标题栏。
        crate::glass_host::prepare_for_show(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        if let Some(st) =
            (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslateWinState).as_mut()
        {
            st.material.on_shown(st.ui.width, st.ui.height, st.ui.scale);
        }
        let _ = InvalidateRect(hwnd, None, false);
    }

    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let ocr = OcrManager::new(ocr_config_for_thread);
        let configured_name = ocr.active_engine().name().to_string();
        match ocr.recognize_with_provider(&frame_for_ocr) {
            Ok((res, used_provider)) => {
                let payload = Box::into_raw(Box::new(OcrPayload {
                    provider: used_provider,
                    result: Ok(res),
                }));
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_OCR_DONE,
                        WPARAM(0),
                        LPARAM(payload as isize),
                    );
                }
            }
            Err(e) => {
                let payload = Box::into_raw(Box::new(OcrPayload {
                    provider: configured_name,
                    result: Err(e.to_string()),
                }));
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_OCR_DONE,
                        WPARAM(0),
                        LPARAM(payload as isize),
                    );
                }
            }
        }
    });

    Ok(())
}

/// 按需启动后台翻译（仅当用户主动点击「显示译文」或「译文覆盖」时触发）。
fn trigger_translation_if_needed(hwnd: HWND, st: &mut TranslateWinState) {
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

    std::thread::spawn(move || {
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
        let full_translated = if used_ai {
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
        if !used_ai && line_translations.len() != line_texts.len() && line_texts.len() <= 16 {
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

fn render_translate_win(st: &mut TranslateWinState, hdc: HDC) {
    let (w, h) = (st.ui.width, st.ui.height);
    if w <= 0 || h <= 0 {
        return;
    }
    st.bgra.resize((w as usize) * (h as usize) * 4, 0);
    let translucent = st.material.is_translucent();
    let texts = st.ui.render(&mut st.bgra, translucent);
    blit_surface_with_texts_mode(hdc, w, h, &st.bgra, &st.fonts, &texts, translucent);
}

unsafe extern "system" fn translate_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslateWinState;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            let (bg_col, fg_col, brush_opt) = if !ptr.is_null() {
                let st = &*ptr;
                let p = active_palette(st.material.is_translucent());
                let b = (!st.edit_bg_brush.is_invalid()).then_some(st.edit_bg_brush);
                (p.edit_bg_colorref, p.edit_fg_colorref, b)
            } else {
                (0x00FF_FFFF, 0x0029_231F, None)
            };
            SetBkColor(hdc, COLORREF(bg_col));
            SetTextColor(hdc, COLORREF(fg_col));
            let ret = brush_opt
                .map(|b| b.0 as isize)
                .unwrap_or_else(|| GetStockObject(WHITE_BRUSH).0 as isize);
            LRESULT(ret)
        }
        WM_GETMINMAXINFO => {
            if !ptr.is_null() {
                let st = &*ptr;
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                // 英文的底部按钮更宽，窗口最窄时也要给左侧状态留出位置。
                let min_w = if din_core::is_english() { 780.0 } else { 660.0 };
                mmi.ptMinTrackSize.x = (min_w * st.ui.scale).round() as i32;
                mmi.ptMinTrackSize.y = (400.0 * st.ui.scale).round() as i32;
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let nw = (lparam.0 & 0xFFFF) as i16 as i32;
                let nh = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if nw > 0 && nh > 0 {
                    st.ui.width = nw;
                    st.ui.height = nh;
                    st.material
                        .on_resize(nw as u32, nh as u32, 96.0 * st.ui.scale);
                    st.sync_compare_edits();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_OCR_DONE => {
            if lparam.0 != 0 {
                let payload = Box::from_raw(lparam.0 as *mut OcrPayload);
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    st.ui.ocr_loading = false;
                    st.provider = payload.provider;
                    match payload.result {
                        Ok(res) => {
                            st.ui.words.clear();
                            for (line_idx, line) in res.lines.iter().enumerate() {
                                if !line.words.is_empty() {
                                    for w_item in &line.words {
                                        st.ui.words.push(SelectableWord {
                                            line_idx,
                                            text: w_item.text.clone(),
                                            img_bounds: w_item.bounds,
                                        });
                                    }
                                } else if line.bounds.width > 0 && line.bounds.height > 0 {
                                    st.ui.words.push(SelectableWord {
                                        line_idx,
                                        text: line.text.clone(),
                                        img_bounds: line.bounds,
                                    });
                                }
                            }
                            st.ui.selected_words = vec![false; st.ui.words.len()];
                            st.ui.source_full_text = res.full_text();
                            st.ui.lines = res.lines;
                            st.ui.ocr_error = None;
                        }
                        Err(e) => st.ui.ocr_error = Some(e),
                    }
                    set_ocr_texts(hwnd, st);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_TRANS_READY => {
            if lparam.0 != 0 {
                let tp = Box::from_raw(lparam.0 as *mut TransPayload);
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    st.ui.trans_loading = false;
                    st.ui.full_translated = tp.full_translated;
                    st.ui.line_translations = tp.line_translations;
                    let _ = SetWindowTextW(
                        st.trans_edit,
                        &HSTRING::from(to_crlf(&st.ui.full_translated)),
                    );
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !ptr.is_null() {
                render_translate_win(&mut *ptr, hdc);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_PRINTCLIENT => {
            // 透明材质模式下面板由 glass_host 合成上屏，这里把内容画进它给的离屏 DC。
            if !ptr.is_null() {
                render_translate_win(&mut *ptr, HDC(wparam.0 as _));
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let pt = mouse_point(lparam);
                if !st.tracking {
                    track_mouse_leave(hwnd);
                    st.tracking = true;
                }
                if st.ui.drag_anchor.is_some() {
                    st.ui.drag_current = Some(pt);
                    st.ui.update_drag_selection();
                    let _ = InvalidateRect(hwnd, None, false);
                } else {
                    let next_btn = st
                        .ui
                        .btns
                        .iter()
                        .find(|b| b.rect.contains(pt))
                        .map(|b| b.id);
                    let next_word = if next_btn.is_none() && !st.ui.show_translation_overlay {
                        st.ui.hit_word(pt)
                    } else {
                        None
                    };
                    if next_btn != st.ui.hovered_btn || next_word != st.ui.hovered_word {
                        let prev_btn = st.ui.hovered_btn;
                        let word_changed = next_word != st.ui.hovered_word;
                        st.ui.hovered_btn = next_btn;
                        st.ui.hovered_word = next_word;
                        if word_changed {
                            let _ = InvalidateRect(hwnd, None, false);
                        } else {
                            // 仅按钮悬停态变化时局部重绘按钮区域，不重刷文字与原图，彻底消除闪烁
                            for target_id in [prev_btn, next_btn].into_iter().flatten() {
                                if let Some(hit) = st.ui.btns.iter().find(|b| b.id == target_id) {
                                    let rc = RECT {
                                        left: hit.rect.x - 2,
                                        top: hit.rect.y - 2,
                                        right: hit.rect.right() + 2,
                                        bottom: hit.rect.bottom() + 2,
                                    };
                                    crate::glass_host::invalidate_content_rect(hwnd, rc);
                                }
                            }
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tracking = false;
                let prev_btn = st.ui.hovered_btn.take();
                let prev_word = st.ui.hovered_word.take();
                if prev_word.is_some() {
                    let _ = InvalidateRect(hwnd, None, false);
                } else if let Some(btn_id) = prev_btn {
                    if let Some(hit) = st.ui.btns.iter().find(|b| b.id == btn_id) {
                        let rc = RECT {
                            left: hit.rect.x - 2,
                            top: hit.rect.y - 2,
                            right: hit.rect.right() + 2,
                            bottom: hit.rect.bottom() + 2,
                        };
                        crate::glass_host::invalidate_content_rect(hwnd, rc);
                    }
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_test = (lparam.0 & 0xFFFF) as u32;
            if !ptr.is_null() && wparam.0 == hwnd.0 as usize && hit_test == HTCLIENT {
                let st = &*ptr;
                let kind = if st.ui.hovered_btn.is_some() {
                    CursorKind::Hand
                } else if st.ui.drag_anchor.is_some() || st.ui.hovered_word.is_some() {
                    CursorKind::IBeam
                } else {
                    CursorKind::Arrow
                };
                if apply_cursor(kind) {
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDBLCLK => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let pt = mouse_point(lparam);
                if !st.ui.show_translation_overlay {
                    if let Some(wi) = st.ui.hit_word(pt) {
                        let line_idx = st.ui.words[wi].line_idx;
                        for (i, sel) in st.ui.selected_words.iter_mut().enumerate() {
                            *sel = st.ui.words[i].line_idx == line_idx;
                        }
                        st.ui.toast = None;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let pt = mouse_point(lparam);
                if let Some(btn) = st
                    .ui
                    .btns
                    .iter()
                    .find(|b| b.rect.contains(pt))
                    .map(|b| b.id)
                {
                    match btn {
                        BtnId::CopySelection => {
                            let text = st.ui.selected_text();
                            if !text.trim().is_empty() && write_text_to_clipboard(&text).is_ok() {
                                st.ui.toast = Some(if st.ui.has_selection() {
                                    tr!("已复制选中文字", "Selected text copied")
                                } else {
                                    tr!("已复制全部原文", "All original text copied")
                                });
                            }
                        }
                        BtnId::CardCopySource => {
                            if !st.ui.source_full_text.trim().is_empty()
                                && write_text_to_clipboard(&st.ui.source_full_text).is_ok()
                            {
                                st.ui.toast = Some(tr!("已复制识别原文", "Original text copied"));
                            }
                        }
                        BtnId::ToggleTranslate => {
                            if !st.ui.source_full_text.trim().is_empty() {
                                st.ui.show_translation_pane = !st.ui.show_translation_pane;
                                if st.ui.show_translation_pane {
                                    st.ui.show_compare_pane = true;
                                    trigger_translation_if_needed(hwnd, st);
                                }
                                st.sync_compare_edits();
                                st.ui.toast = None;
                            }
                        }
                        BtnId::CardCopyTrans => {
                            if !st.ui.full_translated.trim().is_empty()
                                && write_text_to_clipboard(&st.ui.full_translated).is_ok()
                            {
                                st.ui.toast = Some(tr!("已复制翻译结果", "Translation copied"));
                            }
                        }
                        BtnId::ToggleOverlay => {
                            if !st.ui.source_full_text.trim().is_empty() {
                                st.ui.show_translation_overlay = !st.ui.show_translation_overlay;
                                if st.ui.show_translation_overlay {
                                    trigger_translation_if_needed(hwnd, st);
                                }
                                st.ui.toast = None;
                            }
                        }
                        BtnId::ToggleCompare => {
                            st.ui.show_compare_pane = !st.ui.show_compare_pane;
                            st.sync_compare_edits();
                            st.ui.toast = None;
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                } else if !st.ui.show_translation_overlay && st.ui.img_rect.contains(pt) {
                    st.ui.toast = None;
                    st.ui.selected_words.fill(false);
                    st.ui.drag_anchor = Some(pt);
                    st.ui.drag_current = Some(pt);
                    st.ui.update_drag_selection();
                    SetCapture(hwnd);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                if st.ui.drag_anchor.is_some() {
                    let _ = ReleaseCapture();
                    st.ui.drag_anchor = None;
                    st.ui.drag_current = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
            if !ptr.is_null() {
                let st = &mut *ptr;
                if vk == VK_ESCAPE.0 {
                    let _ = DestroyWindow(hwnd);
                } else if ctrl_down && vk == b'C' as u16 {
                    let text = st.ui.selected_text();
                    if !text.trim().is_empty() && write_text_to_clipboard(&text).is_ok() {
                        st.ui.toast = Some(if st.ui.has_selection() {
                            tr!("已复制选中文字", "Selected text copied")
                        } else {
                            tr!("已复制全部原文", "All original text copied")
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if ctrl_down && vk == b'A' as u16 {
                    st.ui.show_translation_overlay = false;
                    st.ui.select_all();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            OPEN_TRANSLATE_HWNDS.with(|list| list.borrow_mut().retain(|&h| h != hwnd));
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                let _ = DeleteObject(st.edit_font);
                if !st.edit_bg_brush.is_invalid() {
                    let _ = DeleteObject(st.edit_bg_brush);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                ACTIVE_TRANSLATE_COUNT.fetch_sub(1, Ordering::Relaxed);
                crate::memory::reclaim_after_transient_close();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}
