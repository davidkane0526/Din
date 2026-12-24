mod job;
mod window;

use self::job::{set_ocr_texts, OcrPayload};
use self::window::translate_wnd_proc;
use crate::floating_ui::Win32Window;
use crate::floating_ui::{apply_window_app_icon, blit_surface_with_texts_mode};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::FontSet;
use din_core::CapturedFrame;
use din_ocr::{OcrConfig, OcrManager};
use din_platform::{PlatformError, SurfaceRole};
use din_ui_core::translate::TranslateModel;
use din_ui_core::window::FloatingWindow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, InvalidateRect, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HDC,
    HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetClientRect, GetSystemMetrics, GetWindowLongPtrW, PostMessageW,
    RegisterClassW, SendMessageW, SetWindowLongPtrW, ShowWindow, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_SHOW, WM_SETFONT, WM_USER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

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
#[cfg(feature = "ui-snapshots")]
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

/// 界面快照脚本用：原文、译文两个文本框在屏幕上的位置，不含滚动条。
#[cfg(feature = "ui-snapshots")]
pub fn debug_text_areas() -> Vec<(&'static str, din_core::PhysicalRect)> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut out = Vec::new();
    for hwnd in OPEN_TRANSLATE_HWNDS.with(|list| list.borrow().clone()) {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TranslateWinState;
            let Some(st) = ptr.as_ref() else {
                continue;
            };
            for (name, edit) in [("source", st.source_edit), ("translation", st.trans_edit)] {
                let mut rc = RECT::default();
                if GetWindowRect(edit, &mut rc).is_ok() {
                    let bar = (20.0 * st.ui.scale) as i32;
                    let w = (rc.right - rc.left - bar).max(1) as u32;
                    let h = (rc.bottom - rc.top).max(1) as u32;
                    out.push((name, din_core::PhysicalRect::new(rc.left, rc.top, w, h)));
                }
            }
        }
    }
    out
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
    din_core::background(move || {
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
