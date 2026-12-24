//! 鼠标消息。

use super::actions::apply_dropdown_choice;
use super::keys::apply_edit_text;
use super::SETTINGS_WIN;
use crate::floating_ui::{apply_cursor, mouse_point, track_mouse_leave, CursorKind};
use din_ui_core::settings::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, ShowWindow, HTCLIENT, SW_HIDE};

/// 悬停、拖动滑杆与滚动条。
pub unsafe fn on_mouse_move(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = mouse_point(lparam);
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if !st.ui.tracking {
                track_mouse_leave(hwnd);
                st.ui.tracking = true;
            }
            if let Some(dd_id) = st.ui.dragging_slider {
                // 拖动滑杆：按当前指针位置吸附档位，档位变化才落盘，避免刷爆保存提示。
                if let Some(hit) = st
                    .ui
                    .hits
                    .iter()
                    .find(|h| h.id == ControlId::Slider(dd_id))
                    .copied()
                {
                    let idx = slider_idx_at(pt.x, hit.rect, dropdown_option_count(dd_id));
                    if st.ui.slider_last_idx != Some(idx) {
                        st.ui.slider_last_idx = Some(idx);
                        apply_dropdown_choice(st, dd_id, idx);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                return;
            }
            if let Some((grab_y, start_scroll)) = st.ui.dragging_scrollbar {
                if let (Some(track), Some(thumb)) = (st.ui.scrollbar_track, st.ui.scrollbar_thumb) {
                    let travel = (track.height as i32 - thumb.height as i32).max(1);
                    let delta_scroll = ((pt.y - grab_y) as f32 / travel as f32
                        * st.ui.max_scroll as f32)
                        .round() as i32;
                    let next = (start_scroll + delta_scroll).clamp(0, st.ui.max_scroll);
                    if next != st.ui.scroll_y {
                        st.ui.scroll_y = next;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                return;
            }
            let next = hit_control(&st.ui.hits, pt);
            if next != st.ui.hovered {
                st.ui.hovered = next;
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
    LRESULT(0)
}

/// 结束拖动。
pub unsafe fn on_left_up(hwnd: HWND) -> LRESULT {
    let mut released = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if st.ui.dragging_scrollbar.take().is_some() {
                released = true;
                let _ = InvalidateRect(hwnd, None, false);
            }
            if st.ui.dragging_slider.take().is_some() {
                st.ui.slider_last_idx = None;
                released = true;
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
    if released {
        let _ = ReleaseCapture();
    }
    LRESULT(0)
}

/// 按悬停的控件换光标。
pub unsafe fn on_set_cursor(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hit_test = (lparam.0 & 0xFFFF) as u32;
    if wparam.0 == hwnd.0 as usize && hit_test == HTCLIENT {
        let kind = SETTINGS_WIN.with(|slot| {
            slot.borrow().as_ref().map(|st| match st.ui.hovered {
                Some(ControlId::Input(_) | ControlId::SearchBox) => CursorKind::IBeam,
                Some(_) => CursorKind::Hand,
                None => CursorKind::Arrow,
            })
        });
        if let Some(k) = kind {
            if apply_cursor(k) {
                return LRESULT(1);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// 滚动内容区。
pub unsafe fn on_wheel(hwnd: HWND, wparam: WPARAM) -> LRESULT {
    let delta = ((wparam.0 >> 16) as i16) as i32;
    let mut hide_edit: Option<HWND> = None;
    SETTINGS_WIN.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            if st.ui.open_dropdown.is_some() {
                st.ui.open_dropdown = None;
            }
            let step = (44.0 * st.ui.scale).round() as i32;
            let next = (st.ui.scroll_y - delta.signum() * step).clamp(0, st.ui.max_scroll);
            if next != st.ui.scroll_y {
                if let Some(inp) = st.ui.focused_input.take() {
                    apply_edit_text(st, inp);
                    hide_edit = Some(st.inline_edit);
                }
                st.ui.scroll_y = next;
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
    if let Some(ed) = hide_edit {
        let _ = ShowWindow(ed, SW_HIDE);
    }
    LRESULT(0)
}
