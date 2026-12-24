//! 录屏选项菜单。

use super::present::render_record_popup;
use super::{RecordSessionState, ACTIVE_RECORD};
use crate::floating_ui::{
    apply_cursor, compute_popover_placement, mouse_point, popover_card_width, track_mouse_leave,
    CursorKind, WM_MOUSELEAVE,
};
use din_recorder::RecordFormat;
use din_ui_core::record::layout::{RecordPhase, RecordPopupKind};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR,
};

const KINDS: [RecordPopupKind; 4] = [
    RecordPopupKind::Delay,
    RecordPopupKind::Format,
    RecordPopupKind::Fps,
    RecordPopupKind::Audio,
];

fn picked(state: &RecordSessionState, kind: RecordPopupKind) -> usize {
    match kind {
        RecordPopupKind::Delay => state.delay_idx,
        RecordPopupKind::Format => state.format_idx,
        RecordPopupKind::Fps => state.fps_idx,
        RecordPopupKind::Audio => state.audio_idx,
    }
}

fn pick(state: &mut RecordSessionState, kind: RecordPopupKind, idx: usize) {
    match kind {
        RecordPopupKind::Delay => state.delay_idx = idx,
        RecordPopupKind::Format => {
            state.format_idx = idx;
            if RecordFormat::ALL[idx] == RecordFormat::Gif && state.fps_idx > 1 {
                state.fps_idx = 0; // GIF 默认回落至 15FPS 控体积
            }
        }
        RecordPopupKind::Fps => state.fps_idx = idx,
        RecordPopupKind::Audio => state.audio_idx = idx,
    }
}

fn can_pick(state: &RecordSessionState, kind: RecordPopupKind) -> bool {
    let silent = RecordFormat::ALL[state.format_idx] != RecordFormat::Mp4;
    state.phase == RecordPhase::Idle && !(kind == RecordPopupKind::Audio && silent)
}

/// 滚轮停在带菜单的按钮或展开的菜单上：换一个选项，菜单不收起。
pub fn on_option_wheel(wparam: WPARAM) {
    let delta = ((wparam.0 >> 16) as i16).signum() as i32;
    ACTIVE_RECORD.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(state) = slot.as_mut() else {
            return;
        };
        let under = |k: &RecordPopupKind| state.hovered == Some(k.trigger_button());
        let hovered = KINDS.into_iter().find(under);
        let Some(kind) = state.active_popup.or(hovered) else {
            return;
        };
        let now = picked(state, kind) as i32;
        let next = (now - delta).clamp(0, kind.items().len() as i32 - 1);
        if can_pick(state, kind) && next != now {
            pick(state, kind, next as usize);
            render_active_popup(state);
            state.present_bar(None);
        }
    });
}

pub fn render_active_popup(state: &RecordSessionState) {
    let (Some(kind), Some(placement)) = (state.active_popup, state.popup_placement.as_ref()) else {
        return;
    };
    let selected = picked(state, kind);
    render_record_popup(
        state.popup_hwnd,
        kind,
        placement,
        selected,
        state.popup_hovered,
        &state.fonts,
        state.layout.m.scale,
    );
}

pub fn update_active_popup_placement(state: &mut RecordSessionState) -> bool {
    let Some(kind) = state.active_popup else {
        state.popup_placement = None;
        return false;
    };
    let scale = state.layout.m.scale;
    let card_w = popover_card_width(kind.card_width_base(), kind.title(), kind.items(), scale);
    let anchor = state.layout.button_rect(kind.trigger_button());
    state.popup_placement =
        compute_popover_placement(state.bar_hwnd, anchor, card_w, kind.items().len(), scale);
    state.popup_placement.is_some()
}

pub fn set_active_popup(state: &mut RecordSessionState, next: Option<RecordPopupKind>) {
    if state.active_popup == next {
        return;
    }
    state.active_popup = next;
    state.popup_hovered = None;
    if next.is_some() {
        state.tooltip.hide();
        if update_active_popup_placement(state) {
            render_active_popup(state);
            unsafe {
                let _ = ShowWindow(state.popup_hwnd, SW_SHOWNOACTIVATE);
            }
        }
    } else {
        state.popup_placement = None;
        unsafe {
            let _ = ShowWindow(state.popup_hwnd, SW_HIDE);
        }
    }
    state.sync_hud_exclusions();
    state.present_bar(None);
}

/// 界面快照脚本用：依次展开录制条上的四个选项菜单。
#[cfg(feature = "ui-snapshots")]
pub fn debug_open_popup(nth: usize) {
    ACTIVE_RECORD.with(|slot| {
        if let (Some(state), Some(&kind)) = (slot.borrow_mut().as_mut(), KINDS.get(nth)) {
            set_active_popup(state, Some(kind));
        }
    });
}

pub unsafe extern "system" fn record_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_popup {
                        track_mouse_leave(hwnd);
                        state.tracking_popup = true;
                    }
                    let next = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt));
                    if next != state.popup_hovered {
                        state.popup_hovered = next;
                        render_active_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_popup = false;
                    if state.popup_hovered.take().is_some() {
                        render_active_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = ACTIVE_RECORD.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|s| s.popup_hovered.is_some())
            });
            if apply_cursor(if over {
                CursorKind::Hand
            } else {
                CursorKind::Arrow
            }) {
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            on_option_wheel(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            ACTIVE_RECORD.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    let hit = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt));
                    if let (Some(kind), Some(idx)) = (state.active_popup, hit) {
                        pick(state, kind, idx);
                        set_active_popup(state, None);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn toggle_popup(kind: RecordPopupKind) {
    ACTIVE_RECORD.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            if can_pick(state, kind) {
                let next = if state.active_popup == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
                set_active_popup(state, next);
            }
        }
    });
}
