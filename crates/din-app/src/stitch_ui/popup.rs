//! 方向选择菜单。

use super::bar::present_stitch_bar;
use super::{close_active_stitch, StitchSessionState, ACTIVE_STITCH, TIMER_ANIM};
use crate::floating_ui::{
    apply_cursor, compute_popover_placement, mouse_point, popover_card_width,
    render_popover_menu_layered, track_mouse_leave, CursorKind, PopoverMenuSpec, WM_MOUSELEAVE,
};
use crate::host::Screen;
use din_core::ScreenCapture;
use din_core::{tr, PhysicalRect};
use din_stitch::{ScrollStitcher, StitchDirection};
use din_ui_core::stitch::*;
use tracing::info;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetSystemMetrics, GetWindowRect, KillTimer, SetWindowPos, ShowWindow,
    HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR,
};

pub fn direction_index(direction: StitchDirection) -> usize {
    match direction {
        StitchDirection::Vertical => 0,
        StitchDirection::Horizontal => 1,
    }
}

pub fn render_direction_popup(state: &StitchSessionState) {
    let Some(placement) = state.popup_placement.as_ref() else {
        return;
    };
    let spec = PopoverMenuSpec {
        title: tr!("拼接方向", "Direction"),
        items: &DIRECTION_MENU_ITEMS,
        selected: direction_index(state.direction),
        hovered: state.popup_hovered,
    };
    render_popover_menu_layered(
        state.popup_hwnd,
        placement,
        &spec,
        &state.fonts,
        state.layout.m.scale,
    );
}

pub fn update_direction_popup_placement(state: &mut StitchSessionState) -> bool {
    if !state.popup_open {
        state.popup_placement = None;
        return false;
    }
    let scale = state.layout.m.scale;
    let card_w = popover_card_width(
        DIRECTION_POPUP_WIDTH_BASE,
        tr!("拼接方向", "Direction"),
        &DIRECTION_MENU_ITEMS,
        scale,
    );
    state.popup_placement = compute_popover_placement(
        state.bar_hwnd,
        state.layout.dir_pill_rect,
        card_w,
        DIRECTION_MENU_ITEMS.len(),
        scale,
    );
    state.popup_placement.is_some()
}

/// 界面快照脚本用：展开长截图条上的方向菜单。
#[cfg(feature = "ui-snapshots")]
pub fn debug_open_popup() {
    ACTIVE_STITCH.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            set_popup_open(state, true);
        }
    });
}

pub fn set_popup_open(state: &mut StitchSessionState, open: bool) {
    if state.popup_open == open {
        return;
    }
    state.popup_open = open;
    state.popup_hovered = None;
    if open {
        state.tooltip.hide();
        if update_direction_popup_placement(state) {
            render_direction_popup(state);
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
    present_stitch_bar(state, None);
}

pub fn switch_stitch_direction(state: &mut StitchSessionState, new_dir: StitchDirection) {
    set_popup_open(state, false);
    if new_dir == state.direction {
        return;
    }

    if state.auto_scroll.is_active() {
        state.auto_scroll.stop();
        unsafe {
            let _ = KillTimer(state.bar_hwnd, TIMER_ANIM);
        }
    }
    state.scroll_anim_phase = 0.0;
    state.direction = new_dir;

    if let Ok(fresh) = Screen.capture_region(state.rect) {
        state.stitcher = ScrollStitcher::with_direction(&fresh, new_dir);
    }

    let mut bar_rc = RECT::default();
    let bar_rect = unsafe {
        if GetWindowRect(state.bar_hwnd, &mut bar_rc).is_ok() {
            PhysicalRect::new(
                bar_rc.left,
                bar_rc.top,
                (bar_rc.right - bar_rc.left).max(1) as u32,
                (bar_rc.bottom - bar_rc.top).max(1) as u32,
            )
        } else {
            PhysicalRect::new(
                state.rect.x,
                state.rect.bottom(),
                state.layout.width as u32,
                state.layout.m.bar_h as u32,
            )
        }
    };
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    state.preview = PreviewMetrics::compute(
        state.rect,
        new_dir,
        state.layout.m.scale,
        bar_rect,
        screen_w,
        screen_h,
    );
    let min_bytes = state.preview.max_buffer_bytes();
    if state.preview_bgra.len() < min_bytes {
        state.preview_bgra.resize(min_bytes, 0);
    }

    unsafe {
        let _ = SetWindowPos(
            state.preview_hwnd,
            HWND_TOPMOST,
            state.preview.x,
            state.preview.y,
            state.preview.width,
            state.preview.height,
            SWP_NOACTIVATE,
        );
        let _ = InvalidateRect(state.preview_hwnd, None, false);
    }
    present_stitch_bar(state, None);
    info!(
        direction = new_dir.label(),
        "switched long screenshot direction"
    );
}

/// 滚轮停在方向按钮或展开的菜单上：往上滚竖着拼，往下滚横着拼。
/// 换方向会从头拼起，已经拼了几屏时只认点击，免得滚一下就丢了。
pub fn on_direction_wheel(wparam: WPARAM) {
    let down = ((wparam.0 >> 16) as i16) < 0;
    ACTIVE_STITCH.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            let open = state.popup_open;
            let over = open || state.hovered == Some(StitchBtn::Direction);
            let next = DIRECTION_OPTIONS[down as usize];
            if over && next != state.direction && state.stitcher.stitched_frames() <= 1 {
                switch_stitch_direction(state, next);
                set_popup_open(state, open);
            }
        }
    });
}

pub unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
            close_active_stitch();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if !state.tracking_popup {
                        track_mouse_leave(hwnd);
                        state.tracking_popup = true;
                    }
                    let next = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt));
                    if next != state.popup_hovered {
                        state.popup_hovered = next;
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    state.tracking_popup = false;
                    if state.popup_hovered.take().is_some() {
                        render_direction_popup(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = ACTIVE_STITCH.with(|slot| {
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
            on_direction_wheel(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    if let Some(idx) = state.popup_placement.as_ref().and_then(|p| p.hit_item(pt)) {
                        if let Some(&dir) = DIRECTION_OPTIONS.get(idx) {
                            switch_stitch_direction(state, dir);
                        }
                    } else {
                        set_popup_open(state, false);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
