//! 录屏控制条的消息与点击。

use super::popup::{
    on_option_wheel, render_active_popup, set_active_popup, toggle_popup,
    update_active_popup_placement,
};
use super::{
    begin_recording_now, close_active_record, record_rect_center, save_record_prefs, ACTIVE_RECORD,
    HOTKEY_ESC_RECORD, TIMER_ESC_FALLBACK, TIMER_HUD, TIMER_TICK,
};
use crate::floating_ui::{
    apply_cursor, begin_window_drag, mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE,
};
use crate::theme::{ACCENT, DANGER};
use din_core::{tr, PhysicalPoint};
use din_recorder::{AudioSource, RecordFormat, RecordSession};
use din_ui_core::record::layout::{RecordBtn, RecordPhase, RecordPopupKind, DELAY_PRESETS};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, KillTimer, SetTimer, WM_DESTROY, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER,
};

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
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tooltip.hide();
                    if state.active_popup.is_some() && update_active_popup_placement(state) {
                        render_active_popup(state);
                    }
                    state.sync_hud_exclusions();
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 == HOTKEY_ESC_RECORD as usize => {
            close_active_record();
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_active_record();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_bar {
                        track_mouse_leave(hwnd);
                        state.tracking_bar = true;
                    }
                    let hit = state.layout.hit_button(pt);
                    let next = hit.map(|b| b.kind);
                    state.hovering_grip = state.layout.grip_rect.contains(pt);
                    if next != state.hovered {
                        state.hovered = next;
                        if let Some(btn) = hit {
                            let popup_matches = state
                                .active_popup
                                .is_some_and(|k| k.trigger_button() == btn.kind);
                            if popup_matches {
                                state.tooltip.hide();
                            } else {
                                let (label, keys) = btn.kind.tooltip_parts(
                                    state.phase,
                                    RecordFormat::ALL[state.format_idx],
                                    AudioSource::ALL[state.audio_idx],
                                    state.show_input_hud,
                                );
                                state.tooltip.show_for_button(hwnd, btn.rect, label, keys);
                            }
                        } else {
                            state.tooltip.hide();
                        }
                        state.present_bar(None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_bar = false;
                    state.hovering_grip = false;
                    state.tooltip.hide();
                    if state.hovered.take().is_some() {
                        state.present_bar(None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let kind = ACTIVE_RECORD.with(|slot| {
                slot.borrow().as_ref().map(|s| {
                    let clickable = match s.hovered {
                        Some(RecordBtn::TimerDelay | RecordBtn::Format | RecordBtn::Fps) => {
                            s.phase == RecordPhase::Idle
                        }
                        Some(RecordBtn::Audio) => {
                            s.phase == RecordPhase::Idle
                                && RecordFormat::ALL[s.format_idx] == RecordFormat::Mp4
                        }
                        Some(RecordBtn::KeyMouseHud) => true,
                        Some(RecordBtn::PauseToggle) => {
                            matches!(s.phase, RecordPhase::Recording | RecordPhase::Paused)
                        }
                        Some(RecordBtn::RecordToggle | RecordBtn::Cancel) => true,
                        None => false,
                    };
                    if clickable {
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
            on_option_wheel(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            handle_bar_click(hwnd, mouse_point(lparam));
            LRESULT(0)
        }
        WM_TIMER => {
            handle_bar_timer(wparam.0);
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn handle_bar_click(hwnd: HWND, pt: din_core::PhysicalPoint) {
    let clicked = ACTIVE_RECORD.with(|slot| {
        let state = slot.borrow();
        let s = state.as_ref()?;
        if s.layout.grip_rect.contains(pt) {
            return Some(Err(()));
        }
        s.layout.hit_button(pt).map(|b| Ok(b.kind))
    });

    match clicked {
        Some(Err(())) => {
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tooltip.hide();
                    set_active_popup(state, None);
                }
            });
            begin_window_drag(hwnd);
        }
        Some(Ok(RecordBtn::TimerDelay)) => toggle_popup(RecordPopupKind::Delay),
        Some(Ok(RecordBtn::Format)) => toggle_popup(RecordPopupKind::Format),
        Some(Ok(RecordBtn::Fps)) => toggle_popup(RecordPopupKind::Fps),
        Some(Ok(RecordBtn::Audio)) => toggle_popup(RecordPopupKind::Audio),
        Some(Ok(RecordBtn::KeyMouseHud)) => {
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.show_input_hud = !state.show_input_hud;
                    state.hud_shared.set_enabled(state.show_input_hud);
                    if !state.show_input_hud {
                        if let Some(overlay) = state.hud_overlay.as_mut() {
                            overlay.hide();
                        }
                    }
                    if let Some(btn) = state
                        .layout
                        .buttons
                        .iter()
                        .find(|b| b.kind == RecordBtn::KeyMouseHud)
                    {
                        let (label, keys) = RecordBtn::KeyMouseHud.tooltip_parts(
                            state.phase,
                            RecordFormat::ALL[state.format_idx],
                            AudioSource::ALL[state.audio_idx],
                            state.show_input_hud,
                        );
                        state.tooltip.show_for_button(hwnd, btn.rect, label, keys);
                    }
                    state.present_bar(None);
                }
            });
        }
        Some(Ok(RecordBtn::RecordToggle)) => {
            let mut stopping_worker: Option<RecordSession> = None;
            let mut pending_countdown: Option<(u32, PhysicalPoint)> = None;
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    set_active_popup(state, None);
                    match state.phase {
                        RecordPhase::Idle => {
                            save_record_prefs(state);
                            let delay = DELAY_PRESETS[state.delay_idx];
                            if delay == 0 {
                                begin_recording_now(state);
                            } else {
                                state.phase = RecordPhase::Countdown(delay);
                                // 窗口创建放到 RefCell 借用之外，避免同步消息重入状态。
                                pending_countdown = Some((delay, record_rect_center(state)));
                                unsafe {
                                    SetTimer(state.bar_hwnd, TIMER_TICK, 1000, None);
                                }
                                state.present_bar(None);
                            }
                        }
                        RecordPhase::Countdown(_) => {
                            unsafe {
                                let _ = KillTimer(state.bar_hwnd, TIMER_TICK);
                            }
                            state.phase = RecordPhase::Idle;
                            state.present_bar(None);
                        }
                        RecordPhase::Recording | RecordPhase::Paused => {
                            stopping_worker = state.worker.take();
                        }
                    }
                }
            });
            if let Some((remaining, center)) = pending_countdown {
                crate::countdown::show(remaining, center);
            }
            if let Some(worker) = stopping_worker {
                // 立刻关闭录屏框与工具栏，后台线程无阻塞封装落盘并通过 WM_RECORD_FINISHED 弹完成卡片。
                close_active_record();
                crate::toast::show_pill_toast_ms(tr!("正在保存…", "Saving…").into(), 15_000);
                worker.stop_and_save();
            }
        }
        Some(Ok(RecordBtn::PauseToggle)) => {
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    match state.phase {
                        RecordPhase::Recording => {
                            state.phase = RecordPhase::Paused;
                            if let Some(w) = &state.worker {
                                w.set_paused(true);
                            }
                            state.frame.set_color(ACCENT);
                            state.present_bar(None);
                        }
                        RecordPhase::Paused => {
                            state.phase = RecordPhase::Recording;
                            if let Some(w) = &state.worker {
                                w.set_paused(false);
                            }
                            state.frame.set_color(DANGER);
                            state.present_bar(None);
                        }
                        _ => {}
                    }
                }
            });
        }
        Some(Ok(RecordBtn::Cancel)) => close_active_record(),
        None => {}
    }
}

pub fn handle_bar_timer(timer_id: usize) {
    let mut should_close = false;
    let mut pending_countdown: Option<(u32, PhysicalPoint)> = None;
    let mut hide_countdown = false;
    ACTIVE_RECORD.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            if timer_id == TIMER_ESC_FALLBACK {
                if state.esc_guard.poll_fallback_pressed() {
                    should_close = true;
                }
            } else if timer_id == TIMER_HUD {
                if let Some(overlay) = state.hud_overlay.as_mut() {
                    if state.show_input_hud {
                        let now = Instant::now();
                        let snap = state.hud_shared.snapshot(now);
                        overlay.sync(&snap, &state.hud_glyphs, now);
                    } else {
                        overlay.hide();
                    }
                }
            } else if timer_id == TIMER_TICK {
                match state.phase {
                    RecordPhase::Countdown(sec) if sec > 1 => {
                        state.phase = RecordPhase::Countdown(sec - 1);
                        pending_countdown = Some((sec - 1, record_rect_center(state)));
                        state.present_bar(None);
                    }
                    RecordPhase::Countdown(_) => {
                        hide_countdown = true;
                        unsafe {
                            let _ = KillTimer(state.bar_hwnd, TIMER_TICK);
                        }
                        begin_recording_now(state);
                    }
                    RecordPhase::Recording => {
                        state.elapsed_secs += 1;
                        state.present_bar(None);
                    }
                    _ => {}
                }
            }
        }
    });
    if hide_countdown {
        crate::countdown::hide();
    } else if let Some((remaining, center)) = pending_countdown {
        crate::countdown::show(remaining, center);
    }
    if should_close {
        close_active_record();
    }
}
