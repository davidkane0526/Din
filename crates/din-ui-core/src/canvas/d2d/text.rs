//! 文字与序号。

use super::super::WHITE;
use super::rgba_to_d2d;
use crate::text::create_canvas_text_layout;
use din_core::{PhysicalPoint, Rgba};
use std::f32::consts::TAU;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

/// Direct2D 直接渲染画布标注文字：
/// - 无描边：直接合成到底图，利用 DirectWrite 原生伽马抗锯齿，零发糊灰边；
/// - 带描边：通过 `PushLayer` 统一透明度层 + 16 向亚像素圆周偏置绘制丝滑圆润外描边，再叠加锐利正文。
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_text_d2d(
    dwrite: &IDWriteFactory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    set_text_mode: &dyn Fn(f32),
    pos: PhysicalPoint,
    text: &str,
    color: Rgba,
    font_size: u32,
    bold: bool,
    italic: bool,
    outline: bool,
    origin: PhysicalPoint,
) {
    if text.is_empty() {
        return;
    }
    let font_px = font_size.max(10) as f32;
    let Some((layout, left, top, _, _)) =
        create_canvas_text_layout(dwrite, text, font_px, bold, italic)
    else {
        return;
    };
    let overhang = layout.GetOverhangMetrics().unwrap_or_default();
    let pad_left = overhang.left.max(0.0).ceil() + 2.0;
    let pad_top = overhang.top.max(0.0).ceil() + 2.0;
    let draw_x = ((pos.x - origin.x) as f32 + pad_left - left).round();
    let draw_y = ((pos.y - origin.y) as f32 + pad_top - top).round();

    set_text_mode(font_px);

    if outline {
        let halo_rgb = if color == WHITE {
            Rgba::new(0x18, 0x1A, 0x20, 0xFF)
        } else {
            Rgba::new(0xFF, 0xFF, 0xFF, 0xFF)
        };
        let r = (font_px * 0.055).clamp(1.2, 3.0);
        let layer_params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F {
                left: f32::NEG_INFINITY,
                top: f32::NEG_INFINITY,
                right: f32::INFINITY,
                bottom: f32::INFINITY,
            },
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 0.92 * (color.a as f32 / 255.0),
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        dc_rt.PushLayer(&layer_params, None);
        brush.SetColor(&rgba_to_d2d(halo_rgb));
        const SAMPLES: usize = 16;
        for i in 0..SAMPLES {
            let ang = TAU * (i as f32 / SAMPLES as f32);
            dc_rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: draw_x + ang.cos() * r,
                    y: draw_y + ang.sin() * r,
                },
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        dc_rt.PopLayer();
    }

    brush.SetColor(&rgba_to_d2d(color));
    dc_rt.DrawTextLayout(
        D2D_POINT_2F {
            x: draw_x,
            y: draw_y,
        },
        &layout,
        brush,
        D2D1_DRAW_TEXT_OPTIONS_NONE,
    );
}
