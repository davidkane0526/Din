//! Epic Pen 风格桌面悬浮画笔图标与竖向展开工具坞宿主模块。

mod canvas;
mod cursor;
mod dock;
mod toolbar;

use self::canvas::{canvas_wnd_proc, sync_anim_timer, sync_canvas_click_through, CanvasHost};
pub use self::dock::{
    current_dock_orientation_str, hide_floating_dock, is_dock_visible, set_dock_orientation_str,
    set_dock_visible, show_floating_dock, toggle_dock_from_tray, toggle_from_hotkey,
};
#[cfg(feature = "ui-snapshots")]
pub use self::toolbar::debug_show_dock_menu;
use self::toolbar::toolbar_wnd_proc;
use crate::floating_ui::FloatingTooltip;
use crate::floating_ui::Win32Window;
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::{FontSet, TextRun};
use din_core::{PhysicalPoint, PhysicalRect};
use din_ui_core::screen_draw::dock::DockModel;
use din_ui_core::screen_draw::render::{composite_dynamic_frame, render_static_layer};
use din_ui_core::screen_draw::state::DockOrientation;
use din_ui_core::screen_draw::toolbar::ToolbarBtn;
use din_ui_core::window::FloatingWindow;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, RegisterClassW, SetWindowPos, UpdateLayeredWindow, CS_HREDRAW,
    CS_VREDRAW, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, ULW_ALPHA, WM_USER,
    WNDCLASSW,
};

pub const WM_DOCK_LAYOUT_CHANGED: u32 = WM_USER + 143;
/// 描边算完了。
const WM_TRACE_READY: u32 = WM_USER + 145;
const CANVAS_CLASS: PCWSTR = w!("Din.ScreenDrawCanvasWindow");
const TOOLBAR_CLASS: PCWSTR = w!("Din.ScreenDrawToolbarWindow");
static REGISTER_CLASSES: Once = Once::new();
static CONTROLLER_HWND: AtomicIsize = AtomicIsize::new(0);
const TIMER_ANIM: usize = 0x5201;

/// 工具栏提示气泡的悬停延迟（与 Windows 原生工具提示接近）。
const TIMER_TIP: usize = 0x5202;

/// 悬浮图标闲置变淡：鼠标移开后先等一会儿，再用短动画淡到半透明。
const TIMER_FADE: usize = 0x5203;
const FADE_DELAY_MS: u32 = 1_500;
const FADE_STEP_MS: u32 = 16;
const TIP_DELAY_MS: u32 = 420;
const ANIM_INTERVAL_MS: u32 = 16;

/// 工具坞窗口与画布窗口；状态与交互规则都在 [`DockModel`] 里。
struct ScreenDrawSession {
    ui: DockModel,
    canvas: Option<CanvasHost>,
    toolbar_hwnd: HWND,
    material: WindowMaterial,
    /// 伴生毛玻璃当前是否显示：收起成 Din 图标时整个窗口就是图标本身，不需要背后的玻璃底。
    glass_shown: bool,
    tooltip: FloatingTooltip,
    bar_bgra: Vec<u8>,
    bar_texts: Vec<TextRun>,
    bar_fonts: FontSet,
    tracking_bar: bool,
    started_at: Instant,
}

impl ScreenDrawSession {
    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn present_canvas(&mut self) {
        let Some(canvas) = self.canvas.as_mut() else {
            return;
        };
        if self.ui.state.static_dirty {
            render_static_layer(&self.ui.state, &mut canvas.static_bgra);
            self.ui.state.static_dirty = false;
        }
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        let caret = self.ui.begin_frame(now_ms);
        let dst =
            unsafe { std::slice::from_raw_parts_mut(canvas.layer.bits, canvas.layer.byte_len) };
        composite_dynamic_frame(&self.ui.state, &canvas.static_bgra, dst, now_ms, caret);
        crate::ui_snapshot::dump(
            canvas.hwnd,
            self.ui.state.bounds.width as i32,
            self.ui.state.bounds.height as i32,
            dst,
            true,
        );

        let pt_dst = POINT {
            x: self.ui.state.bounds.x,
            y: self.ui.state.bounds.y,
        };
        let sz = SIZE {
            cx: self.ui.state.bounds.width as i32,
            cy: self.ui.state.bounds.height as i32,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                canvas.hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                canvas.layer.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// 弹出按钮提示：竖向工具坞与收起图标贴在按钮侧边，横向工具栏弹在上下方。
    fn show_tip(&mut self, btn: ToolbarBtn) {
        let Some(rect) = self.ui.layout.rect_of(btn) else {
            return;
        };
        let (label, keys) = self.ui.tooltip(btn);
        if self.ui.tooltip_beside() {
            self.tooltip
                .show_beside_button(self.toolbar_hwnd, rect, label, keys);
        } else {
            self.tooltip
                .show_for_button(self.toolbar_hwnd, rect, label, keys);
        }
    }

    fn redraw_all(&mut self) {
        self.present_canvas();
        self.redraw_toolbar();
    }

    fn redraw_toolbar(&mut self) {
        self.present_toolbar(None);
    }

    fn present_toolbar(&mut self, pos: Option<(i32, i32)>) {
        if self.glass_shown != self.ui.expanded {
            self.material.set_visible(self.ui.expanded);
            self.glass_shown = self.ui.expanded;
        }
        let palette = active_palette(self.material.is_translucent());
        self.ui
            .render_toolbar(&palette, &mut self.bar_bgra, &mut self.bar_texts);
        let size = (self.ui.layout.width, self.ui.layout.height);
        // 收起时只有一个图标，背后没有玻璃。
        if self.ui.expanded {
            self.material
                .reveal_outline(&mut self.bar_bgra, size, self.ui.state.scale);
        }
        Win32Window(self.toolbar_hwnd).present(
            pos,
            size,
            &self.bar_bgra,
            &self.bar_fonts,
            &self.bar_texts,
        );
    }

    fn sync_corner_radius(&mut self) {
        self.material
            .set_corner_radius_dip(self.ui.layout.radius / self.ui.state.scale);
    }
}

thread_local! {
    static ACTIVE_SESSION: RefCell<Option<ScreenDrawSession>> = const { RefCell::new(None) };
    static PREFERRED_ORIENTATION: Cell<DockOrientation> = const { Cell::new(DockOrientation::Vertical) };
}

/// 访问当前会话；工具坞没有显示时返回 `None`。
fn with_session<R>(f: impl FnOnce(&mut ScreenDrawSession) -> R) -> Option<R> {
    ACTIVE_SESSION.with(|slot| slot.borrow_mut().as_mut().map(f))
}

fn window_rect(hwnd: HWND) -> PhysicalRect {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rc);
    }
    PhysicalRect::new(
        rc.left,
        rc.top,
        (rc.right - rc.left).max(0) as u32,
        (rc.bottom - rc.top).max(0) as u32,
    )
}

fn cursor_pos() -> PhysicalPoint {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    PhysicalPoint::new(pt.x, pt.y)
}

pub fn set_controller_hwnd(hwnd: HWND) {
    CONTROLLER_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
}

/// 若悬浮画笔工具坞当前已显示，则同步最新全局材质与深浅主题配置并重绘。
pub fn refresh_material_if_open() {
    ACTIVE_SESSION.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.material.refresh();
                // refresh 会按初始可见重新挂载玻璃，交给 present_toolbar 按展开状态重新同步。
                st.glass_shown = true;
                st.tooltip.refresh_material();
                st.present_toolbar(None);
            }
        }
    });
}

fn ensure_classes_registered(hinstance: windows::Win32::Foundation::HINSTANCE) {
    REGISTER_CLASSES.call_once(|| {
        let canvas_wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(canvas_wnd_proc),
            hInstance: hinstance,
            lpszClassName: CANVAS_CLASS,
            ..Default::default()
        };
        let bar_wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(toolbar_wnd_proc),
            hInstance: hinstance,
            lpszClassName: TOOLBAR_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&canvas_wc);
            RegisterClassW(&bar_wc);
        }
    });
}

/// 切到光标（鼠标穿透）：墨迹留在屏幕上，工具栏保持展开，可直接操作桌面。
/// 已经是光标时不做任何事（与 Epic Pen 的光标按钮一致，不会来回切换）。
fn enter_cursor_mode() {
    if with_session(|st| st.canvas.is_some() && !st.ui.state.click_through) == Some(true) {
        toggle_click_through();
    }
}

pub fn toggle_click_through() {
    if with_session(|st| st.canvas.is_some()) == Some(true) {
        update_state(|ui| ui.state.toggle_click_through());
    }
}

/// 修改画笔状态后重绘两个窗口，并同步鼠标穿透与动画定时器。
fn update_state(change: impl FnOnce(&mut DockModel)) {
    let sync = with_session(|st| {
        let was_through = st.ui.state.click_through;
        change(&mut st.ui);
        st.redraw_all();
        let through = st.ui.state.click_through;
        let canvas_hwnd = st.canvas.as_ref()?.hwnd;
        Some((
            canvas_hwnd,
            st.toolbar_hwnd,
            through,
            through != was_through,
        ))
    });
    if let Some((canvas_hwnd, toolbar_hwnd, through, changed)) = sync.flatten() {
        if changed {
            sync_canvas_click_through(canvas_hwnd, toolbar_hwnd, through);
        } else {
            ensure_topmost_order(canvas_hwnd, toolbar_hwnd);
        }
        sync_anim_timer();
    }
}

fn ensure_topmost_order(canvas_hwnd: HWND, toolbar_hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            canvas_hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetWindowPos(
            toolbar_hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn current_local_cursor(bounds: PhysicalRect) -> PhysicalPoint {
    let pt = cursor_pos();
    PhysicalPoint::new(pt.x - bounds.x, pt.y - bounds.y)
}

#[inline]
fn is_key_down(vk: i32) -> bool {
    unsafe { (GetKeyState(vk) as u16 & 0x8000) != 0 }
}
