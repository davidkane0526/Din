//! 标注样式图标。

use super::sdf::{
    rasterize_sdf, sd_arc, sd_circle, sd_quad_bezier, sd_rounded_box, sd_segment,
    sd_viewfinder_corners, stroke_half, Vec2,
};
use super::toolbar::draw_toolbar_icon_sized;
use super::{ui_icon_box_px, SW};
use crate::canvas::ToolKind;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_PI_2, PI};

// ============================================================================
// 二级样式条、长截图栏与录屏栏复用图标
// ============================================================================

/// 二级样式条：圆角矩形图标。
pub fn draw_shape_rect_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    draw_toolbar_icon_sized(
        surface,
        ToolbarAction::Tool(ToolKind::Shape),
        cx,
        cy,
        ui_icon_box_px(scale),
        color,
    );
}

/// 二级样式条：圆形/椭圆图标。
pub fn draw_shape_ellipse_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        sd_circle(p, Vec2::new(12.0, 12.0), 8.0).abs() - hs
    });
}

/// 二级样式条：圆角调整图标（右上精确圆弧 + 三边均匀精致圆点）。
pub fn draw_corner_radius_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW * 1.05);
    let dot_r = 1.05;
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 1. 右上角精确 90° 实线圆弧及短切线
        let arc_r = 6.2;
        let ac = Vec2::new(19.4 - arc_r, 4.6 + arc_r);
        let mut d = sd_arc(p, ac, arc_r, -FRAC_PI_2, FRAC_PI_2);
        d = d.min(sd_segment(
            p,
            Vec2::new(ac.x - 2.6, 4.6),
            Vec2::new(ac.x, 4.6),
        ));
        d = d.min(sd_segment(
            p,
            Vec2::new(19.4, ac.y),
            Vec2::new(19.4, ac.y + 2.6),
        ));
        let stroke = d - hs;

        // 2. 其余三边等距精致圆点
        let mut dots = f32::INFINITY;
        let x0 = 4.6;
        let y0 = 4.6;
        let span = 14.8;
        let step = span / 4.0;
        for i in 0..=4 {
            dots = dots.min(sd_circle(p, Vec2::new(x0, y0 + step * i as f32), dot_r));
        }
        for i in 1..=4 {
            dots = dots.min(sd_circle(
                p,
                Vec2::new(x0 + step * i as f32, y0 + span),
                dot_r,
            ));
        }
        dots = dots.min(sd_circle(p, Vec2::new(x0 + 3.2, y0), dot_r));
        dots = dots.min(sd_circle(p, Vec2::new(x0 + span, y0 + span - 3.2), dot_r));

        stroke.min(dots)
    });
}

/// 二级样式条：粗细 / 大小图标（3 条由细到粗的圆头横杠）。
pub fn draw_thickness_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let d1 = sd_segment(p, Vec2::new(4.2, 6.2), Vec2::new(19.8, 6.2)) - 0.75;
        let d2 = sd_segment(p, Vec2::new(4.2, 12.0), Vec2::new(19.8, 12.0)) - 1.25;
        let d3 = sd_segment(p, Vec2::new(4.2, 18.2), Vec2::new(19.8, 18.2)) - 1.85;
        d1.min(d2).min(d3)
    });
}

/// 二级样式条：加粗 `B` 矢量图标（与斜体、描边保持完全统一尺寸与基线）。
pub fn draw_text_bold_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, 2.2);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = sd_segment(p, Vec2::new(7.2, 5.2), Vec2::new(7.2, 18.8));
        d = d.min(sd_segment(p, Vec2::new(7.2, 5.2), Vec2::new(12.6, 5.2)));
        d = d.min(sd_arc(p, Vec2::new(12.6, 8.45), 3.25, -FRAC_PI_2, PI));
        d = d.min(sd_segment(p, Vec2::new(7.2, 11.7), Vec2::new(13.4, 11.7)));
        d = d.min(sd_arc(p, Vec2::new(13.4, 15.25), 3.55, -FRAC_PI_2, PI));
        d = d.min(sd_segment(p, Vec2::new(7.2, 18.8), Vec2::new(13.4, 18.8)));
        d - hs
    });
}

/// 二级样式条：斜体 `I` 矢量图标。
pub fn draw_text_italic_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = sd_segment(p, Vec2::new(9.6, 5.2), Vec2::new(16.6, 5.2));
        d = d.min(sd_segment(p, Vec2::new(7.4, 18.8), Vec2::new(14.4, 18.8)));
        d = d.min(sd_segment(p, Vec2::new(13.1, 5.2), Vec2::new(10.9, 18.8)));
        d - hs
    });
}

/// 二级样式条：文字描边图标（精致圆角外轮廓框 + 居中锐利几何字母 `A`，与 `B`、`I` 风格统一清晰）。
pub fn draw_text_outline_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs_frame = stroke_half(box_px, 1.45);
    let hs_letter = stroke_half(box_px, 1.72);
    let frame_color = Rgba::new(
        color.r,
        color.g,
        color.b,
        (color.a as f32 * 0.62).round() as u8,
    );
    // 外层圆角描边轮廓框
    rasterize_sdf(surface, cx, cy, box_px, frame_color, |p| {
        sd_rounded_box(p, Vec2::new(12.0, 12.0), 8.2, 8.2, 3.6).abs() - hs_frame
    });
    // 居中利落几何字母 A
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let apex = Vec2::new(12.0, 7.2);
        let bl = Vec2::new(8.2, 16.6);
        let br = Vec2::new(15.8, 16.6);
        let mut d = sd_segment(p, apex, bl);
        d = d.min(sd_segment(p, apex, br));
        d = d.min(sd_segment(p, Vec2::new(9.5, 13.8), Vec2::new(14.5, 13.8)));
        d - hs_letter
    });
}

/// 二级样式条：透明度图标（半实半空圆形，直观表示不透明度）。
pub fn draw_opacity_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, 1.65);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let c = Vec2::new(12.0, 12.0);
        let ring = sd_circle(p, c, 7.2).abs() - hs;
        let right_half = sd_circle(p, c, 7.2).max(12.0 - p.x);
        ring.min(right_half)
    });
}

/// 二级样式条：水印平铺间距图标（四角小方格网格）。
pub fn draw_spacing_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, 1.55);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = f32::INFINITY;
        for &ox in &[7.6f32, 16.4] {
            for &oy in &[7.6f32, 16.4] {
                d = d.min(sd_rounded_box(p, Vec2::new(ox, oy), 2.5, 2.5, 0.9).abs() - hs);
            }
        }
        d
    });
}

/// 二级样式条：矩形框选模式图标（四角圆角取景框 + 居中虚线短边）。
pub fn draw_mode_rect_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = sd_viewfinder_corners(p, 7.4, 4.2, 2.0);
        // 四边中点微短点，强化“区域框选”语义
        d = d.min(sd_segment(p, Vec2::new(11.3, 4.6), Vec2::new(12.7, 4.6)));
        d = d.min(sd_segment(p, Vec2::new(11.3, 19.4), Vec2::new(12.7, 19.4)));
        d = d.min(sd_segment(p, Vec2::new(4.6, 11.3), Vec2::new(4.6, 12.7)));
        d = d.min(sd_segment(p, Vec2::new(19.4, 11.3), Vec2::new(19.4, 12.7)));
        d - hs
    });
}

/// 二级样式条：自由笔刷涂抹模式图标（柔和流畅的 S 形贝塞尔笔迹）。
pub fn draw_mode_brush_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW * 1.05);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let d1 = sd_quad_bezier(
            p,
            Vec2::new(4.2, 16.2),
            Vec2::new(7.4, 4.4),
            Vec2::new(12.0, 12.0),
        );
        let d2 = sd_quad_bezier(
            p,
            Vec2::new(12.0, 12.0),
            Vec2::new(16.6, 19.6),
            Vec2::new(19.8, 7.8),
        );
        d1.min(d2) - hs
    });
}
