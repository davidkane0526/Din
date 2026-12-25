//! 翻译窗口的消息。

use super::job::{set_title, trigger_translation_if_needed, OcrPayload, TransPayload};
use super::{
    render_translate_win, TranslateWinState, ACTIVE_TRANSLATE_COUNT, OPEN_TRANSLATE_HWNDS,
    WM_OCR_DONE, WM_TRANS_READY,
};
use crate::floating_ui::{apply_cursor, mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE};
use crate::material_host::active_palette;
use din_platform::write_text_to_clipboard;
use din_ui_core::caption::caption_height;
use din_ui_core::translate::{min_size, BtnId, SelectableWord};
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, GetStockObject, InvalidateRect, SetBkColor, SetTextColor,
    HDC, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, SetWindowLongPtrW, GWLP_USERDATA, HTCLIENT,
    MINMAXINFO, WM_CTLCOLORSTATIC, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_PRINTCLIENT,
    WM_SETCURSOR, WM_SIZE,
};

pub unsafe extern "system" fn translate_wnd_proc(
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
                let (w, h) = min_size(st.ui.scale);
                mmi.ptMinTrackSize.x = w;
                mmi.ptMinTrackSize.y = h + caption_height(st.ui.scale);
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
                    st.sync_edit();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_OCR_DONE => on_ocr_done(ptr, hwnd, lparam),
        WM_TRANS_READY => {
            if lparam.0 != 0 {
                let tp = Box::from_raw(lparam.0 as *mut TransPayload);
                if !ptr.is_null() {
                    let st = &mut *ptr;
                    st.ui.trans_loading = false;
                    match tp.full_translated {
                        Ok(text) => st.ui.full_translated = text,
                        Err(e) => st.ui.trans_error = Some(e),
                    }
                    st.ui.line_translations = tp.line_translations;
                    // 正看着原文时不动它，免得滚动位置跳回开头。
                    if st.ui.show_translation {
                        st.sync_text();
                    }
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
        WM_MOUSEMOVE => on_mouse_move(ptr, hwnd, lparam),
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tracking = false;
                let btn = st.ui.hovered_btn.take().is_some();
                let word = st.ui.hovered_word.take().is_some();
                if btn || word {
                    let _ = InvalidateRect(hwnd, None, false);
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
        WM_LBUTTONDOWN => on_left_down(ptr, hwnd, lparam),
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
                    copy(st);
                    let _ = InvalidateRect(hwnd, None, false);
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

/// 识别完成。
pub unsafe fn on_ocr_done(ptr: *mut TranslateWinState, hwnd: HWND, lparam: LPARAM) -> LRESULT {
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
            set_title(hwnd, st);
            st.sync_text();
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
    LRESULT(0)
}

/// 悬停提示。
pub unsafe fn on_mouse_move(ptr: *mut TranslateWinState, hwnd: HWND, lparam: LPARAM) -> LRESULT {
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
                // 底栏会说明停在哪个按钮上，跟着重画。
                st.ui.hovered_btn = next_btn;
                st.ui.hovered_word = next_word;
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
    LRESULT(0)
}

/// 点击按钮。
pub unsafe fn on_left_down(ptr: *mut TranslateWinState, hwnd: HWND, lparam: LPARAM) -> LRESULT {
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
            st.ui.toast = None;
            match btn {
                BtnId::Copy => copy(st),
                BtnId::ShowSource | BtnId::ShowTranslation => {
                    st.ui.show_text = true;
                    st.ui.show_translation = btn == BtnId::ShowTranslation;
                    if st.ui.show_translation {
                        trigger_translation_if_needed(hwnd, st);
                    }
                    st.sync_text();
                }
                BtnId::ToggleOverlay => {
                    st.ui.show_translation_overlay = !st.ui.show_translation_overlay;
                    if st.ui.show_translation_overlay {
                        trigger_translation_if_needed(hwnd, st);
                    }
                }
                BtnId::ToggleText => {
                    st.ui.show_text = !st.ui.show_text;
                    st.sync_edit();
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

/// 复制选中的字，没选就复制文字框里那一份。
fn copy(st: &mut TranslateWinState) {
    let (text, done) = st.ui.copy_text();
    if !text.trim().is_empty() && write_text_to_clipboard(&text).is_ok() {
        st.ui.toast = Some(done);
    }
}
