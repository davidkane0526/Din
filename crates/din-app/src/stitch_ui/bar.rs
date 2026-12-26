//! 控制条的消息。

use super::auto_scroll::AutoScrollTarget;
use super::popup::{
    on_direction_wheel, render_direction_popup, set_popup_open, update_direction_popup_placement,
};
use super::preview::sync_preview_window;
use super::{
    close_active_stitch, export_snapshot, StitchSessionState, ACTIVE_STITCH, ANIM_TICK_MS,
    HOTKEY_ESC_STITCH, TIMER_ANIM, TIMER_CAPTURE,
};
use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, begin_window_drag, mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE,
};
use crate::host::Screen;
use crate::image_editor;
use crate::material_host::active_palette;
use crate::pin;
use din_core::ScreenCapture;
use din_platform::{save_png_with_dialog, write_image_to_clipboard};
use din_stitch::StitchUpdate;
use din_ui_core::stitch::*;
use din_ui_core::window::FloatingWindow;
use std::time::Instant;
use tracing::{error, info, warn};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, KillTimer, SetTimer, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER,
};

pub fn present_stitch_bar(state: &mut StitchSessionState, pos: Option<(i32, i32)>) {
    let view = StitchBarView {
        direction: state.direction,
        total_size: (state.stitcher.total_width(), state.stitcher.total_height()),
        hovered: state.hovered,
        popup_open: state.popup_open,
        scroll_phase: state
            .auto_scroll
            .is_active()
            .then_some(state.scroll_anim_phase),
    };
    let palette = active_palette(state.material.is_translucent());
    let texts = rasterize_bar(&mut state.bgra, &state.layout, &view, &palette);
    let (w, h) = (state.layout.width, state.layout.m.bar_h);
    state
        .material
        .reveal_outline(&mut state.bgra, (w, h), state.layout.m.scale);
    Win32Window(state.bar_hwnd).present(pos, (w, h), &state.bgra, &state.fonts, &texts);
}

pub unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tooltip.hide();
                    if state.popup_open && update_direction_popup_placement(state) {
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 == HOTKEY_ESC_STITCH as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_mouse {
                        track_mouse_leave(hwnd);
                        state.tracking_mouse = true;
                    }
                    let hit = state.layout.hit_button(pt);
                    let next = hit.map(|b| b.kind);
                    state.hovering_grip = state.layout.grip_rect.contains(pt);
                    if next != state.hovered {
                        state.hovered = next;
                        if let Some(btn) = hit {
                            if state.popup_open && btn.kind == StitchBtn::Direction {
                                state.tooltip.hide();
                            } else {
                                let (label, keys) = btn
                                    .kind
                                    .tooltip_parts(state.direction, state.auto_scroll.is_active());
                                state.tooltip.show_for_button_avoiding(
                                    hwnd,
                                    btn.rect,
                                    Some(state.rect),
                                    label,
                                    keys,
                                );
                            }
                        } else {
                            state.tooltip.hide();
                        }
                        present_stitch_bar(state, None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_mouse = false;
                    state.hovering_grip = false;
                    state.tooltip.hide();
                    if state.hovered.take().is_some() {
                        present_stitch_bar(state, None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let kind = ACTIVE_STITCH.with(|slot| {
                slot.borrow().as_ref().map(|s| {
                    if s.hovered.is_some() {
                        CursorKind::Hand
                    } else if s.hovering_grip {
                        CursorKind::Move
                    } else {
                        CursorKind::Arrow
                    }
                })
            });
            if let Some(k) = kind {
                if apply_cursor(k) {
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            on_direction_wheel(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => on_bar_left_down(hwnd, lparam),
        WM_TIMER => on_bar_timer(wparam),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 点击控制条按钮。
pub unsafe fn on_bar_left_down(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let pt = mouse_point(lparam);
    let clicked = ACTIVE_STITCH.with(|slot| {
        let state = slot.borrow();
        let s = state.as_ref()?;
        if s.layout.grip_rect.contains(pt) {
            return Some(Err(()));
        }
        s.layout.hit_button(pt).map(Ok)
    });

    match clicked {
        Some(Err(())) => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tooltip.hide();
                    set_popup_open(state, false);
                    state.dragging_bar = true;
                }
            });
            begin_window_drag(hwnd);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.dragging_bar = false;
                }
            });
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Direction => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    let next_open = !state.popup_open;
                    set_popup_open(state, next_open);
                }
            });
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::AutoScroll => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    set_popup_open(state, false);
                    state.scroll_anim_phase = 0.0;
                    if !state.auto_scroll.is_active() {
                        let target = AutoScrollTarget {
                            rect: state.rect,
                            direction: state.direction,
                            excluded: [
                                state.frame.hwnd().0 as isize,
                                state.bar_hwnd.0 as isize,
                                state.preview_hwnd.0 as isize,
                                state.popup_hwnd.0 as isize,
                                state.tooltip.hwnd().0 as isize,
                            ],
                        };
                        state.auto_scroll.start(target, Instant::now());
                        SetTimer(state.bar_hwnd, TIMER_ANIM, ANIM_TICK_MS, None);
                        // 启动自动滚动后立即隐藏按钮气泡，避免“停止滚动”提示遮挡或侵入选区底部。
                        state.tooltip.hide();
                    } else {
                        state.auto_scroll.stop();
                        let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
                        let (label, keys) = btn
                            .kind
                            .tooltip_parts(state.direction, state.auto_scroll.is_active());
                        state.tooltip.show_for_button_avoiding(
                            hwnd,
                            btn.rect,
                            Some(state.rect),
                            label,
                            keys,
                        );
                    }
                    present_stitch_bar(state, None);
                }
            });
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Annotate => {
            let frame = ACTIVE_STITCH.with(|slot| {
                let slot = slot.borrow();
                let state = slot.as_ref()?;
                let mut frame = state.stitcher.snapshot();
                frame.bounds.x = state.rect.x;
                frame.bounds.y = state.rect.y;
                Some(frame)
            });
            if let Some(frame) = frame {
                close_active_stitch();
                if let Err(err) = image_editor::open_image_editor(frame) {
                    error!("failed to open long screenshot image editor: {err}");
                }
            }
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Pin => {
            if let Some(frame) = export_snapshot() {
                close_active_stitch();
                if let Err(err) = pin::spawn_pin_window(frame) {
                    error!("failed to pin stitched image: {err}");
                }
            }
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Save => {
            if let Some(frame) = export_snapshot() {
                close_active_stitch();
                match save_png_with_dialog(HWND::default(), &frame) {
                    Ok(Some(path)) => info!(?path, "saved stitched PNG"),
                    Ok(None) => {}
                    Err(err) => error!("failed to save stitched PNG: {err}"),
                }
            }
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Copy => {
            if let Some(frame) = export_snapshot() {
                close_active_stitch();
                if let Err(err) = write_image_to_clipboard(&frame) {
                    error!("failed to copy stitched image: {err}");
                }
            }
        }
        Some(Ok(btn)) if btn.kind == StitchBtn::Cancel => close_active_stitch(),
        _ => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    set_popup_open(state, false);
                }
            });
        }
    }
    LRESULT(0)
}

/// 定时抓帧与动画。
pub unsafe fn on_bar_timer(wparam: WPARAM) -> LRESULT {
    let timer_id = wparam.0;
    if timer_id == TIMER_CAPTURE {
        let mut should_close = false;
        ACTIVE_STITCH.with(|slot| {
            if let Some(state) = slot.borrow_mut().as_mut() {
                if state.esc_guard.poll_fallback_pressed() {
                    should_close = true;
                    return;
                }
                // 拖动工具栏期间暂停同步 GDI 抓屏与拼接，避免 80ms 定时抓屏阻塞拖拽消息循环导致掉帧。
                if state.dragging_bar {
                    return;
                }
                match Screen.capture_region(state.rect) {
                    Ok(frame) => {
                        let now = Instant::now();
                        match state.stitcher.add_frame(&frame) {
                            StitchUpdate::Appended { .. } => {
                                state.auto_scroll.note_appended(now);
                                present_stitch_bar(state, None);
                                sync_preview_window(state);
                            }
                            _ if state.auto_scroll.is_idle_timeout(now) => {
                                state.auto_scroll.stop();
                                let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
                                present_stitch_bar(state, None);
                            }
                            _ => {}
                        }
                    }
                    Err(err) => {
                        if !state.capture_err_logged {
                            state.capture_err_logged = true;
                            warn!("long screenshot capture_gdi failed: {err}");
                        }
                    }
                }
            }
        });
        if should_close {
            close_active_stitch();
        }
    } else if timer_id == TIMER_ANIM {
        ACTIVE_STITCH.with(|slot| {
            if let Some(state) = slot.borrow_mut().as_mut() {
                if state.auto_scroll.is_active() {
                    state.scroll_anim_phase = (state.scroll_anim_phase + 0.08) % 1.0;
                    present_stitch_bar(state, None);
                }
            }
        });
    }
    LRESULT(0)
}
