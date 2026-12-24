//! 录屏与长截图的空心边框。

use din_core::{PhysicalRect, Rgba};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRectRgn, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
    InvalidateRect, SetWindowRgn, PAINTSTRUCT, RGN_DIFF, RGN_ERROR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, ShowWindow, CS_HREDRAW,
    CS_VREDRAW, HTTRANSPARENT, SW_SHOWNOACTIVATE, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

pub const HOLLOW_FRAME_CLASS: windows::core::PCWSTR = w!("Din.HollowFrameWindow");

/// 镂空且鼠标穿透的置顶选区边框窗口，供长截图与区域录屏共用。
pub(crate) struct HollowFrameWindow {
    pub hwnd: HWND,
}

thread_local! {
    pub static FRAME_COLORS: RefCell<HashMap<isize, u32>> = RefCell::new(HashMap::new());
}

pub fn rgba_to_colorref(c: Rgba) -> u32 {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
}

impl HollowFrameWindow {
    pub(crate) fn new(
        rect: PhysicalRect,
        border_color: Rgba,
    ) -> Result<Self, windows::core::Error> {
        let hinstance = unsafe { GetModuleHandleW(None)? };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(hollow_frame_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: HOLLOW_FRAME_CLASS,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let pad = 3;
        let win_w = rect.width as i32 + pad * 2;
        let win_h = rect.height as i32 + pad * 2;
        // 使用真实镂空 HRGN（外框减内框）替代覆盖整块选区的 WS_EX_LAYERED + LWA_COLORKEY：
        // 1. 选区内部不归属本窗口，彻底避免 Win10 下 BitBlt/WDA_EXCLUDEFROMCAPTURE 把选区涂黑；
        // 2. 选区内部点击、鼠标滚轮与 WindowFromPoint 探测 100% 直达底层目标窗口。
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                HOLLOW_FRAME_CLASS,
                w!(""),
                WS_POPUP,
                rect.x - pad,
                rect.y - pad,
                win_w,
                win_h,
                None,
                None,
                hinstance,
                None,
            )?
        };

        FRAME_COLORS.with(|map| {
            map.borrow_mut()
                .insert(hwnd.0 as isize, rgba_to_colorref(border_color));
        });

        unsafe {
            let outer = CreateRectRgn(0, 0, win_w, win_h);
            let inner = CreateRectRgn(pad, pad, win_w - pad, win_h - pad);
            if !outer.is_invalid() && !inner.is_invalid() {
                let kind = CombineRgn(outer, outer, inner, RGN_DIFF);
                let _ = DeleteObject(inner);
                if kind != RGN_ERROR && SetWindowRgn(hwnd, outer, true) != 0 {
                    // SetWindowRgn 成功后系统接管 outer 句柄生命周期，禁止再次 DeleteObject。
                } else {
                    let _ = DeleteObject(outer);
                }
            } else {
                if !outer.is_invalid() {
                    let _ = DeleteObject(outer);
                }
                if !inner.is_invalid() {
                    let _ = DeleteObject(inner);
                }
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(Self { hwnd })
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub(crate) fn set_color(&self, border_color: Rgba) {
        FRAME_COLORS.with(|map| {
            map.borrow_mut()
                .insert(self.hwnd.0 as isize, rgba_to_colorref(border_color));
        });
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }
}

impl Drop for HollowFrameWindow {
    fn drop(&mut self) {
        FRAME_COLORS.with(|map| {
            map.borrow_mut().remove(&(self.hwnd.0 as isize));
        });
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub unsafe extern "system" fn hollow_frame_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let color = FRAME_COLORS.with(|map| {
                map.borrow()
                    .get(&(hwnd.0 as isize))
                    .copied()
                    .unwrap_or(0x00FF_8925)
            });
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(hdc, &ps.rcPaint, brush);
            let _ = DeleteObject(brush);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
