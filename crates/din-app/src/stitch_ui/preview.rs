//! 拼接预览窗。

use super::{StitchSessionState, ACTIVE_STITCH};
use crate::floating_ui::blit_surface_with_texts;
use din_ui_core::stitch::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, HDC, PAINTSTRUCT};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, WM_ERASEBKGND, WM_PAINT,
};

pub fn sync_preview_window(state: &mut StitchSessionState) {
    let (nx, ny, nw, nh) = state.preview.desired_rect(
        state.stitcher.total_width(),
        state.stitcher.total_height(),
        state.layout.m.scale,
    );
    if nx != state.preview.x
        || ny != state.preview.y
        || nw != state.preview.width
        || nh != state.preview.height
    {
        state.preview.x = nx;
        state.preview.y = ny;
        state.preview.width = nw;
        state.preview.height = nh;
        unsafe {
            let _ = SetWindowPos(
                state.preview_hwnd,
                HWND_TOPMOST,
                nx,
                ny,
                nw,
                nh,
                SWP_NOACTIVATE,
            );
        }
    }
    unsafe {
        let _ = InvalidateRect(state.preview_hwnd, None, false);
    }
}

pub fn render_preview_window(state: &mut StitchSessionState, hdc: HDC) {
    let (w, h) = (state.preview.width, state.preview.height);
    let byte_len = (w as usize) * (h as usize) * 4;
    if state.preview_bgra.len() < byte_len {
        state.preview_bgra.resize(byte_len, 0);
    }
    let bgra = &mut state.preview_bgra[..byte_len];
    rasterize_preview(bgra, &state.preview, &state.stitcher, state.layout.m.scale);
    blit_surface_with_texts(hdc, w, h, bgra, &state.fonts, &[]);
}

pub unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            ACTIVE_STITCH.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut() {
                    render_preview_window(state, hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
