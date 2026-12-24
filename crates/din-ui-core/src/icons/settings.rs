//! 设置页图标。

use super::record::draw_keyboard_icon;
use super::sdf::{
    rasterize_sdf, sd_arc, sd_circle, sd_segment, sd_viewfinder_corners, stroke_half, Vec2,
};
use super::toolbar::draw_toolbar_icon_sized;
use super::{ui_icon_box_px, SW, SW_DETAIL};
use crate::canvas::ToolKind;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_PI_2, PI};

// ============================================================================
// 设置中心侧边栏导航图标（与工具栏共享同一套 24×24 SDF 图标语言）
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsIconKind {
    System,
    Capture,
    Annotation,
    Save,
    Ocr,
    Shortcuts,
    ConfigMigration,
    About,
}

pub fn draw_settings_icon(
    surface: &mut Surface<'_>,
    kind: SettingsIconKind,
    cx: f32,
    cy: f32,
    scale: f32,
    color: Rgba,
) {
    let box_px = ui_icon_box_px(scale);
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);

    match kind {
        SettingsIconKind::System => {
            // 三条滑动调节轨 + 空心圆环旋钮（SDF 自动挖空旋钮内部轨道，精致通透）。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let mut d = f32::INFINITY;
                for (y, kx) in [(6.4, 9.2), (12.0, 15.2), (17.6, 10.6)] {
                    let knob_inner = sd_circle(p, Vec2::new(kx, y), 2.2);
                    let knob_ring = knob_inner.abs() - hs_d;
                    let track = (sd_segment(p, Vec2::new(4.2, y), Vec2::new(19.8, y)) - hs_d)
                        .max(-knob_inner);
                    d = d.min(knob_ring).min(track);
                }
                d
            });
        }
        SettingsIconKind::Capture => {
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                sd_viewfinder_corners(p, 7.6, 4.6, 2.2) - hs
            });
        }
        SettingsIconKind::Annotation => {
            draw_toolbar_icon_sized(
                surface,
                ToolbarAction::Tool(ToolKind::Pen),
                cx,
                cy,
                box_px,
                color,
            );
        }
        SettingsIconKind::Save => {
            draw_toolbar_icon_sized(surface, ToolbarAction::Save, cx, cy, box_px, color);
        }
        SettingsIconKind::Ocr => {
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let corners = sd_viewfinder_corners(p, 7.8, 4.0, 2.0) - hs_d;
                let mut a = sd_segment(p, Vec2::new(12.0, 7.6), Vec2::new(8.6, 16.4));
                a = a.min(sd_segment(p, Vec2::new(12.0, 7.6), Vec2::new(15.4, 16.4)));
                a = a.min(sd_segment(p, Vec2::new(9.8, 13.8), Vec2::new(14.2, 13.8)));
                corners.min(a - hs_d)
            });
        }
        SettingsIconKind::Shortcuts => {
            draw_keyboard_icon(surface, cx, cy, box_px, color);
        }
        SettingsIconKind::ConfigMigration => {
            // 双向配置导入/导出箭头（上向右、下向左），视觉体量与侧栏其余图标统一。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let mut d = sd_segment(p, Vec2::new(4.8, 7.8), Vec2::new(19.2, 7.8));
                d = d.min(sd_segment(p, Vec2::new(15.6, 4.8), Vec2::new(19.2, 7.8)));
                d = d.min(sd_segment(p, Vec2::new(15.6, 10.8), Vec2::new(19.2, 7.8)));
                d = d.min(sd_segment(p, Vec2::new(4.8, 16.2), Vec2::new(19.2, 16.2)));
                d = d.min(sd_segment(p, Vec2::new(8.4, 13.2), Vec2::new(4.8, 16.2)));
                d = d.min(sd_segment(p, Vec2::new(8.4, 19.2), Vec2::new(4.8, 16.2)));
                d - hs
            });
        }
        SettingsIconKind::About => {
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let ring = sd_circle(p, Vec2::new(12.0, 12.0), 8.2).abs() - hs;
                let dot = sd_circle(p, Vec2::new(12.0, 8.2), 1.15);
                let stem = sd_segment(p, Vec2::new(12.0, 11.4), Vec2::new(12.0, 16.2)) - hs;
                ring.min(dot).min(stem)
            });
        }
    }
}

/// 设置中心：本地目录路径预览左侧文件夹图标。
pub fn draw_folder_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = 16.5 * scale;
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let r = 1.8;
        let mut d = sd_arc(p, Vec2::new(5.6, 8.2), r, PI, FRAC_PI_2);
        d = d.min(sd_segment(p, Vec2::new(5.6, 6.4), Vec2::new(9.8, 6.4)));
        d = d.min(sd_segment(p, Vec2::new(9.8, 6.4), Vec2::new(11.8, 8.6)));
        d = d.min(sd_segment(p, Vec2::new(11.8, 8.6), Vec2::new(18.4, 8.6)));
        d = d.min(sd_arc(p, Vec2::new(18.4, 10.4), r, -FRAC_PI_2, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(20.2, 10.4), Vec2::new(20.2, 16.6)));
        d = d.min(sd_arc(p, Vec2::new(18.4, 16.6), r, 0.0, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(18.4, 18.4), Vec2::new(5.6, 18.4)));
        d = d.min(sd_arc(p, Vec2::new(5.6, 16.6), r, FRAC_PI_2, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(3.8, 16.6), Vec2::new(3.8, 8.2)));
        d - hs
    });
}

/// 设置中心：本地文件路径预览左侧文档图标。
pub fn draw_file_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32, color: Rgba) {
    let box_px = 16.5 * scale;
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let r = 1.6;
        let mut d = sd_arc(p, Vec2::new(7.2, 6.0), r, PI, FRAC_PI_2);
        d = d.min(sd_segment(p, Vec2::new(7.2, 4.4), Vec2::new(13.8, 4.4)));
        d = d.min(sd_segment(p, Vec2::new(13.8, 4.4), Vec2::new(18.4, 9.0)));
        d = d.min(sd_segment(p, Vec2::new(13.8, 4.4), Vec2::new(13.8, 9.0)));
        d = d.min(sd_segment(p, Vec2::new(13.8, 9.0), Vec2::new(18.4, 9.0)));
        d = d.min(sd_segment(p, Vec2::new(18.4, 9.0), Vec2::new(18.4, 18.0)));
        d = d.min(sd_arc(p, Vec2::new(16.8, 18.0), r, 0.0, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(16.8, 19.6), Vec2::new(7.2, 19.6)));
        d = d.min(sd_arc(p, Vec2::new(7.2, 18.0), r, FRAC_PI_2, FRAC_PI_2));
        d = d.min(sd_segment(p, Vec2::new(5.6, 18.0), Vec2::new(5.6, 6.0)));
        d - hs
    });
}
