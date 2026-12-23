//! Epic Pen 风格桌面悬浮画笔图标与竖向展开工具坞宿主模块。

use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Once;
use std::time::Instant;

use din_core::{tr, PhysicalPoint, PhysicalRect};
use din_platform::{enumerate_monitors, SurfaceRole};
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
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_RETURN,
    VK_SHIFT, VK_TAB,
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

use crate::floating_ui::{
    apply_cursor, exclude_window_from_capture, mouse_point, present_layered_premultiplied,
    track_mouse_leave, CursorKind, FloatingTooltip, WM_MOUSELEAVE,
};
use crate::material_host::{active_palette, WindowMaterial};
use crate::text::{FontSet, TextRun};
use crate::tray_menu::{PopupEntry, PopupIcon};

use din_ui_core::screen_draw::render::{composite_dynamic_frame, render_static_layer};
use din_ui_core::screen_draw::state::{
    BoardMode, DockOrientation, DrawShapeKind, DrawTool, ScreenDrawState,
};
use din_ui_core::screen_draw::toolbar::{render_toolbar_themed, ScreenDrawBarLayout, ToolbarBtn};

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
const FADE_IDLE_ALPHA: f32 = 0.45;
const FADE_STEP: f32 = 0.06;
const TIP_DELAY_MS: u32 = 420;
const ANIM_INTERVAL_MS: u32 = 16;
const DRAG_THRESHOLD_PX: i32 = 5;

const DOCK_CMD_TOGGLE_EXPAND: usize = 1;
const DOCK_CMD_TOGGLE_ORIENTATION: usize = 2;
const DOCK_CMD_HIDE_DOCK: usize = 3;
/// 形状菜单的命令号：基数 + 形状序号。
const SHAPE_CMD_BASE: usize = 0x5100;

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

struct ScreenDrawSession {
    canvas: Option<CanvasHost>,
    toolbar_hwnd: HWND,
    material: WindowMaterial,
    /// 伴生毛玻璃当前是否显示：收起成 Din 图标时整个窗口就是图标本身，不需要背后的玻璃底。
    glass_shown: bool,
    tooltip: FloatingTooltip,
    expanded: bool,
    orientation: DockOrientation,
    collapsed_anchor: Option<PhysicalPoint>,
    state: ScreenDrawState,
    bar_layout: ScreenDrawBarLayout,
    bar_bgra: Vec<u8>,
    bar_texts: Vec<TextRun>,
    bar_fonts: FontSet,
    hovered_btn: Option<ToolbarBtn>,
    /// 等待悬停延迟到点后再弹出提示的按钮。
    tip_pending: Option<ToolbarBtn>,
    tracking_bar: bool,
    dragging_header: bool,
    drag_moved: bool,
    drag_origin_screen: POINT,
    drag_win_origin: POINT,
    started_at: Instant,
    last_caret_visible: bool,
    /// 收起图标的整体不透明度（1.0 = 正常，闲置时淡到 [`FADE_IDLE_ALPHA`]）。
    fade: f32,
    /// 正在逐帧变淡（而不是还在等闲置计时）。
    fading: bool,
}

impl ScreenDrawSession {
    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn caret_visible(&self) -> bool {
        self.state.text_draft.is_some() && (self.now_ms() / 530).is_multiple_of(2)
    }

    fn needs_anim_timer(&self) -> bool {
        self.canvas.is_some()
            && (!self.state.laser_strokes.is_empty()
                || self.state.spotlight.enabled
                || self.state.text_draft.is_some())
    }

    fn present_canvas(&mut self) {
        let Some(canvas) = self.canvas.as_mut() else {
            return;
        };
        if self.state.static_dirty {
            render_static_layer(&self.state, &mut canvas.static_bgra);
            self.state.static_dirty = false;
        }
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        let caret = self.state.text_draft.is_some() && (now_ms / 530).is_multiple_of(2);
        self.last_caret_visible = caret;
        let dst =
            unsafe { std::slice::from_raw_parts_mut(canvas.layer.bits, canvas.layer.byte_len) };
        composite_dynamic_frame(&self.state, &canvas.static_bgra, dst, now_ms, caret);
        crate::ui_snapshot::dump(
            canvas.hwnd,
            self.state.bounds.width as i32,
            self.state.bounds.height as i32,
            dst,
            true,
        );

        let pt_dst = POINT {
            x: self.state.bounds.x,
            y: self.state.bounds.y,
        };
        let sz = SIZE {
            cx: self.state.bounds.width as i32,
            cy: self.state.bounds.height as i32,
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

    fn redraw_toolbar(&mut self) {
        self.present_toolbar(None);
    }

    /// 弹出按钮提示：竖向工具坞与收起图标贴在按钮侧边，横向工具栏弹在上下方。
    fn show_tip(&mut self, btn: ToolbarBtn) {
        let Some(rect) = self.bar_layout.rect_of(btn) else {
            return;
        };
        let (label, keys) = din_ui_core::screen_draw::toolbar::toolbar_tooltip_spec(
            btn,
            &self.state,
            self.expanded,
            self.orientation,
        );
        if !self.expanded || self.orientation == DockOrientation::Vertical {
            self.tooltip
                .show_beside_button(self.toolbar_hwnd, rect, label, keys);
        } else {
            self.tooltip
                .show_for_button(self.toolbar_hwnd, rect, label, keys);
        }
    }

    fn present_toolbar(&mut self, pos: Option<(i32, i32)>) {
        if self.glass_shown != self.expanded {
            self.material.set_visible(self.expanded);
            self.glass_shown = self.expanded;
        }
        let palette = active_palette(self.material.is_translucent());
        render_toolbar_themed(
            &self.bar_layout,
            &self.state,
            self.expanded,
            self.hovered_btn,
            &palette,
            &mut self.bar_bgra,
            &mut self.bar_texts,
        );
        if self.expanded {
            self.fade = 1.0;
            self.fading = false;
        } else if self.fade < 0.999 {
            // 预乘 Alpha：四个通道一起乘，整个图标均匀变淡。
            let k = (self.fade.clamp(0.0, 1.0) * 256.0) as u32;
            for b in self.bar_bgra.iter_mut() {
                *b = ((*b as u32 * k) >> 8) as u8;
            }
        }
        present_layered_premultiplied(
            self.toolbar_hwnd,
            pos,
            self.bar_layout.width,
            self.bar_layout.height,
            &self.bar_bgra,
            &self.bar_fonts,
            &self.bar_texts,
        );
    }
}

thread_local! {
    static ACTIVE_SESSION: RefCell<Option<ScreenDrawSession>> = const { RefCell::new(None) };
    static PREFERRED_ORIENTATION: Cell<DockOrientation> = const { Cell::new(DockOrientation::Vertical) };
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
    let prev = PREFERRED_ORIENTATION.with(|o| o.replace(next));
    let differs =
        ACTIVE_SESSION.with(|s| s.borrow().as_ref().is_some_and(|st| st.orientation != next));
    if prev != next || differs {
        apply_orientation_to_active_session(next, false);
    }
}

pub fn is_dock_visible() -> bool {
    ACTIVE_SESSION.with(|s| s.borrow().is_some())
}

pub fn show_floating_dock() {
    if is_dock_visible() {
        return;
    }
    let monitors = match enumerate_monitors() {
        Ok(m) if !m.is_empty() => m,
        _ => return,
    };
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary)
        .unwrap_or(&monitors[0]);
    let bounds = monitor.bounds;
    let scale = monitor.scale_factor();

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    ensure_classes_registered(hinstance.into());

    let Ok(tooltip) = FloatingTooltip::new(scale) else {
        return;
    };

    let orientation = PREFERRED_ORIENTATION.with(|o| o.get());
    let bar_layout = ScreenDrawBarLayout::compute(scale, false, orientation);
    let margin = (24.0 * scale).round() as i32;
    let bar_x = bounds.right() - bar_layout.width - margin;
    let bar_y = bounds.y + ((bounds.height as i32 - bar_layout.height) / 3).max(margin);

    let toolbar_hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            TOOLBAR_CLASS,
            trw!("Din 屏幕画笔", "Din screen pen"),
            WS_POPUP | WS_VISIBLE,
            bar_x,
            bar_y,
            bar_layout.width,
            bar_layout.height,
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
    let _ = exclude_window_from_capture(toolbar_hwnd);
    let mut material = WindowMaterial::new_floating(
        toolbar_hwnd,
        SurfaceRole::Menu,
        bar_layout.radius / scale,
        26.0,
        true,
    );

    let bar_len = bar_layout.width as usize * bar_layout.height as usize * 4;
    let state = ScreenDrawState::new(bounds, scale);
    let mut bar_bgra = vec![0u8; bar_len];
    let mut bar_texts = Vec::new();
    let palette = active_palette(material.is_translucent());
    render_toolbar_themed(
        &bar_layout,
        &state,
        false,
        None,
        &palette,
        &mut bar_bgra,
        &mut bar_texts,
    );
    let bar_fonts = FontSet::new(scale);
    present_layered_premultiplied(
        toolbar_hwnd,
        Some((bar_x, bar_y)),
        bar_layout.width,
        bar_layout.height,
        &bar_bgra,
        &bar_fonts,
        &bar_texts,
    );
    material.on_resize(
        bar_layout.width as u32,
        bar_layout.height as u32,
        96.0 * scale,
    );
    // 初始为收起状态（只显示 Din 图标），玻璃底等展开后再显示。
    material.set_visible(false);

    let session = ScreenDrawSession {
        canvas: None,
        toolbar_hwnd,
        material,
        glass_shown: false,
        tooltip,
        expanded: false,
        orientation,
        collapsed_anchor: None,
        state,
        bar_layout,
        bar_bgra,
        bar_texts,
        bar_fonts,
        hovered_btn: None,
        tip_pending: None,
        tracking_bar: false,
        dragging_header: false,
        drag_moved: false,
        drag_origin_screen: POINT::default(),
        drag_win_origin: POINT::default(),
        started_at: Instant::now(),
        last_caret_visible: false,
        fade: 1.0,
        fading: false,
    };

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
    let expanded = ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.expanded));
    if expanded {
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
    let monitors = enumerate_monitors().ok()?;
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

fn expand_dock() {
    let toolbar_hwnd = ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().map(|s| s.toolbar_hwnd));
    let Some(toolbar_hwnd) = toolbar_hwnd else {
        return;
    };
    let mut dock_rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(toolbar_hwnd, &mut dock_rc);
    }
    let Some((bounds, scale)) = monitor_for_window(toolbar_hwnd) else {
        return;
    };

    let old_canvas = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.tooltip.hide();
        if st.state.bounds != bounds {
            let prev = st.canvas.take();
            st.state = ScreenDrawState::new(bounds, scale);
            Some(prev)
        } else {
            None
        }
    });
    if let Some(prev) = old_canvas {
        destroy_canvas_host(prev);
    }

    let need_new_canvas =
        ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.canvas.is_none()));
    let new_canvas = if need_new_canvas {
        create_canvas_host(bounds)
    } else {
        None
    };

    let prep = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if let Some(ch) = new_canvas {
            st.canvas = Some(ch);
        }
        let canvas_hwnd = st.canvas.as_ref().map(|c| c.hwnd)?;
        st.collapsed_anchor = Some(PhysicalPoint::new(dock_rc.left, dock_rc.top));
        st.expanded = true;
        st.hovered_btn = None;
        st.state.click_through = false;
        st.state.static_dirty = true;
        st.bar_layout = ScreenDrawBarLayout::compute(scale, true, st.orientation);
        st.bar_bgra.resize(
            st.bar_layout.width as usize * st.bar_layout.height as usize * 4,
            0,
        );
        st.bar_fonts = FontSet::new(scale);
        st.present_canvas();
        st.material
            .set_corner_radius_dip(st.bar_layout.radius / scale);

        let (target_x, target_y) = match st.orientation {
            DockOrientation::Vertical => (
                (dock_rc.right - st.bar_layout.width).clamp(
                    bounds.x + 8,
                    (bounds.right() - st.bar_layout.width - 8).max(bounds.x + 8),
                ),
                dock_rc.top.clamp(
                    bounds.y + 8,
                    (bounds.bottom() - st.bar_layout.height - 8).max(bounds.y + 8),
                ),
            ),
            DockOrientation::Horizontal => {
                let icon_cx = (dock_rc.left + dock_rc.right) / 2;
                let on_right_half = icon_cx > bounds.x + bounds.width as i32 / 2;
                let raw_x = if on_right_half {
                    dock_rc.right - st.bar_layout.width
                } else {
                    dock_rc.left
                };
                let raw_y = dock_rc.top + (dock_rc.bottom - dock_rc.top - st.bar_layout.height) / 2;
                (
                    raw_x.clamp(
                        bounds.x + 8,
                        (bounds.right() - st.bar_layout.width - 8).max(bounds.x + 8),
                    ),
                    raw_y.clamp(
                        bounds.y + 8,
                        (bounds.bottom() - st.bar_layout.height - 8).max(bounds.y + 8),
                    ),
                )
            }
        };
        Some((
            canvas_hwnd,
            st.toolbar_hwnd,
            target_x,
            target_y,
            st.bar_layout.width,
            st.bar_layout.height,
            st.bar_layout.radius.round() as i32,
        ))
    });

    if let Some((canvas_hwnd, bar_hwnd, x, y, w, h, _r)) = prep {
        sync_canvas_click_through(canvas_hwnd, bar_hwnd, false);
        unsafe {
            let _ = SetWindowPos(bar_hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
        ACTIVE_SESSION.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.present_toolbar(Some((x, y)));
                st.material
                    .on_resize(w as u32, h as u32, 96.0 * st.state.scale);
            }
        });
        ensure_topmost_order(canvas_hwnd, bar_hwnd);
        unsafe {
            let _ = SetFocus(canvas_hwnd);
        }
        sync_anim_timer();
    }
}

fn collapse_dock() {
    let toolbar_hwnd = ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().map(|s| s.toolbar_hwnd));
    let Some(toolbar_hwnd) = toolbar_hwnd else {
        return;
    };
    let mut dock_rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(toolbar_hwnd, &mut dock_rc);
    }

    let prep = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.tooltip.hide();
        st.state.commit_text();
        st.state.draft = None;
        st.state.laser_strokes.clear();
        if st.state.board != BoardMode::Transparent {
            st.state.board = BoardMode::Transparent;
        }
        st.expanded = false;
        st.hovered_btn = None;
        st.bar_layout = ScreenDrawBarLayout::compute(st.state.scale, false, st.orientation);
        st.bar_bgra.resize(
            st.bar_layout.width as usize * st.bar_layout.height as usize * 4,
            0,
        );

        // 收起面板时默认隐藏屏幕上的全部标注（销毁画布宿主），但完整保留 `state.items`，
        // 再次展开悬浮面板时自动恢复显示。
        st.state.click_through = true;
        st.state.spotlight.enabled = false;
        let dropped_canvas = st.canvas.take();
        st.material
            .set_corner_radius_dip(st.bar_layout.radius / st.state.scale);

        let b = st.state.bounds;
        let (raw_x, raw_y) = if let Some(anchor) = st.collapsed_anchor.take() {
            (anchor.x, anchor.y)
        } else {
            let rx = match st.orientation {
                DockOrientation::Vertical => dock_rc.right - st.bar_layout.width,
                DockOrientation::Horizontal => dock_rc.left,
            };
            (rx, dock_rc.top)
        };
        let x = raw_x.clamp(b.x + 8, (b.right() - st.bar_layout.width - 8).max(b.x + 8));
        let y = raw_y.clamp(
            b.y + 8,
            (b.bottom() - st.bar_layout.height - 8).max(b.y + 8),
        );
        let kept_canvas_hwnd = st.canvas.as_ref().map(|c| c.hwnd);
        Some((
            dropped_canvas,
            kept_canvas_hwnd,
            st.toolbar_hwnd,
            x,
            y,
            st.bar_layout.width,
            st.bar_layout.height,
            st.bar_layout.radius.round() as i32,
        ))
    });

    if let Some((dropped, kept_canvas, bar_hwnd, x, y, w, h, _r)) = prep {
        destroy_canvas_host(dropped);
        if let Some(ch_hwnd) = kept_canvas {
            sync_canvas_click_through(ch_hwnd, bar_hwnd, true);
        }
        unsafe {
            let _ = SetWindowPos(bar_hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
        ACTIVE_SESSION.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.present_toolbar(Some((x, y)));
                st.material
                    .on_resize(w as u32, h as u32, 96.0 * st.state.scale);
            }
        });
        sync_anim_timer();
        schedule_dock_fade(bar_hwnd);
    }
}

/// 鼠标离开收起图标后，过 [`FADE_DELAY_MS`] 开始变淡。
fn schedule_dock_fade(hwnd: HWND) {
    ACTIVE_SESSION.with(|slot| {
        if let Some(st) = slot.borrow_mut().as_mut() {
            st.fading = false;
        }
    });
    unsafe {
        SetTimer(hwnd, TIMER_FADE, FADE_DELAY_MS, None);
    }
}

/// 鼠标回到图标上：立即恢复不透明。
fn wake_dock_from_fade(hwnd: HWND) {
    let redraw = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.fading = false;
        (st.fade < 0.999).then(|| {
            st.fade = 1.0;
            st.redraw_toolbar();
        })
    });
    unsafe {
        let _ = KillTimer(hwnd, TIMER_FADE);
    }
    let _ = redraw;
}

fn on_fade_timer(hwnd: HWND) {
    let mut cur = POINT::default();
    let mut rc = RECT::default();
    let over = unsafe {
        let _ = GetCursorPos(&mut cur);
        let _ = GetWindowRect(hwnd, &mut rc);
        cur.x >= rc.left && cur.x < rc.right && cur.y >= rc.top && cur.y < rc.bottom
    };
    let keep_running = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if st.expanded || st.dragging_header || over {
            st.fading = false;
            if st.fade < 0.999 {
                st.fade = 1.0;
                st.redraw_toolbar();
            }
            return false;
        }
        if !st.fading {
            st.fading = true;
            unsafe {
                SetTimer(hwnd, TIMER_FADE, FADE_STEP_MS, None);
            }
        }
        st.fade = (st.fade - FADE_STEP).max(FADE_IDLE_ALPHA);
        st.redraw_toolbar();
        st.fade > FADE_IDLE_ALPHA
    });
    if !keep_running {
        unsafe {
            let _ = KillTimer(hwnd, TIMER_FADE);
        }
    }
}

fn toggle_orientation(notify_controller: bool) {
    let next = PREFERRED_ORIENTATION.with(|o| {
        let toggled = o.get().toggle();
        o.set(toggled);
        toggled
    });
    apply_orientation_to_active_session(next, notify_controller);
}

fn apply_orientation_to_active_session(next: DockOrientation, notify_controller: bool) {
    let prep = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        if st.orientation == next {
            return None;
        }
        st.orientation = next;
        st.tooltip.hide();
        st.hovered_btn = None;
        st.bar_layout = ScreenDrawBarLayout::compute(st.state.scale, st.expanded, next);
        st.bar_bgra.resize(
            st.bar_layout.width as usize * st.bar_layout.height as usize * 4,
            0,
        );
        st.material
            .set_corner_radius_dip(st.bar_layout.radius / st.state.scale);
        if !st.expanded {
            st.present_toolbar(None);
            return None;
        }
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(st.toolbar_hwnd, &mut rc);
        }
        let b = st.state.bounds;
        let mid_x = (rc.left + rc.right) / 2;
        let on_right_half = mid_x > b.x + b.width as i32 / 2;
        let x = if on_right_half {
            rc.right - st.bar_layout.width
        } else {
            rc.left
        }
        .clamp(b.x + 8, (b.right() - st.bar_layout.width - 8).max(b.x + 8));
        let y = rc.top.clamp(
            b.y + 8,
            (b.bottom() - st.bar_layout.height - 8).max(b.y + 8),
        );
        let canvas_hwnd = st.canvas.as_ref().map(|c| c.hwnd);
        Some((
            canvas_hwnd,
            st.toolbar_hwnd,
            x,
            y,
            st.bar_layout.width,
            st.bar_layout.height,
            st.bar_layout.radius.round() as i32,
        ))
    });
    if let Some((canvas_hwnd, bar_hwnd, x, y, w, h, _r)) = prep {
        unsafe {
            let _ = SetWindowPos(bar_hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
        ACTIVE_SESSION.with(|slot| {
            if let Some(st) = slot.borrow_mut().as_mut() {
                st.present_toolbar(Some((x, y)));
                st.material
                    .on_resize(w as u32, h as u32, 96.0 * st.state.scale);
            }
        });
        if let Some(ch) = canvas_hwnd {
            ensure_topmost_order(ch, bar_hwnd);
        }
    }
    if notify_controller {
        notify_controller_layout_changed();
    }
}

/// 切到光标（鼠标穿透）：墨迹留在屏幕上，工具栏保持展开，可直接操作桌面。
/// 已经是光标时不做任何事（与 Epic Pen 的光标按钮一致，不会来回切换）。
fn enter_cursor_mode() {
    let already = ACTIVE_SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_none_or(|s| s.canvas.is_none() || s.state.click_through)
    });
    if !already {
        toggle_click_through();
    }
}

/// 工具快捷键：按当前正在用的工具的键会回到光标，否则切到该工具。
fn tool_hotkey(tool: DrawTool) {
    let same = ACTIVE_SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|s| !s.state.click_through && s.state.tool == tool)
    });
    if same {
        enter_cursor_mode();
    } else {
        handle_toolbar_click(ToolbarBtn::Tool(tool));
    }
}

pub fn toggle_click_through() {
    let result = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        let canvas_hwnd = st.canvas.as_ref()?.hwnd;
        st.state.toggle_click_through();
        st.present_canvas();
        st.redraw_toolbar();
        Some((canvas_hwnd, st.toolbar_hwnd, st.state.click_through))
    });
    if let Some((canvas_hwnd, toolbar_hwnd, click_through)) = result {
        sync_canvas_click_through(canvas_hwnd, toolbar_hwnd, click_through);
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
    let action = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        let need = st.needs_anim_timer();
        let canvas = st.canvas.as_mut()?;
        if need == canvas.timer_running {
            return None;
        }
        canvas.timer_running = need;
        Some((canvas.hwnd, need))
    });
    if let Some((hwnd, start)) = action {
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
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    PhysicalPoint::new(pt.x - bounds.x, pt.y - bounds.y)
}

#[inline]
fn is_key_down(vk: i32) -> bool {
    unsafe { (GetKeyState(vk) as u16 & 0x8000) != 0 }
}

fn handle_toolbar_click(btn: ToolbarBtn) {
    match btn {
        ToolbarBtn::ToggleExpand => {
            let expanded =
                ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.expanded));
            if expanded {
                collapse_dock();
            } else {
                expand_dock();
            }
            return;
        }
        ToolbarBtn::ToggleOrientation => {
            toggle_orientation(true);
            return;
        }
        ToolbarBtn::Collapse => {
            collapse_dock();
            return;
        }
        _ => {}
    }

    let sync = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        let prev_ct = st.state.click_through;
        match btn {
            ToolbarBtn::ClickThrough => {
                if !st.state.click_through {
                    st.state.toggle_click_through();
                }
            }
            ToolbarBtn::Tool(DrawTool::Shape) => st.state.activate_or_cycle_shape(),
            ToolbarBtn::Tool(tool) => st.state.select_tool(tool),
            ToolbarBtn::Size(idx) => st.state.select_size(idx),
            ToolbarBtn::Color(idx) => st.state.select_or_toggle_color(idx),
            ToolbarBtn::BoardCycle => st.state.cycle_board(),
            ToolbarBtn::ToggleInkVisible => st.state.toggle_ink_visible(),
            ToolbarBtn::Spotlight => {
                let cur = current_local_cursor(st.state.bounds);
                st.state.toggle_spotlight(cur);
            }
            ToolbarBtn::Undo => {
                st.state.undo();
            }
            ToolbarBtn::Redo => {
                st.state.redo();
            }
            ToolbarBtn::Clear => {
                st.state.clear_all();
            }
            ToolbarBtn::ToggleExpand | ToolbarBtn::ToggleOrientation | ToolbarBtn::Collapse => {}
        }
        st.present_canvas();
        st.redraw_toolbar();
        let ct_changed = prev_ct != st.state.click_through;
        let canvas_hwnd = st.canvas.as_ref().map(|c| c.hwnd)?;
        Some((
            canvas_hwnd,
            st.toolbar_hwnd,
            st.state.click_through,
            ct_changed,
        ))
    });
    if let Some((canvas_hwnd, toolbar_hwnd, click_through, ct_changed)) = sync {
        if ct_changed {
            sync_canvas_click_through(canvas_hwnd, toolbar_hwnd, click_through);
        } else {
            ensure_topmost_order(canvas_hwnd, toolbar_hwnd);
        }
        sync_anim_timer();
    }
}

fn show_shape_picker_menu(hwnd: HWND) {
    let current_kind = ACTIVE_SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| s.state.shape_kind)
            .unwrap_or(DrawShapeKind::Line)
    });
    let entries = DrawShapeKind::ALL
        .iter()
        .enumerate()
        .map(|(idx, &kind)| {
            let icon = match kind {
                DrawShapeKind::Line => PopupIcon::ShapeLine,
                DrawShapeKind::Arrow => PopupIcon::ShapeArrow,
                DrawShapeKind::Circle => PopupIcon::ShapeCircle,
                DrawShapeKind::Ellipse => PopupIcon::ShapeEllipse,
                DrawShapeKind::Rect => PopupIcon::ShapeRect,
            };
            PopupEntry::Item {
                cmd: SHAPE_CMD_BASE + idx,
                label: kind.label().to_string(),
                checked: kind == current_kind,
                icon: Some(icon),
            }
        })
        .collect();
    let _ = crate::tray_menu::show_compact_popup(hwnd, entries);
}

fn apply_shape_pick(kind: DrawShapeKind) {
    let sync = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        let prev_ct = st.state.click_through;
        st.state.select_shape_kind(kind);
        st.present_canvas();
        st.redraw_toolbar();
        let ct_changed = prev_ct != st.state.click_through;
        let canvas_hwnd = st.canvas.as_ref().map(|c| c.hwnd)?;
        Some((
            canvas_hwnd,
            st.toolbar_hwnd,
            st.state.click_through,
            ct_changed,
        ))
    });
    if let Some((canvas_hwnd, toolbar_hwnd, click_through, ct_changed)) = sync {
        if ct_changed {
            sync_canvas_click_through(canvas_hwnd, toolbar_hwnd, click_through);
        } else {
            ensure_topmost_order(canvas_hwnd, toolbar_hwnd);
        }
        sync_anim_timer();
    }
}

/// 界面快照脚本用：在悬浮画笔图标上弹出右键菜单。
pub fn debug_show_dock_menu() -> bool {
    let hwnd = ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().map(|s| s.toolbar_hwnd));
    match hwnd {
        Some(h) => {
            show_dock_context_menu(h);
            true
        }
        None => false,
    }
}

fn show_dock_context_menu(hwnd: HWND) {
    let (expanded, orientation) = ACTIVE_SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.expanded, s.orientation))
            .unwrap_or((false, DockOrientation::Vertical))
    });
    let item = |cmd: usize, label: &str| PopupEntry::Item {
        cmd,
        label: label.to_string(),
        checked: false,
        icon: None,
    };
    let entries = vec![
        item(
            DOCK_CMD_TOGGLE_EXPAND,
            if expanded {
                tr!("收起为悬浮图标", "Collapse to floating icon")
            } else {
                tr!("展开画笔面板", "Open pen panel")
            },
        ),
        item(
            DOCK_CMD_TOGGLE_ORIENTATION,
            match orientation {
                DockOrientation::Vertical => {
                    tr!("切换为横向工具栏", "Switch to horizontal toolbar")
                }
                DockOrientation::Horizontal => tr!("切换为竖向工具坞", "Switch to vertical dock"),
            },
        ),
        PopupEntry::Separator,
        item(
            DOCK_CMD_HIDE_DOCK,
            tr!("隐藏桌面悬浮图标", "Hide floating icon"),
        ),
    ];
    let _ = crate::tray_menu::show_popup(hwnd, entries);
}

/// 右键菜单选中某项后经 `WM_COMMAND` 回到工具栏窗口，在这里执行。
fn handle_menu_command(cmd: usize) {
    match cmd {
        DOCK_CMD_TOGGLE_EXPAND => {
            let expanded = ACTIVE_SESSION
                .with(|slot| slot.borrow().as_ref().map(|s| s.expanded).unwrap_or(false));
            if expanded {
                collapse_dock();
            } else {
                expand_dock();
            }
        }
        DOCK_CMD_TOGGLE_ORIENTATION => toggle_orientation(true),
        DOCK_CMD_HIDE_DOCK => hide_floating_dock(),
        c if c >= SHAPE_CMD_BASE => {
            if let Some(&kind) = DrawShapeKind::ALL.get(c - SHAPE_CMD_BASE) {
                apply_shape_pick(kind);
            }
        }
        _ => {}
    }
}

/// 判断屏幕坐标是否位于悬浮工具坞矩形内部。
fn point_in_toolbar_rect(pt: POINT) -> bool {
    let toolbar_hwnd = ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().map(|s| s.toolbar_hwnd));
    let Some(tb) = toolbar_hwnd else {
        return false;
    };
    let mut rc = RECT::default();
    unsafe {
        if GetWindowRect(tb, &mut rc).is_err() {
            return false;
        }
    }
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}

/// 判断当前屏幕光标是否位于悬浮工具坞矩形内部（绘图阶段需避让并立即恢复正常光标）。
fn cursor_in_toolbar_rect() -> bool {
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
    }
    point_in_toolbar_rect(pt)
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
            let pt = POINT {
                x: (lparam.0 & 0xffff) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
            };
            if point_in_toolbar_rect(pt) {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_SETCURSOR => {
            if cursor_in_toolbar_rect() {
                if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(cur);
                    return LRESULT(1);
                }
            }
            let tool = ACTIVE_SESSION.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|s| (s.state.click_through, s.state.tool))
            });
            let id = match tool {
                Some((true, _)) => IDC_ARROW,
                Some((false, DrawTool::Text)) => IDC_IBEAM,
                Some((false, _)) => IDC_CROSS,
                None => IDC_ARROW,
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
            let pt = mouse_point(lparam);
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let now_ms = st.now_ms();
                    st.state.begin_pointer(pt, now_ms);
                    st.present_canvas();
                    st.redraw_toolbar();
                }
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
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let now_ms = st.now_ms();
                    let moved = st.state.move_pointer(pt, shift, now_ms);
                    let spot = st.state.update_spotlight_cursor(pt);
                    if moved || spot {
                        st.present_canvas();
                        if moved && st.state.tool == DrawTool::Eraser {
                            st.redraw_toolbar();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.state.end_pointer() {
                        st.present_canvas();
                        st.redraw_toolbar();
                    }
                }
            });
            sync_anim_timer();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let has_text = ACTIVE_SESSION.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                if st.state.text_draft.is_some() {
                    st.state.commit_text();
                    st.present_canvas();
                    st.redraw_toolbar();
                    return true;
                }
                false
            });
            if has_text {
                sync_anim_timer();
            } else {
                toggle_click_through();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wparam.0 >> 16) as i16;
            let steps = if delta > 0 { 1 } else { -1 };
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if st.state.spotlight.enabled {
                        st.state.adjust_spotlight_radius(steps);
                    } else {
                        st.state.cycle_size();
                        st.redraw_toolbar();
                    }
                    st.present_canvas();
                }
            });
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            let pos = ACTIVE_SESSION.with(|slot| {
                slot.borrow().as_ref().and_then(|s| {
                    s.state.text_draft.as_ref().map(|td| POINT {
                        x: td.pos.x,
                        y: td.pos.y + td.font_size as i32 + 4,
                    })
                })
            });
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
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                let changed = ACTIVE_SESSION.with(|slot| {
                    let mut guard = slot.borrow_mut();
                    let Some(st) = guard.as_mut() else {
                        return false;
                    };
                    if st.state.push_text_char(ch) {
                        st.present_canvas();
                        return true;
                    }
                    false
                });
                if changed {
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = is_key_down(VK_CONTROL.0 as i32);
            let shift = is_key_down(VK_SHIFT.0 as i32);
            let in_text = ACTIVE_SESSION.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|s| s.state.text_draft.is_some())
            });
            if in_text {
                let handled = ACTIVE_SESSION.with(|slot| {
                    let mut guard = slot.borrow_mut();
                    let Some(st) = guard.as_mut() else {
                        return false;
                    };
                    match vk {
                        v if v == VK_ESCAPE.0 => {
                            st.state.commit_text();
                            st.present_canvas();
                            st.redraw_toolbar();
                            true
                        }
                        v if v == VK_RETURN.0 => {
                            if ctrl {
                                st.state.commit_text();
                            } else {
                                st.state.newline_text();
                            }
                            st.present_canvas();
                            st.redraw_toolbar();
                            true
                        }
                        v if v == VK_BACK.0 => {
                            if st.state.backspace_text() {
                                st.present_canvas();
                            }
                            true
                        }
                        _ => false,
                    }
                });
                if handled {
                    sync_anim_timer();
                    return LRESULT(0);
                }
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }

            match vk {
                // Epic Pen 式：Esc 回到光标（鼠标操作桌面），墨迹与工具栏都保留。
                v if v == VK_ESCAPE.0 => enter_cursor_mode(),
                v if v == VK_TAB.0 => toggle_click_through(),
                v if v == b'Z' as u16 && ctrl && !shift => handle_toolbar_click(ToolbarBtn::Undo),
                v if (v == b'Y' as u16 && ctrl) || (v == b'Z' as u16 && ctrl && shift) => {
                    handle_toolbar_click(ToolbarBtn::Redo)
                }
                v if v == b'1' as u16 => tool_hotkey(DrawTool::Pen),
                v if v == b'2' as u16 => tool_hotkey(DrawTool::Highlighter),
                v if v == b'3' as u16 => tool_hotkey(DrawTool::Laser),
                v if v == b'4' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Shape)),
                v if v == b'5' as u16 => tool_hotkey(DrawTool::Text),
                v if v == b'6' as u16 => tool_hotkey(DrawTool::Eraser),
                v if v == b'B' as u16 => handle_toolbar_click(ToolbarBtn::BoardCycle),
                v if v == b'H' as u16 => handle_toolbar_click(ToolbarBtn::ToggleInkVisible),
                v if v == b'S' as u16 => handle_toolbar_click(ToolbarBtn::Spotlight),
                v if v == b'C' as u16 => handle_toolbar_click(ToolbarBtn::Clear),
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    let now_ms = st.now_ms();
                    let laser_changed = st.state.tick_laser(now_ms);
                    let cur = current_local_cursor(st.state.bounds);
                    let spot_changed = st.state.update_spotlight_cursor(cur);
                    let caret_changed = st.state.text_draft.is_some()
                        && st.caret_visible() != st.last_caret_visible;
                    if laser_changed || spot_changed || caret_changed {
                        st.present_canvas();
                    }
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
            let state = ACTIVE_SESSION.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|s| (s.dragging_header && s.drag_moved, s.hovered_btn.is_some()))
            });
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
            let drag_move = ACTIVE_SESSION.with(|slot| {
                let mut guard = slot.borrow_mut();
                let st = guard.as_mut()?;
                if st.dragging_header {
                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    let dx = cur.x - st.drag_origin_screen.x;
                    let dy = cur.y - st.drag_origin_screen.y;
                    if !st.drag_moved
                        && (dx.abs() > DRAG_THRESHOLD_PX || dy.abs() > DRAG_THRESHOLD_PX)
                    {
                        st.drag_moved = true;
                        st.collapsed_anchor = None;
                        st.tooltip.hide();
                    }
                    if st.drag_moved {
                        return Some((st.drag_win_origin.x + dx, st.drag_win_origin.y + dy));
                    }
                    return None;
                }
                if !st.tracking_bar {
                    track_mouse_leave(hwnd);
                    st.tracking_bar = true;
                }
                let next_btn = st.bar_layout.hit_test(pt);
                if next_btn != st.hovered_btn {
                    st.hovered_btn = next_btn;
                    st.redraw_toolbar();
                    match next_btn {
                        // 提示已在显示时，在按钮间移动立即跟随；否则等悬停延迟再弹。
                        Some(btn) if st.tooltip.is_visible() => {
                            st.tip_pending = None;
                            st.show_tip(btn);
                        }
                        Some(btn) => {
                            st.tip_pending = Some(btn);
                            let _ = SetTimer(hwnd, TIMER_TIP, TIP_DELAY_MS, None);
                        }
                        None => {
                            st.tip_pending = None;
                            let _ = KillTimer(hwnd, TIMER_TIP);
                            st.tooltip.hide();
                        }
                    }
                }
                None
            });
            if let Some((nx, ny)) = drag_move {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let collapsed =
                ACTIVE_SESSION.with(|slot| slot.borrow().as_ref().is_some_and(|st| !st.expanded));
            if collapsed {
                schedule_dock_fade(hwnd);
            }
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.tracking_bar = false;
                    st.tip_pending = None;
                    let _ = KillTimer(hwnd, TIMER_TIP);
                    if st.hovered_btn.is_some() {
                        st.hovered_btn = None;
                        st.redraw_toolbar();
                    }
                    st.tooltip.hide();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let pt = mouse_point(lparam);
            let mut screen_pt = POINT::default();
            let mut win_rc = RECT::default();
            let _ = GetCursorPos(&mut screen_pt);
            let _ = GetWindowRect(hwnd, &mut win_rc);
            enum PressKind {
                StartHeaderDrag,
                ClickBtn(ToolbarBtn),
                None,
            }
            let press = ACTIVE_SESSION.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return PressKind::None;
                };
                st.tip_pending = None;
                let _ = KillTimer(hwnd, TIMER_TIP);
                st.tooltip.hide();
                if !st.expanded || st.bar_layout.header_rect.contains(pt) {
                    st.dragging_header = true;
                    st.drag_moved = false;
                    st.drag_origin_screen = screen_pt;
                    st.drag_win_origin = POINT {
                        x: win_rc.left,
                        y: win_rc.top,
                    };
                    return PressKind::StartHeaderDrag;
                }
                if let Some(btn) = st.bar_layout.hit_test(pt) {
                    return PressKind::ClickBtn(btn);
                }
                PressKind::None
            });
            match press {
                PressKind::StartHeaderDrag => {
                    let _ = SetCapture(hwnd);
                }
                PressKind::ClickBtn(btn) => handle_toolbar_click(btn),
                PressKind::None => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was_click = ACTIVE_SESSION.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return false;
                };
                if !st.dragging_header {
                    return false;
                }
                let click = !st.drag_moved;
                st.dragging_header = false;
                st.drag_moved = false;
                click
            });
            let _ = ReleaseCapture();
            if was_click {
                handle_toolbar_click(ToolbarBtn::ToggleExpand);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let pt = mouse_point(lparam);
            enum RightAction {
                ShapeMenu,
                ToggleColorLayer,
                DockMenu,
            }
            let action = ACTIVE_SESSION.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return RightAction::DockMenu;
                };
                st.tooltip.hide();
                if st.expanded {
                    match st.bar_layout.hit_test(pt) {
                        Some(ToolbarBtn::Tool(DrawTool::Shape)) => return RightAction::ShapeMenu,
                        Some(ToolbarBtn::Color(idx)) => {
                            st.state.toggle_color_layer(idx);
                            st.present_canvas();
                            st.redraw_toolbar();
                            return RightAction::ToggleColorLayer;
                        }
                        _ => {}
                    }
                }
                RightAction::DockMenu
            });
            match action {
                RightAction::ShapeMenu => show_shape_picker_menu(hwnd),
                RightAction::ToggleColorLayer => {}
                RightAction::DockMenu => show_dock_context_menu(hwnd),
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            handle_menu_command(wparam.0 & 0xFFFF);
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
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if let Some(btn) = st.tip_pending.take() {
                        if st.hovered_btn == Some(btn) && !st.dragging_header {
                            st.show_tip(btn);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
