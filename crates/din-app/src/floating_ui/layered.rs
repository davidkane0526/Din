//! 分层窗口的上屏。

use super::hollow_frame::rgba_to_colorref;
use super::system::{exclude_window_from_capture, window_scale_factor};
use crate::render::Surface;
use crate::text::{FontSet, TextRun};
use crate::theme::TOOLBAR_BORDER;
use din_core::PhysicalRect;
use din_ui_core::popover::{rasterize_popover_menu, PopoverMenuSpec, PopoverPlacement};
use din_ui_core::window::FloatingWindow;
use std::mem::size_of;
use std::ptr::null_mut;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateRoundRectRgn, DeleteDC, DeleteObject,
    GetDC, ReleaseDC, SelectObject, SetWindowRgn, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HDC, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

/// 将自绘 BGRA 像素缓冲与 ClearType 文本合成为双缓冲并一次性贴到目标 DC（无闪烁）。
pub(crate) fn blit_surface_with_texts(
    hdc: HDC,
    width: i32,
    height: i32,
    bgra: &[u8],
    fonts: &FontSet,
    texts: &[TextRun],
) {
    blit_surface_with_overlay_mode(hdc, width, height, bgra, fonts, texts, false, |_, _| {});
}

/// 按窗口是否启用透明合成选择 ClearType（纯色）或预乘灰度抗锯齿（毛玻璃）贴图模式。
pub(crate) fn blit_surface_with_texts_mode(
    hdc: HDC,
    width: i32,
    height: i32,
    bgra: &[u8],
    fonts: &FontSet,
    texts: &[TextRun],
    translucent: bool,
) {
    blit_surface_with_overlay_mode(
        hdc,
        width,
        height,
        bgra,
        fonts,
        texts,
        translucent,
        |_, _| {},
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_surface_with_overlay_mode<F>(
    hdc: HDC,
    width: i32,
    height: i32,
    bgra: &[u8],
    fonts: &FontSet,
    base_texts: &[TextRun],
    translucent: bool,
    draw_overlay: F,
) where
    F: FnOnce(&mut Surface<'_>, &mut Vec<TextRun>),
{
    if width <= 0 || height <= 0 {
        return;
    }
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
        let mem_dc = CreateCompatibleDC(hdc);
        if mem_dc.is_invalid() {
            return;
        }
        let mut bits = null_mut();
        if let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let prev = SelectObject(mem_dc, bitmap);
            let byte_len = (width as usize) * (height as usize) * 4;
            if bgra.len() >= byte_len && !bits.is_null() {
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, byte_len);
                dst.copy_from_slice(&bgra[..byte_len]);
                if translucent {
                    fonts.draw_runs_premultiplied(mem_dc, base_texts);
                } else {
                    fonts.draw_runs(mem_dc, base_texts);
                }

                let mut overlay_texts = Vec::new();
                {
                    let mut overlay_surface = if translucent {
                        Surface::new_premultiplied(width as usize, height as usize, dst)
                    } else {
                        Surface::new(width as usize, height as usize, dst)
                    };
                    draw_overlay(&mut overlay_surface, &mut overlay_texts);
                }
                if translucent {
                    fonts.draw_runs_premultiplied(mem_dc, &overlay_texts);
                } else {
                    fonts.draw_runs(mem_dc, &overlay_texts);
                }
            }
            if crate::ui_snapshot::enabled() && bgra.len() >= byte_len && !bits.is_null() {
                let dst = std::slice::from_raw_parts(bits as *const u8, byte_len);
                crate::ui_snapshot::dump(
                    windows::Win32::Graphics::Gdi::WindowFromDC(hdc),
                    width,
                    height,
                    dst,
                    translucent,
                );
            }
            let _ = BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, prev);
            let _ = DeleteObject(bitmap);
        }
        let _ = DeleteDC(mem_dc);
    }
}

/// `HWND` 上的悬浮窗口操作。
pub(crate) struct Win32Window(pub HWND);

impl FloatingWindow for Win32Window {
    fn scale_factor(&self) -> f32 {
        window_scale_factor(self.0)
    }

    fn present(
        &self,
        pos: Option<(i32, i32)>,
        (width, height): (i32, i32),
        premul_bgra: &[u8],
        fonts: &FontSet,
        texts: &[TextRun],
    ) {
        update_layered(self.0, pos, width, height, premul_bgra, fonts, texts);
    }

    fn exclude_from_capture(&self) -> bool {
        exclude_window_from_capture(self.0)
    }
}

/// 将预乘 BGRA 像素缓冲与预乘灰度文本原子提交至 `WS_EX_LAYERED` 悬浮窗口。
///
/// 当 `pos` 为 `None` 时保持窗口当前位置不变（避免中断用户拖拽 `HTCAPTION`）。
pub fn update_layered(
    hwnd: HWND,
    pos: Option<(i32, i32)>,
    width: i32,
    height: i32,
    premul_bgra: &[u8],
    fonts: &FontSet,
    texts: &[TextRun],
) {
    if hwnd.0.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let byte_len = (width as usize) * (height as usize) * 4;
    if premul_bgra.len() < byte_len {
        return;
    }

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
        if screen_dc.is_invalid() {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if !mem_dc.is_invalid() {
            let mut bits = null_mut();
            if let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                let prev = SelectObject(mem_dc, bitmap);
                if !bits.is_null() {
                    let dst = std::slice::from_raw_parts_mut(bits as *mut u8, byte_len);
                    dst.copy_from_slice(&premul_bgra[..byte_len]);
                    if !texts.is_empty() {
                        fonts.draw_runs_premultiplied(mem_dc, texts);
                    }
                    crate::ui_snapshot::dump(hwnd, width, height, dst, true);
                }

                let pt_dst_val = pos.map(|(x, y)| POINT { x, y });
                let size = SIZE {
                    cx: width,
                    cy: height,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    None,
                    pt_dst_val.as_ref().map(std::ptr::from_ref),
                    Some(&size),
                    mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );

                SelectObject(mem_dc, prev);
                let _ = DeleteObject(bitmap);
            }
            let _ = DeleteDC(mem_dc);
        }
        ReleaseDC(None, screen_dc);
    }
}

/// 为独立悬浮工具栏/弹层窗口启用 Win11 原生 DWM 抗锯齿圆角与柔和投影；旧版系统自动回退圆角区域裁剪。
pub(crate) fn apply_rounded_window_region(hwnd: HWND, width: i32, height: i32, radius: i32) {
    unsafe {
        let pref = DWMWCP_ROUND;
        let dwm_ok = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const _) as *const _,
            size_of::<u32>() as u32,
        )
        .is_ok();
        if dwm_ok {
            let border = rgba_to_colorref(TOOLBAR_BORDER);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&border as *const _) as *const _,
                size_of::<u32>() as u32,
            );
            return;
        }
        let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, rgn, true);
        }
    }
}

/// 将预乘 BGRA 表面与 ClearType 文本合成为透明分层窗口，支持抗锯齿箭头与柔和投影。
pub(crate) fn present_layered_surface_with_texts(
    hwnd: HWND,
    bounds: PhysicalRect,
    premul_bgra: &[u8],
    alpha_plane: &[u8],
    fonts: &FontSet,
    texts: &[TextRun],
) {
    let width = bounds.width as i32;
    let height = bounds.height as i32;
    if width <= 0 || height <= 0 {
        return;
    }
    let pixel_count = (width as usize) * (height as usize);
    let byte_len = pixel_count * 4;
    if premul_bgra.len() < byte_len || alpha_plane.len() < pixel_count {
        return;
    }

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
        if screen_dc.is_invalid() {
            return;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if !mem_dc.is_invalid() {
            let mut bits = null_mut();
            if let Ok(bitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                let prev = SelectObject(mem_dc, bitmap);
                if !bits.is_null() {
                    let dst = std::slice::from_raw_parts_mut(bits as *mut u8, byte_len);
                    dst.copy_from_slice(&premul_bgra[..byte_len]);
                    fonts.draw_runs(mem_dc, texts);
                    // GDI 文本绘制会将触及像素的 Alpha 清零，需按原 Alpha 平面恢复（文本均位于不透明卡片内）
                    for (px, &a) in dst.as_chunks_mut::<4>().0.iter_mut().zip(alpha_plane) {
                        px[3] = a;
                    }
                    crate::ui_snapshot::dump(hwnd, width, height, dst, true);
                }

                let pt_dst = POINT {
                    x: bounds.x,
                    y: bounds.y,
                };
                let size = SIZE {
                    cx: width,
                    cy: height,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    None,
                    Some(&pt_dst),
                    Some(&size),
                    mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );

                SelectObject(mem_dc, prev);
                let _ = DeleteObject(bitmap);
            }
            let _ = DeleteDC(mem_dc);
        }
        ReleaseDC(None, screen_dc);
    }
}

/// 渲染并原子提交带指向箭头的圆角选项弹窗（供录屏延迟、帧率等菜单共用），随深浅主题自适应。
pub(crate) fn render_popover_menu_layered(
    hwnd: HWND,
    placement: &PopoverPlacement,
    spec: &PopoverMenuSpec<'_>,
    fonts: &FontSet,
    scale: f32,
) {
    let (bgra, alpha_plane, texts) = rasterize_popover_menu(placement, spec, scale);
    present_layered_surface_with_texts(
        hwnd,
        PhysicalRect::new(
            placement.win_x,
            placement.win_y,
            placement.win_w.max(0) as u32,
            placement.win_h.max(0) as u32,
        ),
        &bgra,
        &alpha_plane,
        fonts,
        &texts,
    );
}
