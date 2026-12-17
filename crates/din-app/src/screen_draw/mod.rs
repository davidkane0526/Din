//! 屏幕画笔（Epic Pen）Win32 悬浮画布、工具栏与交互宿主模块。

mod render;
mod state;
mod toolbar;

use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::Once;
use std::time::Instant;

use din_core::{PhysicalPoint, PhysicalRect};
use din_platform::enumerate_monitors;
use tracing::{error, info};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, GetDC,
    InvalidateRect, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT,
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongW, KillTimer,
    LoadCursorW, RegisterClassW, SetCursor, SetTimer, SetWindowLongW, SetWindowPos,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, IDC_CROSS,
    IDC_HAND, IDC_IBEAM, IDC_SIZEALL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    ULW_ALPHA, WM_CHAR, WM_ERASEBKGND, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};

use crate::floating_ui::{
    apply_cursor, apply_rounded_window_region, begin_window_drag, blit_surface_with_texts,
    mouse_point, track_mouse_leave, CursorKind, FloatingTooltip, WM_MOUSELEAVE,
};
use crate::text::FontSet;

use self::render::{composite_dynamic_frame, render_static_layer};
use self::state::{DrawTool, ScreenDrawState};
use self::toolbar::{render_toolbar, ScreenDrawBarLayout, ToolbarBtn};

const CANVAS_CLASS: windows::core::PCWSTR = w!("Din.ScreenDrawCanvasWindow");
const TOOLBAR_CLASS: windows::core::PCWSTR = w!("Din.ScreenDrawToolbarWindow");
static REGISTER_CLASSES: Once = Once::new();

const TIMER_ANIM: usize = 0x5201;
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

struct ScreenDrawSession {
    canvas_hwnd: HWND,
    toolbar_hwnd: HWND,
    tooltip: FloatingTooltip,
    state: ScreenDrawState,
    static_bgra: Vec<u8>,
    layer: CanvasLayerBuffer,
    bar_layout: ScreenDrawBarLayout,
    bar_bgra: Vec<u8>,
    bar_fonts: FontSet,
    hovered_btn: Option<ToolbarBtn>,
    hovering_grip: bool,
    tracking_bar: bool,
    started_at: Instant,
    timer_running: bool,
    last_caret_visible: bool,
}

impl ScreenDrawSession {
    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn caret_visible(&self) -> bool {
        self.state.text_draft.is_some() && ((self.now_ms() / 530) % 2 == 0)
    }

    fn needs_anim_timer(&self) -> bool {
        !self.state.laser_strokes.is_empty()
            || self.state.spotlight.enabled
            || self.state.text_draft.is_some()
    }

    fn present_canvas(&mut self) {
        if self.state.static_dirty {
            render_static_layer(&self.state, &mut self.static_bgra);
            self.state.static_dirty = false;
        }
        let now_ms = self.now_ms();
        let caret = self.caret_visible();
        self.last_caret_visible = caret;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.layer.bits, self.layer.byte_len) };
        composite_dynamic_frame(&self.state, &self.static_bgra, dst, now_ms, caret);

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
                self.canvas_hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                Some(self.layer.mem_dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn redraw_toolbar(&mut self) {
        render_toolbar(
            &self.bar_layout,
            &self.state,
            self.hovered_btn,
            &mut self.bar_bgra,
        );
        unsafe {
            let _ = InvalidateRect(self.toolbar_hwnd, None, false);
        }
    }
}

thread_local! {
    static ACTIVE_SESSION: RefCell<Option<ScreenDrawSession>> = const { RefCell::new(None) };
}

pub fn is_active() -> bool {
    ACTIVE_SESSION.with(|s| s.borrow().is_some())
}

pub fn open_screen_draw() {
    if is_active() {
        close_screen_draw();
        return;
    }
    let monitors = match enumerate_monitors() {
        Ok(m) if !m.is_empty() => m,
        _ => return,
    };
    let mut cursor = POINT::default();
    let _ = unsafe { GetCursorPos(&mut cursor) };
    let cursor_pt = PhysicalPoint::new(cursor.x, cursor.y);
    let monitor = monitors
        .iter()
        .find(|m| m.bounds.contains(cursor_pt))
        .unwrap_or(&monitors[0]);
    let bounds = monitor.bounds;
    let scale = monitor.scale_factor();

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    REGISTER_CLASSES.call_once(|| {
        let canvas_wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(canvas_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: CANVAS_CLASS,
            ..Default::default()
        };
        let bar_wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(toolbar_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: TOOLBAR_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&canvas_wc);
            RegisterClassW(&bar_wc);
        }
    });

    let Some(layer) = CanvasLayerBuffer::new(bounds.width as i32, bounds.height as i32) else {
        error!("screen_draw failed to allocate DIB buffer");
        return;
    };
    let Ok(tooltip) = FloatingTooltip::new(scale) else {
        return;
    };

    let canvas_hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CANVAS_CLASS,
            w!("Din 屏幕画笔"),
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
    } {
        Ok(h) => h,
        Err(err) => {
            error!("failed to create screen draw canvas: {err}");
            return;
        }
    };

    let bar_layout = ScreenDrawBarLayout::compute(scale);
    let bar_x = bounds.x + ((bounds.width as i32 - bar_layout.width) / 2).max(8);
    let bar_y = bounds.y + (18.0 * scale).round() as i32;
    let toolbar_hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            TOOLBAR_CLASS,
            w!("Din 屏幕画笔工具栏"),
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
            unsafe {
                let _ = DestroyWindow(canvas_hwnd);
            }
            error!("failed to create screen draw toolbar: {err}");
            return;
        }
    };
    apply_rounded_window_region(
        toolbar_hwnd,
        bar_layout.width,
        bar_layout.height,
        bar_layout.theme.bar_radius.round() as i32,
    );

    let byte_len = bounds.width as usize * bounds.height as usize * 4;
    let bar_len = bar_layout.width as usize * bar_layout.height as usize * 4;
    let mut session = ScreenDrawSession {
        canvas_hwnd,
        toolbar_hwnd,
        tooltip,
        state: ScreenDrawState::new(bounds, scale),
        static_bgra: vec![0u8; byte_len],
        layer,
        bar_layout,
        bar_bgra: vec![0u8; bar_len],
        bar_fonts: FontSet::new(scale),
        hovered_btn: None,
        hovering_grip: false,
        tracking_bar: false,
        started_at: Instant::now(),
        timer_running: false,
        last_caret_visible: false,
    };
    session.present_canvas();
    render_toolbar(
        &session.bar_layout,
        &session.state,
        None,
        &mut session.bar_bgra,
    );

    ACTIVE_SESSION.with(|slot| {
        *slot.borrow_mut() = Some(session);
    });
    ensure_topmost_order(canvas_hwnd, toolbar_hwnd);
    unsafe {
        let _ = InvalidateRect(toolbar_hwnd, None, false);
        let _ = SetFocus(canvas_hwnd);
    }
    info!("screen draw mode opened");
}

pub fn close_screen_draw() {
    let taken = ACTIVE_SESSION.with(|slot| slot.borrow_mut().take());
    if let Some(mut session) = taken {
        session.tooltip.hide();
        unsafe {
            if session.timer_running {
                let _ = KillTimer(session.canvas_hwnd, TIMER_ANIM);
            }
            let _ = DestroyWindow(session.tooltip.hwnd());
            let _ = DestroyWindow(session.toolbar_hwnd);
            let _ = DestroyWindow(session.canvas_hwnd);
        }
        info!("screen draw mode closed");
    }
}

pub fn toggle_click_through() {
    let result = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        st.state.toggle_click_through();
        st.present_canvas();
        st.redraw_toolbar();
        Some((st.canvas_hwnd, st.toolbar_hwnd, st.state.click_through))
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
        if need == st.timer_running {
            return None;
        }
        st.timer_running = need;
        Some((st.canvas_hwnd, need))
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
    if btn == ToolbarBtn::Close {
        close_screen_draw();
        return;
    }
    let sync = ACTIVE_SESSION.with(|slot| {
        let mut guard = slot.borrow_mut();
        let st = guard.as_mut()?;
        let prev_ct = st.state.click_through;
        match btn {
            ToolbarBtn::ClickThrough => st.state.toggle_click_through(),
            ToolbarBtn::Tool(tool) => st.state.select_tool(tool),
            ToolbarBtn::Color(idx) => st.state.select_color(idx),
            ToolbarBtn::SizeCycle => st.state.cycle_size(),
            ToolbarBtn::BoardCycle => st.state.cycle_board(),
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
            ToolbarBtn::Close => {}
        }
        st.present_canvas();
        st.redraw_toolbar();
        let ct_changed = prev_ct != st.state.click_through;
        Some((
            st.canvas_hwnd,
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

unsafe extern "system" fn canvas_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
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
                v if v == VK_ESCAPE.0 => {
                    close_screen_draw();
                    return LRESULT(0);
                }
                v if v == VK_TAB.0 => {
                    toggle_click_through();
                    return LRESULT(0);
                }
                v if v == b'Z' as u16 && ctrl && !shift => {
                    handle_toolbar_click(ToolbarBtn::Undo);
                    return LRESULT(0);
                }
                v if (v == b'Y' as u16 && ctrl) || (v == b'Z' as u16 && ctrl && shift) => {
                    handle_toolbar_click(ToolbarBtn::Redo);
                    return LRESULT(0);
                }
                v if v == b'1' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Pen)),
                v if v == b'2' as u16 => {
                    handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Highlighter))
                }
                v if v == b'3' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Laser)),
                v if v == b'4' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Rect)),
                v if v == b'5' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Ellipse)),
                v if v == b'6' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Arrow)),
                v if v == b'7' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Text)),
                v if v == b'8' as u16 => handle_toolbar_click(ToolbarBtn::Tool(DrawTool::Eraser)),
                v if v == b'B' as u16 => handle_toolbar_click(ToolbarBtn::BoardCycle),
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
            let grip = ACTIVE_SESSION.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|s| (s.hovering_grip, s.hovered_btn.is_some()))
            });
            let kind = match grip {
                Some((true, _)) => CursorKind::SizeAll,
                Some((false, true)) => CursorKind::Hand,
                _ => CursorKind::Arrow,
            };
            if apply_cursor(kind) {
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow().as_ref() {
                    blit_surface_with_texts(
                        hdc,
                        st.bar_layout.width,
                        st.bar_layout.height,
                        &st.bar_bgra,
                        &st.bar_fonts,
                        &[],
                    );
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = mouse_point(lparam);
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    if !st.tracking_bar {
                        track_mouse_leave(hwnd);
                        st.tracking_bar = true;
                    }
                    let next_btn = st.bar_layout.hit_test(pt);
                    let next_grip = st.bar_layout.grip_rect.contains(pt);
                    if next_btn != st.hovered_btn || next_grip != st.hovering_grip {
                        st.hovered_btn = next_btn;
                        st.hovering_grip = next_grip;
                        st.redraw_toolbar();
                    }
                    if let Some(btn) = next_btn {
                        if let Some(rect) = st.bar_layout.rect_of(btn) {
                            let (label, keys) = toolbar::toolbar_tooltip_spec(btn, &st.state);
                            st.tooltip.show_for_button(hwnd, rect, label, keys);
                        }
                    } else {
                        st.tooltip.hide();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ACTIVE_SESSION.with(|slot| {
                if let Some(st) = slot.borrow_mut().as_mut() {
                    st.tracking_bar = false;
                    st.hovering_grip = false;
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
            let clicked = ACTIVE_SESSION.with(|slot| {
                slot.borrow().as_ref().map(|st| {
                    (
                        st.bar_layout.grip_rect.contains(pt),
                        st.bar_layout.hit_test(pt),
                    )
                })
            });
            match clicked {
                Some((true, _)) => {
                    ACTIVE_SESSION.with(|slot| {
                        if let Some(st) = slot.borrow_mut().as_mut() {
                            st.tooltip.hide();
                        }
                    });
                    begin_window_drag(hwnd);
                }
                Some((false, Some(btn))) => handle_toolbar_click(btn),
                _ => {}
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            close_screen_draw();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
