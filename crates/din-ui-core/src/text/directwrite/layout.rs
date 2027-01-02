//! 标注文字的排版、测量与遮罩。

use super::super::{fallback_estimate_width, TextAlign, TextStyle};
use super::engine::{end_draw, with_dwrite};
use super::rgba_to_d2d;
use crate::theme::FONT_UI_FAMILY;
use din_core::{PhysicalRect, Rgba};
use std::mem::size_of;
use std::ptr::null_mut;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextLayout, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};

/// 供矢量标注画布复用的线程级 Direct2D / DirectWrite 上下文入口（自动恢复 UI ClearType 状态）。
pub(crate) fn with_canvas_d2d<R>(
    f: impl FnOnce(
        &ID2D1Factory,
        &IDWriteFactory,
        &ID2D1DCRenderTarget,
        &ID2D1SolidColorBrush,
        &dyn Fn(f32),
    ) -> R,
) -> Option<R> {
    with_dwrite(|eng| {
        let set_text_mode = |font_px: f32| unsafe {
            eng.apply_canvas_text_mode(font_px);
        };
        let out = f(
            &eng.d2d,
            &eng.dwrite,
            &eng.dc_rt,
            &eng.brush,
            &set_text_mode,
        );
        unsafe {
            eng.apply_ui_text_mode();
        }
        out
    })
}

/// 为画布标注文字（文本/序号）创建单行 DirectWrite 文本布局及准确排版度量。
pub(crate) fn create_canvas_text_layout(
    dwrite: &IDWriteFactory,
    text: &str,
    font_px: f32,
    bold: bool,
    italic: bool,
) -> Option<(IDWriteTextLayout, f32, f32, f32, f32)> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return None;
    }
    let wide_family: Vec<u16> = FONT_UI_FAMILY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let fmt = dwrite
            .CreateTextFormat(
                PCWSTR(wide_family.as_ptr()),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                font_px.max(10.0),
                w!("zh-CN"),
            )
            .ok()?;
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let layout = dwrite.CreateTextLayout(&wide, &fmt, 4096.0, 1024.0).ok()?;
        let mut metrics = Default::default();
        layout.GetMetrics(&mut metrics).ok()?;
        let text_w = metrics.widthIncludingTrailingWhitespace.max(metrics.width);
        let text_h = metrics.height;
        Some((layout, metrics.left, metrics.top, text_w, text_h))
    }
}

/// 使用 DirectWrite 精确测量单行 UI 文本的物理像素宽度（含线程级缓存，热路径零开销）。
/// 行盒高与基线位置（物理 px），来自字体 metrics；取不到时 `None` 走比例回退。
pub fn line_metrics(style: TextStyle, scale: f32) -> Option<(f32, f32)> {
    with_dwrite(|eng| eng.line_metrics(style, scale)).flatten()
}

/// 实测墨迹上下界与基线（见 `text::ink_center_correction`）。
pub fn ink_bounds_y(
    text: &str,
    style: TextStyle,
    scale: f32,
    box_height: i32,
) -> Option<(f32, f32, f32)> {
    with_dwrite(|eng| eng.ink_bounds_y(text, style, scale, box_height)).flatten()
}

pub fn measure_text_width(text: &str, style: TextStyle, scale: f32) -> f32 {
    with_dwrite(|eng| eng.measure_width(text, style, scale))
        .unwrap_or_else(|| fallback_estimate_width(text, scale))
}

/// 借助 DirectWrite 离屏灰度抗锯齿渲染中文/英文/序号遮罩，彻底避免 ClearType 子像素彩边膨胀发胖。
pub fn rasterize_text_mask(
    text: &str,
    font_px: i32,
    bold: bool,
    italic: bool,
    centered: bool,
) -> Option<(Vec<u8>, usize, usize)> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return None;
    }

    with_dwrite(|eng| unsafe {
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let fmt = eng.create_format(
            FONT_UI_FAMILY,
            font_px.max(10) as f32,
            weight,
            italic,
            TextAlign::Left,
            false,
        )?;
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let layout = eng
            .dwrite
            .CreateTextLayout(&wide, &fmt, 4096.0, 1024.0)
            .ok()?;
        let mut metrics = Default::default();
        layout.GetMetrics(&mut metrics).ok()?;
        let overhang = layout.GetOverhangMetrics().unwrap_or_default();

        let pad_left = overhang.left.max(0.0).ceil() as i32 + 2;
        let pad_top = overhang.top.max(0.0).ceil() as i32 + 2;
        let pad_right =
            overhang.right.max(0.0).ceil() as i32 + if italic { (font_px / 4).max(4) } else { 3 };
        let pad_bottom = overhang.bottom.max(0.0).ceil() as i32 + 2;

        let text_w = metrics
            .widthIncludingTrailingWhitespace
            .max(metrics.width)
            .ceil() as i32;
        let text_h = metrics.height.ceil() as i32;
        let w = (text_w + pad_left + pad_right).clamp(4, 2048);
        let h = (text_h + pad_top + pad_bottom).clamp(4, 512);

        let dc = CreateCompatibleDC(HDC::default());
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits = null_mut();
        let result = if let Ok(bmp) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            let prev_bmp = SelectObject(dc, bmp);
            let slice = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            // 填充不透明纯黑底，配合 DirectWrite 灰度抗锯齿输出严格相等的 R=G=B 覆盖率。
            for px in slice.as_chunks_mut::<4>().0 {
                *px = [0, 0, 0, 255];
            }

            let subrect = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let ok = eng.dc_rt.BindDC(dc, &subrect).is_ok();
            if ok {
                eng.apply_mask_text_mode();
                eng.dc_rt.BeginDraw();
                eng.brush.SetColor(&D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                });
                let draw_x = if centered {
                    (((w - text_w) as f32 * 0.5) - metrics.left).round()
                } else {
                    (pad_left as f32 - metrics.left).round()
                };
                let draw_y = if centered {
                    (((h - text_h) as f32 * 0.5) - metrics.top).round()
                } else {
                    (pad_top as f32 - metrics.top).round()
                };
                eng.dc_rt.DrawTextLayout(
                    D2D_POINT_2F {
                        x: draw_x,
                        y: draw_y,
                    },
                    &layout,
                    &eng.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
                end_draw(&eng.dc_rt);
                eng.apply_ui_text_mode();
            }

            let mut mask = vec![0u8; (w * h) as usize];
            for (dst, &[b, g, r, _]) in mask.iter_mut().zip(slice.as_chunks::<4>().0.iter()) {
                // 灰度抗锯齿下 R==G==B，取亮度均值保持完全平滑抗锯齿。
                *dst = ((r as u32 + g as u32 * 2 + b as u32) >> 2) as u8;
            }

            SelectObject(dc, prev_bmp);
            let _ = DeleteObject(bmp);
            Some((mask, w as usize, h as usize))
        } else {
            None
        };

        let _ = DeleteDC(dc);
        result
    })
    .flatten()
}

/// 测量单行文本输入光标 `|` 视觉中心相对 `rasterize_text_mask` 掩码左上角的像素偏移 `(cx, cy)`，
/// 使鼠标 `IDC_IBEAM` 热点与画布内文字输入光标 `|` 精准对齐，避免纵向偏移。
pub fn measure_text_caret_offset(font_px: i32, bold: bool, italic: bool) -> (i32, i32) {
    let px = font_px.max(10);
    if let Some(Some(cached)) =
        with_dwrite(|eng| eng.caret_offset_cache.get(&(px, bold, italic)).copied())
    {
        return cached;
    }
    let offset = if let Some((mask, mw, mh)) = rasterize_text_mask("|", px, bold, italic, false) {
        let mut min_x = mw;
        let mut max_x = 0usize;
        let mut min_y = mh;
        let mut max_y = 0usize;
        for y in 0..mh {
            let row = y * mw;
            for x in 0..mw {
                if mask[row + x] > 16 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if min_x <= max_x && min_y <= max_y {
            (
                ((min_x + max_x) as f32 * 0.5).round() as i32,
                ((min_y + max_y) as f32 * 0.5).round() as i32,
            )
        } else {
            (2, (mh as f32 * 0.5).round() as i32)
        }
    } else {
        (2, (px as f32 * 0.68).round() as i32)
    };
    let _ = with_dwrite(|eng| {
        if eng.caret_offset_cache.len() >= 64 {
            eng.caret_offset_cache.clear();
        }
        eng.caret_offset_cache.insert((px, bold, italic), offset);
    });
    offset
}

/// 使用 DirectWrite 测量多行自动换行卡片文本的精确边界尺寸（供文本/颜色贴图卡片使用）。
pub fn measure_multiline_text(
    text: &str,
    max_width: f32,
    font_px: f32,
    semibold: bool,
) -> (i32, i32) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return (0, font_px.ceil() as i32);
    }
    with_dwrite(|eng| unsafe {
        let weight = if semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let fmt = eng.create_format(
            FONT_UI_FAMILY,
            font_px,
            weight,
            false,
            TextAlign::Left,
            true,
        )?;
        let layout = eng
            .dwrite
            .CreateTextLayout(&wide, &fmt, max_width.max(32.0), 4096.0)
            .ok()?;
        let mut metrics = Default::default();
        layout.GetMetrics(&mut metrics).ok()?;
        Some((
            metrics
                .widthIncludingTrailingWhitespace
                .max(metrics.width)
                .ceil() as i32,
            metrics.height.ceil() as i32,
        ))
    })
    .flatten()
    .unwrap_or((max_width as i32, (font_px * 1.4).ceil() as i32))
}

/// 使用 DirectWrite 在给定 32 位内存 DC 上绘制多行自动换行卡片文本。
pub fn draw_multiline_text(
    hdc: HDC,
    rect: PhysicalRect,
    text: &str,
    font_px: f32,
    semibold: bool,
    color: Rgba,
) {
    let left = rect.x;
    let top = rect.y;
    let right = rect.right();
    let bottom = rect.bottom();
    if text.is_empty() || right <= left || bottom <= top {
        return;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let _ = with_dwrite(|eng| unsafe {
        let weight = if semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let Some(fmt) = eng.create_format(
            FONT_UI_FAMILY,
            font_px,
            weight,
            false,
            TextAlign::Left,
            true,
        ) else {
            return;
        };
        let subrect = RECT {
            left,
            top,
            right,
            bottom,
        };
        if eng.dc_rt.BindDC(hdc, &subrect).is_err() {
            return;
        }
        eng.apply_ui_text_mode();
        eng.dc_rt.BeginDraw();
        eng.brush.SetColor(&rgba_to_d2d(color));
        let layout_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: (right - left) as f32,
            bottom: (bottom - top) as f32,
        };
        eng.dc_rt.DrawText(
            &wide,
            &fmt,
            &layout_rect,
            &eng.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        end_draw(&eng.dc_rt);
    });
}
