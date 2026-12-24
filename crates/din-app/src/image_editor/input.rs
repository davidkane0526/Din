//! 鼠标、键盘与文字输入。

use super::{execute_deferred, EditorWinState};
use crate::canvas::ToolKind;
use crate::floating_ui::{mouse_point, track_mouse_leave};
use din_core::PhysicalPoint;
use din_ui_core::image_editor::interaction::{DeferredAction, DragAction};
use din_ui_core::image_editor::state::{EditorTool, StripAxisMode, StripOrientation};
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetCapture, SetFocus, VK_ADD, VK_CONTROL, VK_ESCAPE, VK_OEM_MINUS, VK_OEM_PLUS,
    VK_RETURN, VK_SHIFT, VK_SUBTRACT,
};
use windows::Win32::UI::WindowsAndMessaging::DefWindowProcW;

/// 悬停与拖动。
pub unsafe fn on_mouse_move(cell: &RefCell<EditorWinState>, hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = mouse_point(lparam);
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    if let Ok(mut st) = cell.try_borrow_mut() {
        if !st.tracking {
            track_mouse_leave(hwnd);
            st.tracking = true;
        }
        if !matches!(st.ui.drag, DragAction::Idle) {
            if st.ui.update_drag(pt, shift) {
                st.request_canvas_repaint(hwnd);
            }
        } else {
            let next_hov = st.ui.layout.hit_test(pt).map(|h| h.id);
            let next_handle = if next_hov.is_none() && st.ui.layout.canvas_rect.contains(pt) {
                match st.ui.doc.active_tool {
                    Some(EditorTool::StripCut) => {
                        st.ui
                            .doc
                            .hit_strip_handle(pt, st.ui.layout.canvas_rect, st.ui.scale)
                    }
                    Some(EditorTool::RectCrop) => {
                        st.ui
                            .doc
                            .hit_crop_handle(pt, st.ui.layout.canvas_rect, st.ui.scale)
                    }
                    Some(EditorTool::Annotate(_)) | None => None,
                }
            } else {
                None
            };
            if next_hov != st.ui.hovered {
                st.ui.hovered = next_hov;
                st.ui.hovered_handle = next_handle;
                st.request_full_repaint(hwnd);
            } else if next_handle != st.ui.hovered_handle {
                // 仅改变裁剪控点光标样式，不涉及像素变化，避免多余整窗重绘。
                st.ui.hovered_handle = next_handle;
            }
        }
    }
    LRESULT(0)
}

/// 点击按钮或开始拖动。
pub unsafe fn on_left_down(cell: &RefCell<EditorWinState>, hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = mouse_point(lparam);
    let _ = SetFocus(hwnd);
    let mut deferred = DeferredAction::None;
    let mut capture = false;

    if let Ok(mut st) = cell.try_borrow_mut() {
        if let Some(hit) = st.ui.layout.hit_test(pt) {
            deferred = st.ui.handle_control_click(hit.id);
            st.request_full_repaint(hwnd);
        } else if st.ui.layout.canvas_rect.contains(pt) {
            let cleared_hover = st.ui.hovered.take().is_some();
            let canvas_rc = st.ui.layout.canvas_rect;
            match st.ui.doc.active_tool {
                None => {
                    st.ui.drag = DragAction::Panning {
                        start_client: pt,
                        orig_pan_x: st.ui.doc.viewport.pan_x,
                        orig_pan_y: st.ui.doc.viewport.pan_y,
                    };
                    capture = true;
                    if cleared_hover {
                        st.request_full_repaint(hwnd);
                    }
                }
                Some(tool) => {
                    let img_pt = st.ui.doc.viewport.client_to_image_clamped(
                        pt,
                        canvas_rc,
                        st.ui.doc.width(),
                        st.ui.doc.height(),
                    );
                    match tool {
                        EditorTool::StripCut => {
                            if let (Some(h), Some(orig)) = (
                                st.ui.doc.hit_strip_handle(pt, canvas_rc, st.ui.scale),
                                st.ui.doc.strip,
                            ) {
                                st.ui.drag = DragAction::AdjustStrip {
                                    handle: h,
                                    orig,
                                    anchor_img: img_pt,
                                };
                            } else {
                                let had_existing = st.ui.doc.strip.take().is_some();
                                let initial_orient = match st.ui.doc.strip_axis {
                                    StripAxisMode::Row => Some(StripOrientation::Horizontal),
                                    StripAxisMode::Column => Some(StripOrientation::Vertical),
                                    StripAxisMode::Auto => None,
                                };
                                st.ui.drag = DragAction::NewStrip {
                                    anchor_img: img_pt,
                                    anchor_client: pt,
                                    locked: initial_orient,
                                    had_existing,
                                };
                            }
                            st.ui.sync_cut_confirm_button();
                            capture = true;
                            if cleared_hover {
                                st.request_full_repaint(hwnd);
                            } else {
                                st.request_canvas_repaint(hwnd);
                            }
                        }
                        EditorTool::RectCrop => {
                            if let (Some(h), Some(orig)) = (
                                st.ui.doc.hit_crop_handle(pt, canvas_rc, st.ui.scale),
                                st.ui.doc.crop_rect,
                            ) {
                                st.ui.drag = DragAction::AdjustCrop {
                                    handle: h,
                                    orig,
                                    anchor_img: img_pt,
                                };
                            } else {
                                st.ui.doc.crop_rect = None;
                                st.ui.drag = DragAction::NewCrop { anchor_img: img_pt };
                            }
                            st.ui.sync_cut_confirm_button();
                            capture = true;
                            if cleared_hover {
                                st.request_full_repaint(hwnd);
                            } else {
                                st.request_canvas_repaint(hwnd);
                            }
                        }
                        EditorTool::Annotate(kind) => {
                            st.ui.doc.canvas.begin_draw(img_pt);
                            if !matches!(kind, ToolKind::Text | ToolKind::Step) {
                                st.ui.drag = DragAction::Annotating { anchor_img: img_pt };
                                capture = true;
                            }
                            st.request_full_repaint(hwnd);
                        }
                    }
                }
            }
        }
    }

    if capture {
        SetCapture(hwnd);
    }
    execute_deferred(hwnd, deferred);
    LRESULT(0)
}

/// 缩放或调整粗细。
pub unsafe fn on_wheel(
    cell: &RefCell<EditorWinState>,
    hwnd: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let delta = ((wparam.0 >> 16) as i16) as i32;
    let mut pt = POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    };
    let _ = ScreenToClient(hwnd, &mut pt);
    let anchor = PhysicalPoint::new(pt.x, pt.y);
    if let Ok(mut st) = cell.try_borrow_mut() {
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        if shift && matches!(st.ui.doc.active_tool, Some(EditorTool::Annotate(_))) {
            if st
                .ui
                .doc
                .canvas
                .adjust_thickness(if delta > 0 { 1 } else { -1 })
            {
                if st.ui.hovered.is_some() {
                    st.request_full_repaint(hwnd);
                } else {
                    st.request_canvas_repaint(hwnd);
                }
            }
        } else {
            let steps = (delta.abs() as f32 / 120.0).clamp(0.25, 3.0);
            let factor = if delta > 0 {
                1.12f32.powf(steps)
            } else {
                (1.0 / 1.12f32).powf(steps)
            };
            let canvas_rc = st.ui.layout.canvas_rect;
            let center = if canvas_rc.contains(anchor) {
                anchor
            } else {
                PhysicalPoint::new(
                    canvas_rc.x + canvas_rc.width as i32 / 2,
                    canvas_rc.y + canvas_rc.height as i32 / 2,
                )
            };
            let (iw, ih) = (st.ui.doc.width(), st.ui.doc.height());
            if st
                .ui
                .doc
                .viewport
                .zoom_around_point(factor, center, canvas_rc, iw, ih)
            {
                st.ui.relayout();
                st.request_full_repaint(hwnd);
            }
        }
    }
    LRESULT(0)
}

/// 编辑器快捷键。
pub unsafe fn on_key_down(cell: &RefCell<EditorWinState>, hwnd: HWND, wparam: WPARAM) -> LRESULT {
    let vk = wparam.0 as u16;
    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
    let mut deferred = DeferredAction::None;

    if let Ok(mut st) = cell.try_borrow_mut() {
        let mut dirty = false;
        if vk == VK_RETURN.0 {
            if st.ui.doc.canvas.is_editing_text() {
                st.ui.doc.canvas.commit_text();
                dirty = true;
            } else if st.ui.doc.apply_pending_cut() {
                st.ui.relayout();
                dirty = true;
            }
        } else if vk == VK_ESCAPE.0 {
            if st.ui.doc.canvas.is_editing_text() {
                st.ui.doc.canvas.commit_text();
                dirty = true;
            } else if st.ui.doc.cancel_pending_cut() {
                st.ui.relayout();
                dirty = true;
            } else {
                deferred = DeferredAction::Close;
            }
        } else if ctrl && vk == b'Z' as u16 && shift {
            if st.ui.doc.redo() {
                st.ui.relayout();
                dirty = true;
            }
        } else if ctrl && vk == b'Z' as u16 {
            if st.ui.doc.undo() {
                st.ui.relayout();
                dirty = true;
            }
        } else if ctrl && vk == b'Y' as u16 {
            if st.ui.doc.redo() {
                st.ui.relayout();
                dirty = true;
            }
        } else if ctrl && vk == b'C' as u16 {
            deferred = DeferredAction::Copy(st.ui.doc.export_frame());
        } else if ctrl && vk == b'S' as u16 {
            deferred = DeferredAction::Save(st.ui.doc.export_frame());
        } else if ctrl && vk == b'0' as u16 {
            st.ui.fit_to_canvas();
            st.ui.relayout();
            dirty = true;
        } else if ctrl && vk == b'1' as u16 {
            st.ui.doc.viewport.reset_actual_size();
            st.ui.relayout();
            dirty = true;
        } else if ctrl && (vk == VK_OEM_PLUS.0 || vk == VK_ADD.0) {
            let rc = st.ui.layout.canvas_rect;
            let c = PhysicalPoint::new(rc.x + rc.width as i32 / 2, rc.y + rc.height as i32 / 2);
            let (iw, ih) = (st.ui.doc.width(), st.ui.doc.height());
            if st.ui.doc.viewport.zoom_around_point(1.2, c, rc, iw, ih) {
                st.ui.relayout();
                dirty = true;
            }
        } else if ctrl && (vk == VK_OEM_MINUS.0 || vk == VK_SUBTRACT.0) {
            let rc = st.ui.layout.canvas_rect;
            let c = PhysicalPoint::new(rc.x + rc.width as i32 / 2, rc.y + rc.height as i32 / 2);
            let (iw, ih) = (st.ui.doc.width(), st.ui.doc.height());
            if st
                .ui
                .doc
                .viewport
                .zoom_around_point(1.0 / 1.2, c, rc, iw, ih)
            {
                st.ui.relayout();
                dirty = true;
            }
        }
        if dirty {
            st.request_full_repaint(hwnd);
        }
    }

    execute_deferred(hwnd, deferred);
    LRESULT(0)
}

/// 输入法候选窗跟随文字光标。
pub unsafe fn on_ime_start(
    cell: &RefCell<EditorWinState>,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Ok(st) = cell.try_borrow() {
        if let Some(edit) = &st.ui.doc.canvas.editing_text {
            let (cx, cy) = st.ui.doc.viewport.image_to_client(
                edit.pos.x as f32,
                edit.pos.y as f32 + edit.font_size as f32,
                st.ui.layout.canvas_rect,
                st.ui.doc.width(),
                st.ui.doc.height(),
            );
            let himc = ImmGetContext(hwnd);
            if !himc.is_invalid() {
                let cf = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT {
                        x: cx.round() as i32,
                        y: cy.round() as i32,
                    },
                    ..Default::default()
                };
                let _ = ImmSetCompositionWindow(himc, &cf);
                let _ = ImmReleaseContext(hwnd, himc);
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
