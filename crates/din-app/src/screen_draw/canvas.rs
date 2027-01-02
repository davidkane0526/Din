//! 画布窗口。

use super::cursor::{TraceCursor, FRAME_MS};
use super::toolbar::{cursor_in_toolbar_rect, on_dock_wheel, point_in_toolbar_rect, run_command};
use super::{
    current_local_cursor, ensure_classes_registered, ensure_topmost_order, is_key_down,
    toggle_click_through, with_session, ANIM_INTERVAL_MS, CANVAS_CLASS, TIMER_ANIM, WM_TRACE_READY,
};
use crate::floating_ui::{exclude_window_from_capture, include_window_in_capture, mouse_point};
use crate::host::Screen;
use din_core::ScreenCapture;
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};
use din_ui_core::screen_draw::dock::virtual_desktop_bounds;
use din_ui_core::screen_draw::state::{DrawTool, TraceResult};
use std::mem::size_of;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};
use tracing::warn;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::Ime::{
    ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongW, GetWindowRect, KillTimer,
    LoadCursorW, PostMessageW, SetCursor, SetTimer, SetWindowLongW, SetWindowPos, WindowFromPoint,
    GWL_EXSTYLE, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_IBEAM, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CHAR, WM_ERASEBKGND, WM_IME_STARTCOMPOSITION,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST,
    WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};

pub struct CanvasLayerBuffer {
    pub mem_dc: HDC,
    pub bitmap: HBITMAP,
    pub prev_bmp: HGDIOBJ,
    pub bits: *mut u8,
    pub byte_len: usize,
}

impl CanvasLayerBuffer {
    pub fn new(width: i32, height: i32) -> Option<Self> {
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

pub struct CanvasHost {
    pub hwnd: HWND,
    pub layer: CanvasLayerBuffer,
    pub static_bgra: Vec<u8>,
    timer_ms: u32,
    trace_cursor: Option<TraceCursor>,
    /// 后台描好的结果，等画布线程来取。
    traced: Arc<Mutex<Vec<TraceResult>>>,
}

pub fn create_canvas_host(bounds: PhysicalRect) -> Option<CanvasHost> {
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
        timer_ms: 0,
        trace_cursor: None,
        traced: Arc::default(),
    })
}

/// 描边工具点了或滑过一次：到后台截屏、找物体，结果经 `WM_TRACE_READY` 回传。
fn run_trace_job(hwnd: HWND) {
    let work = with_session(|st| {
        let traced = Arc::clone(&st.canvas.as_ref()?.traced);
        Some((st.ui.state.take_trace_job()?, st.ui.state.bounds, traced))
    });
    let Some((job, bounds, traced)) = work.flatten() else {
        return;
    };
    let raw = hwnd.0 as isize;
    din_core::background(move || {
        let hwnd = HWND(raw as *mut _);
        let result = job.run(|| capture_behind(hwnd, bounds));
        if let Ok(mut guard) = traced.lock() {
            guard.push(result);
        }
        unsafe {
            let _ = PostMessageW(hwnd, WM_TRACE_READY, WPARAM(0), LPARAM(0));
        }
    });
}

/// 截取画布下面的桌面。画布只在这一瞬间不让截，平时录屏和共享屏幕仍能看到标注。
fn capture_behind(canvas: HWND, bounds: PhysicalRect) -> Option<CapturedFrame> {
    // 连着点两下时，不能让前一次把后一次要藏的画布又放出来。
    static CAPTURING: Mutex<()> = Mutex::new(());
    let _one = CAPTURING.lock();
    let hidden = exclude_window_from_capture(canvas);
    if hidden {
        // 等合成器用新设置画过一帧。
        unsafe {
            let _ = DwmFlush();
            let _ = DwmFlush();
        }
    }
    let frame = Screen.capture_region(bounds);
    if hidden {
        include_window_in_capture(canvas);
    }
    frame
        .inspect_err(|err| warn!("failed to capture the desktop for tracing: {err}"))
        .ok()
}

fn on_trace_ready() {
    with_session(|st| {
        let results = {
            let canvas = st.canvas.as_ref()?;
            std::mem::take(&mut *canvas.traced.lock().ok()?)
        };
        for result in results {
            st.ui.state.finish_trace(result);
        }
        st.redraw_all();
        Some(())
    });
    show_trace_hint();
}

fn show_trace_hint() {
    if let Some(hint) = with_session(|st| st.ui.state.trace_hint.take()).flatten() {
        crate::toast::show_pill_toast(hint.to_string());
    }
}

pub fn destroy_canvas_host(canvas: Option<CanvasHost>) {
    if let Some(ch) = canvas {
        unsafe {
            if ch.timer_ms != 0 {
                let _ = KillTimer(ch.hwnd, TIMER_ANIM);
            }
            let _ = DestroyWindow(ch.hwnd);
        }
    }
}

/// 窗口所在显示器、整个虚拟桌面与所在屏缩放。画布按虚拟桌面建，一笔可跨屏。
pub fn monitor_for_window(hwnd: HWND) -> Option<(PhysicalRect, PhysicalRect, f32)> {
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
    let rects: Vec<PhysicalRect> = monitors.iter().map(|m| m.bounds).collect();
    let desktop = virtual_desktop_bounds(&rects).unwrap_or(mon.bounds);
    Some((mon.bounds, desktop, mon.scale_factor()))
}

pub fn sync_canvas_click_through(canvas_hwnd: HWND, toolbar_hwnd: HWND, click_through: bool) {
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

pub fn sync_anim_timer() {
    let action = with_session(|st| {
        let trace = !st.ui.state.click_through && st.ui.state.tool == DrawTool::Trace;
        let interval = if st.ui.needs_animation() {
            ANIM_INTERVAL_MS
        } else if trace {
            FRAME_MS
        } else {
            0
        };
        let canvas = st.canvas.as_mut()?;
        let changed = trace != canvas.trace_cursor.is_some();
        if changed {
            canvas.trace_cursor = trace.then(|| TraceCursor::new(st.ui.state.scale));
        }
        if !changed && interval == canvas.timer_ms {
            return None;
        }
        canvas.timer_ms = interval;
        Some((canvas.hwnd, interval, changed))
    });
    if let Some((hwnd, interval, changed)) = action.flatten() {
        unsafe {
            if interval > 0 {
                let _ = SetTimer(hwnd, TIMER_ANIM, interval, None);
            } else {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            // 快捷键切换工具时鼠标可能没动。命中测试会重入窗口过程，须在会话借用之外做。
            if changed {
                let p = super::cursor_pos();
                if WindowFromPoint(POINT { x: p.x, y: p.y }) == hwnd {
                    apply_canvas_cursor();
                }
            }
        }
    }
}

fn apply_canvas_cursor() -> bool {
    let toolbar = cursor_in_toolbar_rect();
    let (id, custom) = with_session(|st| {
        if toolbar || st.ui.state.click_through {
            return (IDC_ARROW, None);
        }
        match st.ui.state.tool {
            DrawTool::Text => (IDC_IBEAM, None),
            DrawTool::Trace => {
                let cursor = st.canvas.as_ref().and_then(|c| c.trace_cursor.as_ref());
                (IDC_CROSS, cursor.and_then(|c| c.frame(st.now_ms())))
            }
            _ => (IDC_CROSS, None),
        }
    })
    .unwrap_or((IDC_ARROW, None));
    unsafe {
        if let Some(cur) = custom.or_else(|| LoadCursorW(None, id).ok()) {
            SetCursor(cur);
            return true;
        }
    }
    false
}

pub unsafe extern "system" fn canvas_wnd_proc(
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
        WM_SETCURSOR if apply_canvas_cursor() => LRESULT(1),
        WM_LBUTTONDOWN => {
            // 命中测试已经让过工具坞。按消息里的位置起笔，别再查此刻的鼠标位置。
            let _ = SetCapture(hwnd);
            let _ = SetFocus(hwnd);
            with_session(|st| {
                let now_ms = st.now_ms();
                st.ui.state.begin_pointer(mouse_point(lparam), now_ms);
                if st.ui.state.tool != DrawTool::Trace {
                    st.redraw_all();
                }
            });
            sync_anim_timer();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if GetCapture() != hwnd && cursor_in_toolbar_rect() {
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
            let redraw = with_session(|st| st.ui.state.end_pointer_at(mouse_point(lparam)));
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            if redraw == Some(true) {
                with_session(|st| st.redraw_all());
            }
            run_trace_job(hwnd);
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
        WM_MOUSEWHEEL if cursor_in_toolbar_rect() => {
            on_dock_wheel(wparam);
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
            show_trace_hint();
            LRESULT(0)
        }
        WM_TRACE_READY => {
            on_trace_ready();
            run_trace_job(hwnd);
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
                if let Some(dot) = st.canvas.as_ref().and_then(|c| c.trace_cursor.as_ref()) {
                    dot.tick(now_ms);
                }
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
