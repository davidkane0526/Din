//! 编辑器窗口的消息。

use super::backbuffer::EditorPaintTarget;
use super::input::{on_ime_start, on_key_down, on_left_down, on_mouse_move, on_wheel};
use super::{EditorWinState, ACTIVE_EDITOR_COUNT, WM_EDITOR_THEME_CHANGED};
use crate::canvas::ToolKind;
use crate::floating_ui::{mouse_point, WM_MOUSELEAVE};
use din_core::{PhysicalPoint, PhysicalRect};
use din_ui_core::image_editor::interaction::DragAction;
use din_ui_core::image_editor::render::{render_editor, RenderScope};
use din_ui_core::image_editor::state::{CropHandle, EditorTool, StripOrientation};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, ScreenToClient, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, IsZoomed,
    LoadCursorW, SetCursor, SetWindowLongPtrW, GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW,
    IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, MINMAXINFO, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, WM_CHAR,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE,
};

pub fn cursor_for_handle(handle: CropHandle, strip_orient: Option<StripOrientation>) -> PCWSTR {
    match handle {
        CropHandle::StripStart | CropHandle::StripEnd => match strip_orient {
            Some(StripOrientation::Horizontal) => IDC_SIZENS,
            _ => IDC_SIZEWE,
        },
        CropHandle::StripMove | CropHandle::Move => IDC_SIZEALL,
        CropHandle::Top | CropHandle::Bottom => IDC_SIZENS,
        CropHandle::Left | CropHandle::Right => IDC_SIZEWE,
        CropHandle::TopLeft | CropHandle::BottomRight => IDC_SIZENWSE,
        CropHandle::TopRight | CropHandle::BottomLeft => IDC_SIZENESW,
    }
}

pub unsafe extern "system" fn editor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCALCSIZE {
        if wparam.0 != 0 {
            if IsZoomed(hwnd).as_bool() {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let frame = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                params.rgrc[0].left += frame;
                params.rgrc[0].top += frame;
                params.rgrc[0].right -= frame;
                params.rgrc[0].bottom -= frame;
            }
            return LRESULT(0);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<EditorWinState>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_EDITOR_THEME_CHANGED => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.request_full_repaint(hwnd);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if let Ok(st) = cell.try_borrow() {
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                mmi.ptMinTrackSize.x = (720.0 * st.ui.scale).round() as i32;
                mmi.ptMinTrackSize.y = (480.0 * st.ui.scale).round() as i32;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => on_nc_hit_test(cell, hwnd, lparam),
        WM_SIZE => {
            let cw = (lparam.0 & 0xFFFF) as i32;
            let ch = ((lparam.0 >> 16) & 0xFFFF) as i32;
            if cw > 0 && ch > 0 {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    st.ui.width = cw;
                    st.ui.height = ch;
                    st.ensure_backbuffer();
                    st.ui.relayout();
                    let canvas_rc = st.ui.layout.canvas_rect;
                    let (iw, ih) = (st.ui.doc.width(), st.ui.doc.height());
                    st.ui.doc.viewport.clamp_pan(canvas_rc, iw, ih);
                    st.ui.relayout();
                    st.request_full_repaint(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => on_paint(cell, hwnd),
        WM_MOUSEMOVE => on_mouse_move(cell, hwnd, lparam),
        WM_MOUSELEAVE => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.tracking = false;
                st.ui.hovered_handle = None;
                if st.ui.hovered.take().is_some() {
                    st.request_full_repaint(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => on_set_cursor(cell, hwnd, msg, wparam, lparam),
        WM_MBUTTONDOWN => {
            let pt = mouse_point(lparam);
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.ui.layout.canvas_rect.contains(pt) {
                    if st.ui.hovered.take().is_some() {
                        st.request_full_repaint(hwnd);
                    }
                    st.ui.drag = DragAction::Panning {
                        start_client: pt,
                        orig_pan_x: st.ui.doc.viewport.pan_x,
                        orig_pan_y: st.ui.doc.viewport.pan_y,
                    };
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                if matches!(st.ui.drag, DragAction::Panning { .. }) {
                    st.ui.drag = DragAction::Idle;
                    let _ = ReleaseCapture();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => on_left_down(cell, hwnd, lparam),
        WM_LBUTTONUP => {
            let mut had_drag = false;
            if let Ok(mut st) = cell.try_borrow_mut() {
                if !matches!(st.ui.drag, DragAction::Idle) {
                    had_drag = true;
                    match st.ui.finish_drag() {
                        Some(RenderScope::Full) => st.request_full_repaint(hwnd),
                        Some(RenderScope::CanvasOnly) => st.request_canvas_repaint(hwnd),
                        None => {}
                    }
                }
            }
            if had_drag {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let pt = mouse_point(lparam);
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.ui.layout.hit_test(pt).is_none()
                    && st.ui.layout.canvas_rect.contains(pt)
                    && st.ui.doc.active_tool.is_none()
                {
                    if (st.ui.doc.viewport.zoom - 1.0).abs() < 0.02 {
                        st.ui.fit_to_canvas();
                    } else {
                        st.ui.doc.viewport.reset_actual_size();
                    }
                    st.ui.relayout();
                    st.request_full_repaint(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.ui.doc.canvas.is_editing_text() {
                    st.ui.doc.canvas.commit_text();
                    st.request_full_repaint(hwnd);
                } else if st.ui.doc.cancel_pending_cut() {
                    st.ui.relayout();
                    st.request_full_repaint(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => on_wheel(cell, hwnd, wparam, lparam),
        WM_KEYDOWN => on_key_down(cell, hwnd, wparam),
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if let Ok(mut st) = cell.try_borrow_mut() {
                    if st.ui.doc.canvas.is_editing_text() && st.ui.doc.canvas.push_text_char(ch) {
                        if st.ui.hovered.is_some() {
                            st.request_full_repaint(hwnd);
                        } else {
                            st.request_canvas_repaint(hwnd);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => on_ime_start(cell, hwnd, msg, wparam, lparam),
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr as *mut RefCell<EditorWinState>));
            ACTIVE_EDITOR_COUNT.fetch_sub(1, Ordering::Relaxed);
            crate::memory::reclaim_after_transient_close();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 自绘标题栏与边框的命中。
pub unsafe fn on_nc_hit_test(
    cell: &RefCell<EditorWinState>,
    hwnd: HWND,
    lparam: LPARAM,
) -> LRESULT {
    let gx = (lparam.0 & 0xFFFF) as i16 as i32;
    let gy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        if let Ok(st) = cell.try_borrow() {
            let lx = gx - rc.left;
            let ly = gy - rc.top;
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if !IsZoomed(hwnd).as_bool() {
                let b = (6.0 * st.ui.scale).round().max(5.0) as i32;
                let left = lx < b;
                let right = lx >= w - b;
                let top = ly < b;
                let bottom = ly >= h - b;
                if top && left {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if top && right {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if bottom && left {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if bottom && right {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if left {
                    return LRESULT(HTLEFT as isize);
                }
                if right {
                    return LRESULT(HTRIGHT as isize);
                }
                if top {
                    return LRESULT(HTTOP as isize);
                }
                if bottom {
                    return LRESULT(HTBOTTOM as isize);
                }
            }
            if st
                .ui
                .layout
                .is_titlebar_drag_area(PhysicalPoint::new(lx, ly))
            {
                return LRESULT(HTCAPTION as isize);
            }
        }
    }
    LRESULT(HTCLIENT as isize)
}

/// 重画需要更新的部分。
pub unsafe fn on_paint(cell: &RefCell<EditorWinState>, hwnd: HWND) -> LRESULT {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    if let Ok(mut st) = cell.try_borrow_mut() {
        st.full_invalidated = false;
        st.canvas_invalidated = false;
        let dirty = PhysicalRect::new(
            ps.rcPaint.left,
            ps.rcPaint.top,
            (ps.rcPaint.right - ps.rcPaint.left).max(0) as u32,
            (ps.rcPaint.bottom - ps.rcPaint.top).max(0) as u32,
        );
        let scope = if st.chrome_dirty || !st.backbuffer_ready {
            Some(RenderScope::Full)
        } else if st.canvas_dirty {
            Some(RenderScope::CanvasOnly)
        } else {
            None
        };
        if let Some(scope) = scope {
            if st.ensure_backbuffer() {
                let EditorWinState {
                    backbuffer,
                    fonts,
                    ui,
                    cache,
                    ..
                } = &mut *st;
                if let Some(bb) = backbuffer.as_mut() {
                    render_editor(
                        &mut EditorPaintTarget { buffer: bb, fonts },
                        &ui.layout,
                        &ui.doc,
                        cache,
                        ui.topmost,
                        ui.hovered,
                        scope,
                    );
                    st.chrome_dirty = false;
                    st.canvas_dirty = false;
                    st.backbuffer_ready = true;
                }
            }
        }
        if let Some(bb) = st.backbuffer.as_ref() {
            bb.present(hdc, dirty);
        }
    }
    let _ = EndPaint(hwnd, &ps);
    LRESULT(0)
}

/// 按悬停位置换光标。
pub unsafe fn on_set_cursor(
    cell: &RefCell<EditorWinState>,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hit_code = (lparam.0 & 0xFFFF) as u32;
    if hit_code != HTCLIENT {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cursor_id = cell
        .try_borrow()
        .ok()
        .map(|st| {
            if st.ui.hovered.is_some() {
                return IDC_HAND;
            }
            if matches!(st.ui.drag, DragAction::Panning { .. }) {
                return IDC_SIZEALL;
            }
            if let Some(h) = st.ui.hovered_handle {
                return cursor_for_handle(h, st.ui.doc.strip.map(|s| s.orientation));
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
            let client_pt = PhysicalPoint::new(pt.x, pt.y);
            if st.ui.layout.canvas_rect.contains(client_pt) {
                return match st.ui.doc.active_tool {
                    None => IDC_SIZEALL,
                    Some(EditorTool::Annotate(ToolKind::Text)) => IDC_IBEAM,
                    Some(EditorTool::StripCut | EditorTool::RectCrop | EditorTool::Annotate(_)) => {
                        IDC_CROSS
                    }
                };
            }
            IDC_ARROW
        })
        .unwrap_or(IDC_ARROW);
    if let Ok(cur) = LoadCursorW(None, cursor_id) {
        SetCursor(cur);
        return LRESULT(1);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
