//! 图片编辑器图标。

use super::sdf::{rasterize_sdf, sd_arc, sd_circle, sd_rounded_box, sd_segment, stroke_half, Vec2};
use super::{toolbar_icon_box_px, SW, SW_DETAIL};
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_PI_2, PI};

/// 长截图工具栏：专用「编辑图片」图标（圆角相框山景 + 右上角 45° 编辑笔，直观区分纯画笔标注）。
pub fn draw_image_edit_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    let pen_origin = Vec2::new(16.0, 8.0);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 1. 左下圆角相框（右上角为编辑笔留出清爽开口）
        let frame_box = sd_rounded_box(p, Vec2::new(11.0, 13.0), 7.0, 7.0, 2.3);
        let cutout = sd_rounded_box(p, Vec2::new(17.8, 6.2), 4.6, 4.6, 1.0);
        let frame = (frame_box.abs() - hs).max(-cutout);

        // 2. 相框内山景折线与左上太阳圆点
        let mut hill = sd_segment(p, Vec2::new(4.8, 17.6), Vec2::new(8.4, 13.6));
        hill = hill.min(sd_segment(p, Vec2::new(8.4, 13.6), Vec2::new(11.4, 16.4)));
        hill = hill.min(sd_segment(p, Vec2::new(11.4, 16.4), Vec2::new(14.2, 14.0)));
        hill = hill.min(sd_segment(p, Vec2::new(14.2, 14.0), Vec2::new(17.2, 17.2)));
        let hill_clipped = (hill - hs_d * 0.92).max(frame_box + 0.6);
        let sun = sd_circle(p, Vec2::new(8.0, 10.2), 1.1);

        // 3. 右上角精致 45° 编辑铅笔
        let q = p.to_diag45(pen_origin);
        let mut pen = sd_segment(q, Vec2::new(-2.8, -1.75), Vec2::new(3.8, -1.75));
        pen = pen.min(sd_segment(q, Vec2::new(-2.8, 1.75), Vec2::new(3.8, 1.75)));
        pen = pen.min(sd_segment(q, Vec2::new(3.8, -1.75), Vec2::new(3.8, 1.75)));
        pen = pen.min(sd_segment(q, Vec2::new(-2.8, -1.75), Vec2::new(-6.0, 0.0)));
        pen = pen.min(sd_segment(q, Vec2::new(-2.8, 1.75), Vec2::new(-6.0, 0.0)));

        frame.min(hill_clipped).min(sun).min(pen - hs_d)
    });
}

/// 图像编辑器：条带裁切图标（左右保留画幅 + 中央虚线裁切条带，直观对应抽条删减语义）。
pub fn draw_strip_cut_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 左右两侧保留区域边框
        let left_frame = sd_rounded_box(p, Vec2::new(6.5, 12.0), 2.3, 6.4, 1.4).abs() - hs_d;
        let right_frame = sd_rounded_box(p, Vec2::new(17.5, 12.0), 2.3, 6.4, 1.4).abs() - hs_d;
        // 中央垂直裁切虚线
        let mut dash = f32::INFINITY;
        for (y0, y1) in [(4.2, 6.8), (10.7, 13.3), (17.2, 19.8)] {
            dash = dash.min(sd_segment(p, Vec2::new(12.0, y0), Vec2::new(12.0, y1)));
        }
        left_frame.min(right_frame).min(dash - hs)
    });
}

/// 图像编辑器：框选裁剪图标（标准双 L 交叉裁剪框）。
pub fn draw_crop_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 左竖 + 底横
        let mut d1 = sd_segment(p, Vec2::new(7.4, 4.0), Vec2::new(7.4, 16.6));
        d1 = d1.min(sd_segment(p, Vec2::new(7.4, 16.6), Vec2::new(20.0, 16.6)));
        // 顶横 + 右竖（在交点处留出极小视觉断口）
        let mut d2 = sd_segment(p, Vec2::new(4.0, 7.4), Vec2::new(5.1, 7.4));
        d2 = d2.min(sd_segment(p, Vec2::new(9.7, 7.4), Vec2::new(16.6, 7.4)));
        d2 = d2.min(sd_segment(p, Vec2::new(16.6, 7.4), Vec2::new(16.6, 14.3)));
        d2 = d2.min(sd_segment(p, Vec2::new(16.6, 18.9), Vec2::new(16.6, 20.0)));
        d1.min(d2) - hs
    });
}

/// 图像编辑器：重做图标（与撤销图标严格镜像对称）。
pub fn draw_redo_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let tip = Vec2::new(19.2, 9.2);
        let mut d = sd_segment(p, tip, Vec2::new(9.8, 9.2));
        d = d.min(sd_segment(p, Vec2::new(15.2, 5.2), tip));
        d = d.min(sd_segment(p, Vec2::new(15.2, 13.2), tip));
        d = d.min(sd_arc(p, Vec2::new(9.8, 13.9), 4.7, FRAC_PI_2, PI));
        d = d.min(sd_segment(p, Vec2::new(9.8, 18.6), Vec2::new(15.8, 18.6)));
        d - hs
    });
}

/// 图像编辑器标题栏：最小化水平横杠图标。
pub fn draw_minimize_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        sd_segment(p, Vec2::new(5.0, 12.0), Vec2::new(19.0, 12.0)) - hs
    });
}
