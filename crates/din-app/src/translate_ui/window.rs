//! 翻译窗口的消息。

use super::job::{set_ocr_texts, to_crlf, trigger_translation_if_needed, OcrPayload, TransPayload};
use super::{
    render_translate_win, TranslateWinState, ACTIVE_TRANSLATE_COUNT, OPEN_TRANSLATE_HWNDS,
    WM_OCR_DONE, WM_TRANS_READY,
};
use crate::floating_ui::{apply_cursor, mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE};
use crate::material_host::active_palette;
use din_core::tr;
use din_platform::write_text_to_clipboard;
use din_ui_core::translate::{BtnId, SelectableWord};
use std::sync::atomic::Ordering;
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, GetStockObject, InvalidateRect, SetBkColor, SetTextColor,
    HDC, PAINTSTRUCT, WHITE_BRUSH,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowTextW,
    GWLP_USERDATA, HTCLIENT, MINMAXINFO, WM_CTLCOLORSTATIC, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_PAINT, WM_PRINTCLIENT, WM_SETCURSOR, WM_SIZE,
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
        WM_OCR_DONE => on_ocr_done(ptr, hwnd, lparam),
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
        WM_MOUSEMOVE => on_mouse_move(ptr, hwnd, lparam),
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
            set_ocr_texts(hwnd, st);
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
