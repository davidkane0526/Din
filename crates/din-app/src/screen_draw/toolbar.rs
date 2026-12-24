//! 悬浮工具条的消息与命令。

use super::canvas::sync_anim_timer;
use super::dock::{
    collapse_dock, expand_dock, hide_floating_dock, on_fade_timer, schedule_dock_fade,
    toggle_orientation, wake_dock_from_fade,
};
use super::{
    current_local_cursor, cursor_pos, enter_cursor_mode, toggle_click_through, update_state,
    window_rect, with_session, TIMER_FADE, TIMER_TIP, TIP_DELAY_MS,
};
use crate::floating_ui::{apply_cursor, mouse_point, track_mouse_leave, CursorKind, WM_MOUSELEAVE};
use din_core::PhysicalPoint;
use din_ui_core::screen_draw::dock::{menu_command, DockCommand, DockPress, DockRightClick};
use din_ui_core::screen_draw::toolbar::ToolbarBtn;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, KillTimer, SetTimer, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE,
    WM_COMMAND, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
};

pub fn handle_toolbar_click(btn: ToolbarBtn) {
    match btn {
        ToolbarBtn::ToggleExpand => {
            if with_session(|st| st.ui.expanded) == Some(true) {
                collapse_dock();
            } else {
                expand_dock();
            }
        }
        ToolbarBtn::ToggleOrientation => toggle_orientation(),
        ToolbarBtn::Collapse => collapse_dock(),
        _ => update_state(|ui| {
            let cursor = current_local_cursor(ui.state.bounds);
            ui.apply_button(btn, cursor);
        }),
    }
}

pub fn run_command(cmd: DockCommand) {
    match cmd {
        DockCommand::EnterCursor => enter_cursor_mode(),
        DockCommand::ToggleClickThrough => toggle_click_through(),
        DockCommand::ToggleOrientation => toggle_orientation(),
        DockCommand::Hide => hide_floating_dock(),
        DockCommand::Press(btn) => handle_toolbar_click(btn),
        DockCommand::PickShape(kind) => update_state(|ui| ui.state.select_shape_kind(kind)),
        DockCommand::Redraw => {
            with_session(|st| st.redraw_all());
            sync_anim_timer();
        }
    }
}

/// 界面快照脚本用：在悬浮画笔图标上弹出右键菜单。
#[cfg(feature = "ui-snapshots")]
pub fn debug_show_dock_menu() -> bool {
    let hwnd = with_session(|st| st.toolbar_hwnd);
    if let Some(h) = hwnd {
        show_dock_menu(h);
    }
    hwnd.is_some()
}

pub fn show_dock_menu(hwnd: HWND) {
    if let Some(entries) = with_session(|st| st.ui.dock_menu()) {
        let _ = crate::tray_menu::show_popup(hwnd, entries);
    }
}

/// 判断当前屏幕光标是否位于悬浮工具坞矩形内部（绘图阶段需避让并立即恢复正常光标）。
pub fn cursor_in_toolbar_rect() -> bool {
    point_in_toolbar_rect(cursor_pos())
}

/// 判断屏幕坐标是否位于悬浮工具坞矩形内部。
pub fn point_in_toolbar_rect(pt: PhysicalPoint) -> bool {
    with_session(|st| st.toolbar_hwnd).is_some_and(|tb| window_rect(tb).contains(pt))
}

/// 滚轮停在工具坞上，换悬停按钮的选项。关了“滚动非活动窗口”时，由画布转过来。
pub fn on_dock_wheel(wparam: WPARAM) {
    let up = (wparam.0 >> 16) as i16 > 0;
    let mut changed = false;
    update_state(|ui| changed = ui.wheel_button(up));
    if changed {
        with_session(|st| {
            if let Some(btn) = st.ui.hovered.filter(|_| st.tooltip.is_visible()) {
                st.show_tip(btn);
            }
        });
    }
}

pub unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            let state =
                with_session(|st| (st.ui.dragging && st.ui.drag_moved, st.ui.hovered.is_some()));
            let kind = match state {
                Some((true, _)) => CursorKind::Move,
                Some((_, true)) => CursorKind::Hand,
                _ => CursorKind::Arrow,
            };
            if apply_cursor(kind) {
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            wake_dock_from_fade(hwnd);
            let pt = mouse_point(lparam);
            let moved_to = with_session(|st| {
                if st.ui.dragging {
                    let pos = st.ui.drag_to(cursor_pos());
                    if pos.is_some() {
                        st.tooltip.hide();
                    }
                    return pos;
                }
                if !st.tracking_bar {
                    track_mouse_leave(hwnd);
                    st.tracking_bar = true;
                }
                if st.ui.hover(pt) {
                    st.redraw_toolbar();
                    // 提示已在显示时，在按钮间移动立即跟随；否则等悬停延迟再弹。
                    st.ui.tip_pending = None;
                    match st.ui.hovered {
                        Some(btn) if st.tooltip.is_visible() => st.show_tip(btn),
                        Some(btn) => {
                            st.ui.tip_pending = Some(btn);
                            let _ = SetTimer(hwnd, TIMER_TIP, TIP_DELAY_MS, None);
                        }
                        None => {
                            let _ = KillTimer(hwnd, TIMER_TIP);
                            st.tooltip.hide();
                        }
                    }
                }
                None
            });
            if let Some((x, y)) = moved_to.flatten() {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if with_session(|st| st.ui.expanded) == Some(false) {
                schedule_dock_fade(hwnd);
            }
            with_session(|st| {
                st.tracking_bar = false;
                st.ui.tip_pending = None;
                let _ = KillTimer(hwnd, TIMER_TIP);
                if st.ui.hovered.take().is_some() {
                    st.redraw_toolbar();
                }
                st.tooltip.hide();
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            on_dock_wheel(wparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let window = window_rect(hwnd);
            let press = with_session(|st| {
                let _ = KillTimer(hwnd, TIMER_TIP);
                st.tooltip.hide();
                st.ui.press(
                    mouse_point(lparam),
                    cursor_pos(),
                    PhysicalPoint::new(window.x, window.y),
                )
            });
            match press {
                Some(DockPress::Drag) => {
                    let _ = SetCapture(hwnd);
                }
                Some(DockPress::Button(btn)) => handle_toolbar_click(btn),
                _ => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was_click = with_session(|st| st.ui.release());
            let _ = ReleaseCapture();
            if was_click == Some(true) {
                handle_toolbar_click(ToolbarBtn::ToggleExpand);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let action = with_session(|st| {
                st.tooltip.hide();
                st.ui.right_click(mouse_point(lparam))
            });
            match action {
                Some(DockRightClick::ShapeMenu) => {
                    if let Some(entries) = with_session(|st| st.ui.shape_menu()) {
                        let _ = crate::tray_menu::show_compact_popup(hwnd, entries);
                    }
                }
                Some(DockRightClick::ColorLayer) => {
                    with_session(|st| st.redraw_all());
                }
                _ => show_dock_menu(hwnd),
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            if let Some(cmd) = menu_command(wparam.0 & 0xFFFF) {
                run_command(cmd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            enter_cursor_mode();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_FADE => {
            on_fade_timer(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_TIP => {
            let _ = KillTimer(hwnd, TIMER_TIP);
            with_session(|st| {
                if let Some(btn) = st.ui.tip_pending.take() {
                    if st.ui.hovered == Some(btn) && !st.ui.dragging {
                        st.show_tip(btn);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
