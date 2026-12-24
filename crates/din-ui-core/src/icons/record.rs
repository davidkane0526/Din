//! 长截图与录屏图标。

use super::sdf::{
    rasterize_sdf, sd_arc, sd_circle, sd_rounded_box, sd_segment, sd_triangle_filled, stroke_half,
    Vec2,
};
use super::{toolbar_icon_box_px, ui_icon_box_px, SW, SW_DETAIL};
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::PI;

/// 长截图工具栏：纵向双箭头尺寸指示图标。
pub fn draw_vertical_resize_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = sd_segment(p, Vec2::new(12.0, 4.4), Vec2::new(12.0, 19.6));
        d = d.min(sd_segment(p, Vec2::new(8.4, 8.0), Vec2::new(12.0, 4.4)));
        d = d.min(sd_segment(p, Vec2::new(15.6, 8.0), Vec2::new(12.0, 4.4)));
        d = d.min(sd_segment(p, Vec2::new(8.4, 16.0), Vec2::new(12.0, 19.6)));
        d = d.min(sd_segment(p, Vec2::new(15.6, 16.0), Vec2::new(12.0, 19.6)));
        d - hs
    });
}

/// 长截图工具栏：横向双箭头尺寸指示图标。
pub fn draw_horizontal_resize_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = sd_segment(p, Vec2::new(4.4, 12.0), Vec2::new(19.6, 12.0));
        d = d.min(sd_segment(p, Vec2::new(8.0, 8.4), Vec2::new(4.4, 12.0)));
        d = d.min(sd_segment(p, Vec2::new(8.0, 15.6), Vec2::new(4.4, 12.0)));
        d = d.min(sd_segment(p, Vec2::new(16.0, 8.4), Vec2::new(19.6, 12.0)));
        d = d.min(sd_segment(p, Vec2::new(16.0, 15.6), Vec2::new(19.6, 12.0)));
        d - hs
    });
}

/// 长截图工具栏：自动滚动胶囊/鼠标图标（支持纵向向下 / 横向向右，`anim_phase` 为 `Some` 时呈现双波浪流动动画）。
pub fn draw_autoscroll_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    horizontal: bool,
    anim_phase: Option<f32>,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    let (rx, ry) = if horizontal { (8.0, 6.0) } else { (6.0, 8.0) };

    let Some(phase) = anim_phase else {
        rasterize_sdf(surface, cx, cy, box_px, color, |p| {
            let pill = sd_rounded_box(p, Vec2::new(12.0, 12.0), rx, ry, 6.0).abs() - hs;
            let arrow = if horizontal {
                let mut a = sd_segment(p, Vec2::new(8.2, 12.0), Vec2::new(15.6, 12.0));
                a = a.min(sd_segment(p, Vec2::new(12.8, 9.2), Vec2::new(15.6, 12.0)));
                a.min(sd_segment(p, Vec2::new(12.8, 14.8), Vec2::new(15.6, 12.0)))
            } else {
                let mut a = sd_segment(p, Vec2::new(12.0, 8.2), Vec2::new(12.0, 15.6));
                a = a.min(sd_segment(p, Vec2::new(9.2, 12.8), Vec2::new(12.0, 15.6)));
                a.min(sd_segment(p, Vec2::new(14.8, 12.8), Vec2::new(12.0, 15.6)))
            };
            pill.min(arrow - hs_d)
        });
        return;
    };

    // 外框固定清晰绘制
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        sd_rounded_box(p, Vec2::new(12.0, 12.0), rx, ry, 6.0).abs() - hs
    });
    // 内部柔和双波浪箭头（纵向向下 / 横向向右）
    for wave in [0.0f32, 0.5] {
        let t = (phase + wave) % 1.0;
        let alpha = ((t * PI).sin() * 255.0).round().clamp(0.0, 255.0) as u8;
        let c = Rgba::new(color.r, color.g, color.b, alpha);
        let offset = (t - 0.5) * 7.2;
        rasterize_sdf(surface, cx, cy, box_px, c, |p| {
            if horizontal {
                let ax = 12.0 + offset;
                let d1 = sd_segment(p, Vec2::new(ax - 1.4, 9.2), Vec2::new(ax + 1.4, 12.0));
                let d2 = sd_segment(p, Vec2::new(ax - 1.4, 14.8), Vec2::new(ax + 1.4, 12.0));
                d1.min(d2) - hs_d
            } else {
                let ay = 12.0 + offset;
                let d1 = sd_segment(p, Vec2::new(9.2, ay - 1.4), Vec2::new(12.0, ay + 1.4));
                let d2 = sd_segment(p, Vec2::new(14.8, ay - 1.4), Vec2::new(12.0, ay + 1.4));
                d1.min(d2) - hs_d
            }
        });
    }
}

/// 录屏工具栏：扬声器声音图标（开启态为真正平滑同心圆弧声波，静音态为清晰 ×）。
pub fn draw_audio_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    active: bool,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        // 左侧扬声器本体（统一圆角衔接）
        let mut body = sd_segment(p, Vec2::new(3.6, 9.2), Vec2::new(6.8, 9.2));
        body = body.min(sd_segment(p, Vec2::new(3.6, 14.8), Vec2::new(6.8, 14.8)));
        body = body.min(sd_segment(p, Vec2::new(3.6, 9.2), Vec2::new(3.6, 14.8)));
        body = body.min(sd_segment(p, Vec2::new(6.8, 9.2), Vec2::new(11.4, 5.4)));
        body = body.min(sd_segment(p, Vec2::new(6.8, 14.8), Vec2::new(11.4, 18.6)));
        body = body.min(sd_segment(p, Vec2::new(11.4, 5.4), Vec2::new(11.4, 18.6)));
        let speaker = body - hs;

        if active {
            let w1 = sd_arc(p, Vec2::new(12.2, 12.0), 4.0, -0.68, 1.36);
            let w2 = sd_arc(p, Vec2::new(12.2, 12.0), 7.4, -0.80, 1.60);
            speaker.min(w1.min(w2) - hs_d)
        } else {
            let x1 = sd_segment(p, Vec2::new(15.0, 9.3), Vec2::new(20.4, 14.7));
            let x2 = sd_segment(p, Vec2::new(20.4, 9.3), Vec2::new(15.0, 14.7));
            speaker.min(x1.min(x2) - hs_d)
        }
    });
}

/// 录屏工具栏 & 设置快捷键导航共用的精致键盘图标。
pub fn draw_keyboard_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let frame = sd_rounded_box(p, Vec2::new(12.0, 12.0), 8.2, 5.8, 2.3).abs() - hs;
        let mut keys = f32::INFINITY;
        for kx in [7.2, 10.4, 13.6, 16.8] {
            keys = keys.min(sd_circle(p, Vec2::new(kx, 10.1), 0.95));
        }
        let space = sd_segment(p, Vec2::new(8.2, 14.2), Vec2::new(15.8, 14.2)) - hs_d;
        frame.min(keys).min(space)
    });
}

/// 录屏工具栏：开始 / 停止录制图标（与同排圆角框图标同视觉尺寸）。
pub fn draw_record_toggle_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    recording: bool,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let c = Vec2::new(12.0, 12.0);
        if recording {
            sd_rounded_box(p, c, 5.4, 5.4, 2.2)
        } else {
            let ring = sd_circle(p, c, 8.2).abs() - hs;
            let dot = sd_circle(p, c, 3.6);
            ring.min(dot)
        }
    });
}

/// 录屏工具栏：暂停 / 继续录制图标（圆角方框 + 双竖杠 / 实心圆角播放三角）。
pub fn draw_pause_toggle_icon(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    paused: bool,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    let hs = stroke_half(box_px, SW);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let frame = sd_rounded_box(p, Vec2::new(12.0, 12.0), 7.5, 7.5, 2.8).abs() - hs;
        let inner = if paused {
            sd_triangle_filled(
                p,
                Vec2::new(9.8, 8.3),
                Vec2::new(9.8, 15.7),
                Vec2::new(15.8, 12.0),
            ) - 0.55
        } else {
            let b1 = sd_segment(p, Vec2::new(9.6, 8.6), Vec2::new(9.6, 15.4));
            let b2 = sd_segment(p, Vec2::new(14.4, 8.6), Vec2::new(14.4, 15.4));
            b1.min(b2) - hs
        };
        frame.min(inner)
    });
}
