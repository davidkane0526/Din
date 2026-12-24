//! 对勾、箭头等通用图标。

use super::sdf::{rasterize_sdf, sd_arc, sd_circle, sd_segment, stroke_half, Vec2};
use super::{ui_icon_box_px, SW, SW_DETAIL};
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_PI_2, PI};

/// 统一勾选图标（复选框内使用）。
pub fn draw_checkmark_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, 2.3);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let d1 = sd_segment(p, Vec2::new(5.5, 12.4), Vec2::new(10.0, 16.8));
        let d2 = sd_segment(p, Vec2::new(10.0, 16.8), Vec2::new(18.6, 7.6));
        d1.min(d2) - hs
    });
}

/// 统一下拉/收起小箭头（消除顶点叠色黑块）。
pub fn draw_chevron_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    up: bool,
    color: Rgba,
) {
    let box_px = 12.0 * scale;
    let hs = stroke_half(box_px, 2.7);
    let (y_edge, y_tip) = if up { (14.6, 9.2) } else { (9.4, 14.8) };
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let d1 = sd_segment(p, Vec2::new(5.6, y_edge), Vec2::new(12.0, y_tip));
        let d2 = sd_segment(p, Vec2::new(12.0, y_tip), Vec2::new(18.4, y_edge));
        d1.min(d2) - hs
    });
}

/// 设置中心：密码 / API Key 明文显示与隐藏切换小眼睛图标（与全局 24×24 SDF 视觉语言统一）。
pub fn draw_eye_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    visible: bool,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 杏仁形上下双弧眼眶（由两个大圆圆弧交汇而成，边缘平滑流畅）。
        let top_arc = sd_arc(p, Vec2::new(12.0, 21.0), 14.0, -2.28, 1.42);
        let bot_arc = sd_arc(p, Vec2::new(12.0, 3.0), 14.0, 0.86, 1.42);
        let rim = top_arc.min(bot_arc) - hs_d;
        let pupil = sd_circle(p, Vec2::new(12.0, 12.0), 2.5).abs() - hs_d;
        let eye = rim.min(pupil);
        if visible {
            eye
        } else {
            // 隐藏状态叠加一条贯穿对角斜杠（并在斜杠两侧留微小挖空，清晰醒目）。
            let slash_core = sd_segment(p, Vec2::new(4.6, 4.6), Vec2::new(19.4, 19.4));
            let slash = slash_core - hs;
            let cleared_eye = eye.max(-(slash_core - (hs + 1.1)));
            cleared_eye.min(slash)
        }
    });
}

/// 外部链接跳转图标（左下圆角框 + 右上角斜向箭头，供二维码菜单「打开链接」使用）。
pub fn draw_external_link_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = f32::INFINITY;
        // 开放圆角方框（左下主体，右上留开口给箭头）
        let r = 2.2;
        d = d.min(sd_segment(p, Vec2::new(11.6, 6.2), Vec2::new(7.4, 6.2)));
        d = d.min(sd_arc(p, Vec2::new(7.4, 8.4), r, PI, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(5.2, 8.4), Vec2::new(5.2, 16.6)));
        d = d.min(sd_arc(p, Vec2::new(7.4, 16.6), r, FRAC_PI_2, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(7.4, 18.8), Vec2::new(15.6, 18.8)));
        d = d.min(sd_arc(p, Vec2::new(15.6, 16.6), r, 0.0, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(17.8, 16.6), Vec2::new(17.8, 12.4)));
        // 右上角斜向箭头与箭翼
        d = d.min(sd_segment(p, Vec2::new(11.2, 12.8), Vec2::new(18.6, 5.4)));
        d = d.min(sd_segment(p, Vec2::new(13.6, 5.4), Vec2::new(18.6, 5.4)));
        d = d.min(sd_segment(p, Vec2::new(18.6, 5.4), Vec2::new(18.6, 10.4)));
        d - hs
    });
}
