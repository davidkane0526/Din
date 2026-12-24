//! Epic Pen 风格桌面悬浮画笔图标与竖向展开工具坞宿主模块。

use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;
use std::time::Instant;

use crate::host::Screen;
use din_core::ScreenCapture;
use din_core::{PhysicalPoint, PhysicalRect};
use din_platform::SurfaceRole;
use tracing::{error, info};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, GetDC,
    ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongW, GetWindowRect,
    KillTimer, LoadCursorW, PostMessageW, RegisterClassW, SetCursor, SetTimer, SetWindowLongW,
    SetWindowPos, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTTRANSPARENT,
    HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_IBEAM, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, ULW_ALPHA, WM_CHAR, WM_COMMAND, WM_ERASEBKGND, WM_IME_STARTCOMPOSITION, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

use crate::floating_ui::Win32Window;
use crate::floating_ui::{
    apply_cursor, mouse_point, track_mouse_leave, CursorKind, FloatingTooltip, WM_MOUSELEAVE,
};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::{FontSet, TextRun};
use din_ui_core::window::FloatingWindow;

use din_ui_core::screen_draw::dock::{
    menu_command, DockCommand, DockModel, DockPress, DockRightClick, FadeStep,
};
use din_ui_core::screen_draw::render::{composite_dynamic_frame, render_static_layer};
use din_ui_core::screen_draw::state::{DockOrientation, DrawTool};
use din_ui_core::screen_draw::toolbar::ToolbarBtn;

pub const WM_DOCK_LAYOUT_CHANGED: u32 = WM_USER + 143;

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

struct CanvasLayerBuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    prev_bmp: HGDIOBJ,
    bits: *mut u8,
    byte_len: usize,
}

impl CanvasLayerBuffer {
    fn new(width: i32, height: i32) -> Option<Self> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let screen_dc = GetDC(None);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let _ = ReleaseDC(None, screen_dc);
            if mem_dc.is_invalid() {
                return None;
            }
            let mut bits = null_mut();
            let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(mem_dc);
                return None;
            }
            let prev_bmp = SelectObject(mem_dc, bitmap);
            Some(Self {
                mem_dc,
                bitmap,
                prev_bmp,
                bits: bits as *mut u8,
                byte_len: width as usize * height as usize * 4,
            })
        }
    }
}

impl Drop for CanvasLayerBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.prev_bmp);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

struct CanvasHost {
    hwnd: HWND,
    layer: CanvasLayerBuffer,
    static_bgra: Vec<u8>,
    timer_running: bool,
}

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
        Win32Window(self.toolbar_hwnd).present(
            pos,
            (self.ui.layout.width, self.ui.layout.height),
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

fn notify_controller_layout_changed() {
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

    let ui = DockModel::new(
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

fn create_canvas_host(bounds: PhysicalRect) -> Option<CanvasHost> {
    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return None;
    };
    ensure_classes_registered(hinstance.into());
    let layer = CanvasLayerBuffer::new(bounds.width as i32, bounds.height as i32)?;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CANVAS_CLASS,
            trw!("Din 屏幕画笔画布", "Din screen pen canvas"),
            WS_POPUP | WS_VISIBLE,
            bounds.x,
            bounds.y,
            bounds.width as i32,
            bounds.height as i32,
            None,
            None,
            hinstance,
            None,
        )
    }
    .ok()?;
    let byte_len = bounds.width as usize * bounds.height as usize * 4;
    Some(CanvasHost {
        hwnd,
        layer,
        static_bgra: vec![0u8; byte_len],
        timer_running: false,
    })
}

fn destroy_canvas_host(canvas: Option<CanvasHost>) {
    if let Some(ch) = canvas {
        unsafe {
            if ch.timer_running {
                let _ = KillTimer(ch.hwnd, TIMER_ANIM);
            }
            let _ = DestroyWindow(ch.hwnd);
        }
    }
}

fn monitor_for_window(hwnd: HWND) -> Option<(PhysicalRect, f32)> {
    let monitors = Screen.monitors().ok()?;
    if monitors.is_empty() {
        return None;
    }
    let mut rc = RECT::default();
    let center = if unsafe { GetWindowRect(hwnd, &mut rc).is_ok() } {
        PhysicalPoint::new((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2)
    } else {
        PhysicalPoint::new(0, 0)
    };
    let mon = monitors
        .iter()
        .find(|m| m.bounds.contains(center))
        .unwrap_or(&monitors[0]);
    Some((mon.bounds, mon.scale_factor()))
}

/// 把工具坞窗口移到新位置并按新布局重绘。
fn move_dock(hwnd: HWND, (x, y): (i32, i32)) {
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

fn expand_dock() {
    let Some(bar_hwnd) = with_session(|st| st.toolbar_hwnd) else {
        return;
    };
    let dock = window_rect(bar_hwnd);
    let Some((bounds, scale)) = monitor_for_window(bar_hwnd) else {
        return;
    };

    let old_canvas = with_session(|st| {
        st.tooltip.hide();
        if st.ui.enter_monitor(bounds, scale) {
            st.canvas.take()
        } else {
            None
        }
    });
    destroy_canvas_host(old_canvas.flatten());

    // 建窗口会同步派发消息，不能在借用会话期间进行。
    let new_canvas = if with_session(|st| st.canvas.is_none()) == Some(true) {
        create_canvas_host(bounds)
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

fn collapse_dock() {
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
fn schedule_dock_fade(hwnd: HWND) {
    with_session(|st| st.ui.restart_idle());
    unsafe {
        SetTimer(hwnd, TIMER_FADE, FADE_DELAY_MS, None);
    }
}

/// 鼠标回到图标上：立即恢复不透明。
fn wake_dock_from_fade(hwnd: HWND) {
    with_session(|st| {
        if st.ui.wake() {
            st.redraw_toolbar();
        }
    });
    unsafe {
        let _ = KillTimer(hwnd, TIMER_FADE);
    }
}

fn on_fade_timer(hwnd: HWND) {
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

fn toggle_orientation() {
    let next = PREFERRED_ORIENTATION.with(|o| {
        let toggled = o.get().toggle();
        o.set(toggled);
        toggled
    });
    apply_orientation(next);
    notify_controller_layout_changed();
}

fn apply_orientation(next: DockOrientation) {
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

fn sync_canvas_click_through(canvas_hwnd: HWND, toolbar_hwnd: HWND, click_through: bool) {
    unsafe {
        let ex = GetWindowLongW(canvas_hwnd, GWL_EXSTYLE) as u32;
        let next = if click_through {
            ex | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0
        } else {
            ex & !(WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0)
        };
        if next != ex {
            SetWindowLongW(canvas_hwnd, GWL_EXSTYLE, next as i32);
            let _ = SetWindowPos(
                canvas_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    ensure_topmost_order(canvas_hwnd, toolbar_hwnd);
    if !click_through {
        unsafe {
            let _ = SetFocus(canvas_hwnd);
        }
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

fn sync_anim_timer() {
    let action = with_session(|st| {
        let need = st.ui.needs_animation();
        let canvas = st.canvas.as_mut()?;
        if need == canvas.timer_running {
            return None;
        }
        canvas.timer_running = need;
        Some((canvas.hwnd, need))
    });
    if let Some((hwnd, start)) = action.flatten() {
        unsafe {
            if start {
                let _ = SetTimer(hwnd, TIMER_ANIM, ANIM_INTERVAL_MS, None);
            } else {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
        }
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

fn handle_toolbar_click(btn: ToolbarBtn) {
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

fn run_command(cmd: DockCommand) {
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
pub fn debug_show_dock_menu() -> bool {
    let hwnd = with_session(|st| st.toolbar_hwnd);
    if let Some(h) = hwnd {
        show_dock_menu(h);
    }
    hwnd.is_some()
}

fn show_dock_menu(hwnd: HWND) {
    if let Some(entries) = with_session(|st| st.ui.dock_menu()) {
        let _ = crate::tray_menu::show_popup(hwnd, entries);
    }
}

/// 判断当前屏幕光标是否位于悬浮工具坞矩形内部（绘图阶段需避让并立即恢复正常光标）。
fn cursor_in_toolbar_rect() -> bool {
    point_in_toolbar_rect(cursor_pos())
}

/// 判断屏幕坐标是否位于悬浮工具坞矩形内部。
fn point_in_toolbar_rect(pt: PhysicalPoint) -> bool {
    with_session(|st| st.toolbar_hwnd).is_some_and(|tb| window_rect(tb).contains(pt))
}

unsafe extern "system" fn canvas_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => {
            // 画布是全屏置顶窗口，z 序偶尔会盖到悬浮面板上方（材质伴生窗/重排时序），
            // 之前只把光标换成箭头却吞掉点击，面板按钮点不了。命中面板矩形时返回
            // HTTRANSPARENT，让鼠标消息落到同线程下方的面板窗口，悬停/点击/拖动都由面板处理。
            // 已按下开始的笔画走 SetCapture，不经过命中测试，拖过面板不会断笔。
            if point_in_toolbar_rect(mouse_point(lparam)) {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_SETCURSOR => {
            let tool = with_session(|st| (st.ui.state.click_through, st.ui.state.tool));
            let id = match tool {
                _ if cursor_in_toolbar_rect() => IDC_ARROW,
                Some((false, DrawTool::Text)) => IDC_IBEAM,
                Some((false, _)) => IDC_CROSS,
                _ => IDC_ARROW,
            };
            if let Ok(cur) = LoadCursorW(None, id) {
                SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            if cursor_in_toolbar_rect() {
                return LRESULT(0);
            }
            with_session(|st| {
                let now_ms = st.now_ms();
                st.ui.state.begin_pointer(mouse_point(lparam), now_ms);
                st.redraw_all();
            });
            let _ = SetCapture(hwnd);
            let _ = SetFocus(hwnd);
            sync_anim_timer();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if cursor_in_toolbar_rect() {
                if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(cur);
                }
                return LRESULT(0);
            }
            let pt = mouse_point(lparam);
            let shift = is_key_down(VK_SHIFT.0 as i32);
            with_session(|st| {
                let now_ms = st.now_ms();
                let moved = st.ui.state.move_pointer(pt, shift, now_ms);
                let spot = st.ui.state.update_spotlight_cursor(pt);
                if moved || spot {
                    st.present_canvas();
                    if moved && st.ui.state.tool == DrawTool::Eraser {
                        st.redraw_toolbar();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with_session(|st| {
                if st.ui.state.end_pointer() {
                    st.redraw_all();
                }
            });
            sync_anim_timer();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let had_text = with_session(|st| {
                let had_text = st.ui.state.text_draft.is_some();
                if had_text {
                    st.ui.state.commit_text();
                    st.redraw_all();
                }
                had_text
            });
            if had_text == Some(true) {
                sync_anim_timer();
            } else {
                toggle_click_through();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let up = (wparam.0 >> 16) as i16 > 0;
            with_session(|st| {
                if st.ui.wheel(up) {
                    st.redraw_toolbar();
                }
                st.present_canvas();
            });
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            let pos = with_session(|st| {
                st.ui.state.text_draft.as_ref().map(|td| POINT {
                    x: td.pos.x,
                    y: td.pos.y + td.font_size as i32 + 4,
                })
            })
            .flatten();
            if let Some(pt) = pos {
                let himc = ImmGetContext(hwnd);
                if !himc.0.is_null() {
                    let cf = COMPOSITIONFORM {
                        dwStyle: CFS_POINT,
                        ptCurrentPos: pt,
                        ..Default::default()
                    };
                    let _ = ImmSetCompositionWindow(himc, &cf);
                    let _ = ImmReleaseContext(hwnd, himc);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR => {
            let changed = char::from_u32(wparam.0 as u32).is_some_and(|ch| {
                with_session(|st| {
                    let changed = st.ui.state.push_text_char(ch);
                    if changed {
                        st.present_canvas();
                    }
                    changed
                }) == Some(true)
            });
            if changed {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let ctrl = is_key_down(VK_CONTROL.0 as i32);
            let shift = is_key_down(VK_SHIFT.0 as i32);
            match with_session(|st| st.ui.key(wparam.0 as u16, ctrl, shift)).flatten() {
                Some(cmd) => {
                    run_command(cmd);
                    LRESULT(0)
                }
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            with_session(|st| {
                let cursor = current_local_cursor(st.ui.state.bounds);
                let now_ms = st.now_ms();
                if st.ui.tick(now_ms, cursor) {
                    st.present_canvas();
                }
            });
            sync_anim_timer();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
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
