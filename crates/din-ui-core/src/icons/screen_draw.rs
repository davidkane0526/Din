//! 桌面画笔图标。

use super::sdf::{
    rasterize_sdf, sd_circle, sd_rounded_box, sd_segment, sd_triangle_filled, stroke_half, Vec2,
};
use super::{SW, SW_DETAIL};
use crate::surface::Surface;
use din_core::Rgba;

/// 鼠标指针（用于屏幕画笔「鼠标穿透」切换）。
pub fn draw_cursor_pointer_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let a = Vec2::new(6.2, 4.2);
        let b = Vec2::new(6.2, 17.6);
        let c = Vec2::new(10.0, 14.2);
        let d = Vec2::new(17.2, 13.4);
        let body = sd_triangle_filled(p, a, b, c)
            .min(sd_triangle_filled(p, a, c, d))
            .abs()
            - hs;
        let tail = sd_segment(p, Vec2::new(11.0, 14.2), Vec2::new(14.5, 20.0)) - hs;
        body.min(tail)
    });
}

/// 荧光笔（斜切宽笔头 + 底部高亮横线）。
pub fn draw_highlighter_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let q = p.to_diag45(Vec2::new(12.2, 10.6));
        let barrel = sd_rounded_box(q, Vec2::new(0.6, 0.0), 5.0, 2.3, 0.9).abs() - hs * 0.92;
        let nib = sd_segment(p, Vec2::new(6.8, 13.6), Vec2::new(5.2, 16.4)) - hs * 0.92;
        let base_line = sd_segment(p, Vec2::new(4.6, 19.2), Vec2::new(19.4, 19.2)) - hs;
        barrel.min(nib).min(base_line)
    });
}

/// 激光渐隐笔（发光核心点 + 四向射线）。
pub fn draw_laser_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let dot = sd_circle(p, Vec2::new(12.0, 12.0), 2.5);
        let ring = sd_circle(p, Vec2::new(12.0, 12.0), 5.2).abs() - hs * 0.8;
        let r1 = sd_segment(p, Vec2::new(12.0, 4.0), Vec2::new(12.0, 6.2)) - hs;
        let r2 = sd_segment(p, Vec2::new(12.0, 17.8), Vec2::new(12.0, 20.0)) - hs;
        let r3 = sd_segment(p, Vec2::new(4.0, 12.0), Vec2::new(6.2, 12.0)) - hs;
        let r4 = sd_segment(p, Vec2::new(17.8, 12.0), Vec2::new(20.0, 12.0)) - hs;
        dot.min(ring).min(r1).min(r2).min(r3).min(r4)
    });
}

/// 白板 / 黑板切换图标（展示画板框 + 支架）。
pub fn draw_board_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let frame = sd_rounded_box(p, Vec2::new(12.0, 10.2), 7.4, 5.2, 1.4).abs() - hs;
        let top_hook = sd_segment(p, Vec2::new(12.0, 3.6), Vec2::new(12.0, 5.0)) - hs;
        let leg_l = sd_segment(p, Vec2::new(9.2, 15.6), Vec2::new(6.8, 20.0)) - hs;
        let leg_r = sd_segment(p, Vec2::new(14.8, 15.6), Vec2::new(17.2, 20.0)) - hs;
        frame.min(top_hook).min(leg_l).min(leg_r)
    });
}

/// 聚光灯图标（中心高亮圆 + 外圈聚焦环）。
pub fn draw_spotlight_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let outer = sd_circle(p, Vec2::new(12.0, 12.0), 7.6).abs() - hs;
        let inner = sd_circle(p, Vec2::new(12.0, 12.0), 3.3);
        outer.min(inner)
    });
}

/// 清空画布垃圾桶图标。
pub fn draw_trash_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let lid = sd_segment(p, Vec2::new(5.2, 7.2), Vec2::new(18.8, 7.2)) - hs;
        let handle = sd_rounded_box(p, Vec2::new(12.0, 5.6), 2.2, 1.4, 0.7).abs() - hs * 0.85;
        let body = sd_rounded_box(p, Vec2::new(12.0, 13.4), 5.0, 6.0, 1.4).abs() - hs;
        let l1 = sd_segment(p, Vec2::new(10.2, 10.6), Vec2::new(10.2, 16.2)) - hs * 0.85;
        let l2 = sd_segment(p, Vec2::new(13.8, 10.6), Vec2::new(13.8, 16.2)) - hs * 0.85;
        lid.min(handle).min(body).min(l1).min(l2)
    });
}

/// 直线图标（45° 斜线，供屏幕画笔默认图形使用）。
pub fn draw_line_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        sd_segment(p, Vec2::new(5.5, 18.5), Vec2::new(18.5, 5.5)) - hs
    });
}

/// 椭圆图标（扁平横向椭圆，与正圆形图标明确区分）。
pub fn draw_oval_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    let rx = 8.8f32;
    let ry = 5.8f32;
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let dx = p.x - 12.0;
        let dy = p.y - 12.0;
        let f = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry) - 1.0;
        let gx = 2.0 * dx / (rx * rx);
        let gy = 2.0 * dy / (ry * ry);
        let grad = (gx * gx + gy * gy).sqrt().max(1e-5);
        (f / grad).abs() - hs
    });
}

/// 横向 / 竖向工具栏布局切换图标。
pub fn draw_layout_orientation_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    target_horizontal: bool,
    color: Rgba,
) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let c = Vec2::new(12.0, 12.0);
        if target_horizontal {
            let pill = sd_rounded_box(p, c, 8.2, 4.4, 2.2).abs() - hs;
            let d1 = sd_circle(p, Vec2::new(8.0, 12.0), 1.0);
            let d2 = sd_circle(p, Vec2::new(12.0, 12.0), 1.0);
            let d3 = sd_circle(p, Vec2::new(16.0, 12.0), 1.0);
            pill.min(d1).min(d2).min(d3)
        } else {
            let pill = sd_rounded_box(p, c, 4.4, 8.2, 2.2).abs() - hs;
            let d1 = sd_circle(p, Vec2::new(12.0, 8.0), 1.0);
            let d2 = sd_circle(p, Vec2::new(12.0, 12.0), 1.0);
            let d3 = sd_circle(p, Vec2::new(12.0, 16.0), 1.0);
            pill.min(d1).min(d2).min(d3)
        }
    });
}
