//! 悬浮工具条的显示、展开、收起与淡出。

use super::canvas::{
    create_canvas_host, destroy_canvas_host, monitor_for_window, sync_anim_timer,
    sync_canvas_click_through,
};
use super::{
    cursor_pos, ensure_classes_registered, ensure_topmost_order, toggle_click_through, window_rect,
    with_session, ScreenDrawSession, ACTIVE_SESSION, CONTROLLER_HWND, FADE_DELAY_MS, FADE_STEP_MS,
    PREFERRED_ORIENTATION, TIMER_FADE, TOOLBAR_CLASS, WM_DOCK_LAYOUT_CHANGED,
};
use crate::floating_ui::FloatingTooltip;
use crate::floating_ui::Win32Window;
use crate::host::Screen;
use crate::material_host::WindowMaterial;
use crate::text::FontSet;
use din_core::ScreenCapture;
use din_platform::SurfaceRole;
use din_ui_core::screen_draw::dock::{virtual_desktop_bounds, DockModel, FadeStep};
use din_ui_core::screen_draw::state::DockOrientation;
use din_ui_core::window::FloatingWindow;
use std::sync::atomic::Ordering;
use std::time::Instant;
use tracing::{error, info};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, KillTimer, PostMessageW, SetTimer, SetWindowPos, HWND_TOPMOST,
    SWP_NOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};

pub fn notify_controller_layout_changed() {
    let raw = CONTROLLER_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        let ctrl = HWND(raw as *mut _);
        unsafe {
            let _ = PostMessageW(ctrl, WM_DOCK_LAYOUT_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn current_dock_orientation_str() -> &'static str {
    PREFERRED_ORIENTATION.with(|o| o.get().as_str())
}

pub fn set_dock_orientation_str(key: &str) {
    let next = DockOrientation::from_str_key(key);
    PREFERRED_ORIENTATION.with(|o| o.set(next));
    apply_orientation(next);
}

pub fn is_dock_visible() -> bool {
    ACTIVE_SESSION.with(|s| s.borrow().is_some())
}

pub fn show_floating_dock() {
    if is_dock_visible() {
        return;
    }
    let monitors = match Screen.monitors() {
        Ok(m) if !m.is_empty() => m,
        _ => return,
    };
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary)
        .unwrap_or(&monitors[0]);
    let scale = monitor.scale_factor();

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    ensure_classes_registered(hinstance.into());

    let Ok(tooltip) = FloatingTooltip::new(scale) else {
        return;
    };

    let rects: Vec<_> = monitors.iter().map(|m| m.bounds).collect();
    let desktop = virtual_desktop_bounds(&rects).unwrap_or(monitor.bounds);
    let ui = DockModel::new(
        desktop,
        monitor.bounds,
        scale,
        PREFERRED_ORIENTATION.with(|o| o.get()),
    );
    let (x, y) = ui.initial_pos();
    let (w, h) = (ui.layout.width, ui.layout.height);
    let toolbar_hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            TOOLBAR_CLASS,
            trw!("Din 屏幕画笔", "Din screen pen"),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            w,
            h,
            None,
            None,
            hinstance,
            None,
        )
    } {
        Ok(h) => h,
        Err(err) => {
            error!("failed to create floating dock: {err}");
            return;
        }
    };
    let _ = Win32Window(toolbar_hwnd).exclude_from_capture();
    let material = WindowMaterial::new_floating(
        toolbar_hwnd,
        SurfaceRole::Menu,
        ui.layout.radius / scale,
        26.0,
        true,
    );
    let mut session = ScreenDrawSession {
        ui,
        canvas: None,
        toolbar_hwnd,
        material,
        // 初始为收起状态（只显示 Din 图标），由 present_toolbar 把玻璃底藏起来。
        glass_shown: true,
        tooltip,
        bar_bgra: Vec::new(),
        bar_texts: Vec::new(),
        bar_fonts: FontSet::new(scale),
        tracking_bar: false,
        started_at: Instant::now(),
    };
    session.material.on_resize(w as u32, h as u32, 96.0 * scale);
    session.present_toolbar(Some((x, y)));

    ACTIVE_SESSION.with(|slot| {
        *slot.borrow_mut() = Some(session);
    });
    schedule_dock_fade(toolbar_hwnd);
    info!("floating screen draw dock shown");
}

pub fn hide_floating_dock() {
    let taken = ACTIVE_SESSION.with(|slot| slot.borrow_mut().take());
    if let Some(mut session) = taken {
        session.material.set_visible(false);
        session.tooltip.hide();
        destroy_canvas_host(session.canvas.take());
        unsafe {
            let _ = DestroyWindow(session.tooltip.hwnd());
            let _ = DestroyWindow(session.toolbar_hwnd);
        }
        info!("floating screen draw dock hidden");
    }
}

pub fn set_dock_visible(visible: bool) {
    if visible {
        show_floating_dock();
    } else {
        hide_floating_dock();
    }
}

pub fn toggle_dock_from_tray() {
    if is_dock_visible() {
        hide_floating_dock();
    } else {
        show_floating_dock();
    }
}

pub fn toggle_from_hotkey() {
    if !is_dock_visible() {
        show_floating_dock();
        expand_dock();
        return;
    }
    if with_session(|st| st.ui.expanded) == Some(true) {
        toggle_click_through();
    } else {
        expand_dock();
    }
}

/// 把工具坞窗口移到新位置并按新布局重绘。
pub fn move_dock(hwnd: HWND, (x, y): (i32, i32)) {
    let Some((w, h)) = with_session(|st| (st.ui.layout.width, st.ui.layout.height)) else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
    }
    with_session(|st| {
        st.present_toolbar(Some((x, y)));
        st.material
            .on_resize(w as u32, h as u32, 96.0 * st.ui.state.scale);
    });
}

pub fn expand_dock() {
    let Some(bar_hwnd) = with_session(|st| st.toolbar_hwnd) else {
        return;
    };
    let dock = window_rect(bar_hwnd);
    let Some((monitor_bounds, desktop, scale)) = monitor_for_window(bar_hwnd) else {
        return;
    };

    // 换显示器不清笔迹；只有虚拟桌面变了（拓扑变化）才重建画布。
    let old_canvas = with_session(|st| {
        st.tooltip.hide();
        if st.ui.enter_monitor(monitor_bounds, desktop, scale) {
            st.canvas.take()
        } else {
            None
        }
    });
    destroy_canvas_host(old_canvas.flatten());

    // 建窗口会同步派发消息，不能在借用会话期间进行。
    let new_canvas = if with_session(|st| st.canvas.is_none()) == Some(true) {
        create_canvas_host(desktop)
    } else {
        None
    };
    let prep = with_session(|st| {
        if new_canvas.is_some() {
            st.canvas = new_canvas;
        }
        let canvas_hwnd = st.canvas.as_ref()?.hwnd;
        let pos = st.ui.expand(dock);
        st.bar_fonts = FontSet::new(scale);
        st.present_canvas();
        st.sync_corner_radius();
        Some((canvas_hwnd, pos))
    });
    if let Some((canvas_hwnd, pos)) = prep.flatten() {
        sync_canvas_click_through(canvas_hwnd, bar_hwnd, false);
        move_dock(bar_hwnd, pos);
        ensure_topmost_order(canvas_hwnd, bar_hwnd);
        unsafe {
            let _ = SetFocus(canvas_hwnd);
        }
        sync_anim_timer();
    }
}

pub fn collapse_dock() {
    let Some(bar_hwnd) = with_session(|st| st.toolbar_hwnd) else {
        return;
    };
    let dock = window_rect(bar_hwnd);
    let prep = with_session(|st| {
        st.tooltip.hide();
        let pos = st.ui.collapse(dock);
        st.sync_corner_radius();
        // 收起时隐藏屏幕上的全部标注（销毁画布窗口），标注内容仍在 `ui.state` 里。
        (st.canvas.take(), pos)
    });
    if let Some((canvas, pos)) = prep {
        destroy_canvas_host(canvas);
        move_dock(bar_hwnd, pos);
        schedule_dock_fade(bar_hwnd);
    }
}

/// 鼠标离开收起图标后，过 [`FADE_DELAY_MS`] 开始变淡。
pub fn schedule_dock_fade(hwnd: HWND) {
    with_session(|st| st.ui.restart_idle());
    unsafe {
        SetTimer(hwnd, TIMER_FADE, FADE_DELAY_MS, None);
    }
}

/// 鼠标回到图标上：立即恢复不透明。
pub fn wake_dock_from_fade(hwnd: HWND) {
    with_session(|st| {
        if st.ui.wake() {
            st.redraw_toolbar();
        }
    });
    unsafe {
        let _ = KillTimer(hwnd, TIMER_FADE);
    }
}

pub fn on_fade_timer(hwnd: HWND) {
    let over = window_rect(hwnd).contains(cursor_pos());
    let step = with_session(|st| {
        let step = st.ui.fade_tick(over);
        if step != (FadeStep::Stop { redraw: false }) {
            st.redraw_toolbar();
        }
        step
    });
    unsafe {
        match step {
            Some(FadeStep::Fade {
                done: false,
                started,
            }) => {
                if started {
                    SetTimer(hwnd, TIMER_FADE, FADE_STEP_MS, None);
                }
            }
            _ => {
                let _ = KillTimer(hwnd, TIMER_FADE);
            }
        }
    }
}

pub fn toggle_orientation() {
    let next = PREFERRED_ORIENTATION.with(|o| {
        let toggled = o.get().toggle();
        o.set(toggled);
        toggled
    });
    apply_orientation(next);
    notify_controller_layout_changed();
}

pub fn apply_orientation(next: DockOrientation) {
    let prep = with_session(|st| {
        if st.ui.orientation == next {
            return None;
        }
        st.tooltip.hide();
        let pos = st.ui.set_orientation(next, window_rect(st.toolbar_hwnd));
        st.sync_corner_radius();
        if pos.is_none() {
            st.present_toolbar(None);
        }
        Some((st.toolbar_hwnd, st.canvas.as_ref().map(|c| c.hwnd), pos?))
    });
    if let Some((bar_hwnd, canvas_hwnd, pos)) = prep.flatten() {
        move_dock(bar_hwnd, pos);
        if let Some(ch) = canvas_hwnd {
            ensure_topmost_order(ch, bar_hwnd);
        }
    }
}
