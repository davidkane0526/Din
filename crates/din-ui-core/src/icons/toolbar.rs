//! 截图工具栏图标。

use super::sdf::{
    fill_cov, rasterize_coverage, rasterize_sdf, sd_arc, sd_circle, sd_quad_bezier, sd_rounded_box,
    sd_segment, stroke_half, Vec2,
};
use super::{toolbar_icon_box_px, SW, SW_DETAIL};
use crate::canvas::ToolKind;
use crate::session::ToolbarAction;
use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_PI_2, PI};

// ============================================================================
// 主工具栏图标（15 个统一视觉规范图标）
// ============================================================================

pub fn draw_toolbar_icon(
    surface: &mut Surface<'_>,
    action: ToolbarAction,
    cx: f32,
    cy: f32,
    icon_scale: f32,
    color: Rgba,
) {
    let box_px = toolbar_icon_box_px(icon_scale);
    draw_toolbar_icon_sized(surface, action, cx, cy, box_px, color);
}

pub fn draw_toolbar_icon_sized(
    surface: &mut Surface<'_>,
    action: ToolbarAction,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
) {
    let hs = stroke_half(box_px, SW);
    let hs_d = stroke_half(box_px, SW_DETAIL);
    let center = Vec2::new(12.0, 12.0);

    match action {
        ToolbarAction::Tool(ToolKind::Shape) => {
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                sd_rounded_box(p, center, 7.5, 7.5, 2.5).abs() - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Pen) => {
            // 45° 圆帽铅笔：局部坐标系下严格对称、平滑笔帽圆角 + 笔帽分隔线 + 清晰三角笔尖。
            let origin = Vec2::new(12.3, 11.7);
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let q = p.to_diag45(origin);
                let mut d = f32::INFINITY;
                // 平行笔身
                d = d.min(sd_segment(q, Vec2::new(-4.5, -2.75), Vec2::new(7.2, -2.75)));
                d = d.min(sd_segment(q, Vec2::new(-4.5, 2.75), Vec2::new(7.2, 2.75)));
                // 右上圆角笔帽
                d = d.min(sd_arc(q, Vec2::new(7.2, -1.25), 1.5, -FRAC_PI_2, FRAC_PI_2));
                d = d.min(sd_segment(q, Vec2::new(8.7, -1.25), Vec2::new(8.7, 1.25)));
                d = d.min(sd_arc(q, Vec2::new(7.2, 1.25), 1.5, 0.0, FRAC_PI_2));
                // 笔帽分隔环
                d = d.min(sd_segment(q, Vec2::new(4.4, -2.75), Vec2::new(4.4, 2.75)));
                // 笔尖锥体
                d = d.min(sd_segment(q, Vec2::new(-4.5, -2.75), Vec2::new(-10.3, 0.0)));
                d = d.min(sd_segment(q, Vec2::new(-4.5, 2.75), Vec2::new(-10.3, 0.0)));
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Arrow) => {
            // 简洁 45° 右上箭头，SDF 合并消除尖端节点凸起。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let tip = Vec2::new(18.5, 5.5);
                let mut d = sd_segment(p, Vec2::new(5.5, 18.5), tip);
                d = d.min(sd_segment(p, Vec2::new(10.5, 5.5), tip));
                d = d.min(sd_segment(p, Vec2::new(18.5, 13.5), tip));
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Polyline) => {
            // 折线图标（参考 PixPin）：三段连续折线，圆帽平滑衔接、视觉体量与箭头一致。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let p0 = Vec2::new(4.8, 16.0);
                let p1 = Vec2::new(9.5, 11.2);
                let p2 = Vec2::new(13.4, 15.1);
                let p3 = Vec2::new(19.2, 8.2);
                let mut d = sd_segment(p, p0, p1);
                d = d.min(sd_segment(p, p1, p2));
                d = d.min(sd_segment(p, p2, p3));
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Trace) => {
            // 一块不规则的物体，外面一圈轮廓，两个顶点。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let ring = [
                    (6.0, 9.0),
                    (14.0, 5.5),
                    (18.8, 12.0),
                    (14.5, 18.5),
                    (6.8, 16.8),
                ];
                let at = |i: usize| Vec2::new(ring[i % 5].0, ring[i % 5].1);
                let mut d = f32::MAX;
                for i in 0..5 {
                    d = d.min(sd_segment(p, at(i), at(i + 1)));
                }
                for i in [1, 3] {
                    d = d.min(sd_circle(p, at(i), 1.4));
                }
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Text) => {
            // 精致衬线 T：顶部微折翼 + 垂直主干 + 底部基线，与方形图标同视觉体量。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let mut d = sd_segment(p, Vec2::new(5.2, 5.0), Vec2::new(18.8, 5.0));
                d = d.min(sd_segment(p, Vec2::new(5.2, 5.0), Vec2::new(5.2, 7.2)));
                d = d.min(sd_segment(p, Vec2::new(18.8, 5.0), Vec2::new(18.8, 7.2)));
                d = d.min(sd_segment(p, Vec2::new(12.0, 5.0), Vec2::new(12.0, 19.0)));
                d = d.min(sd_segment(p, Vec2::new(9.2, 19.0), Vec2::new(14.8, 19.0)));
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Watermark) => {
            // 水滴轮廓图标（参考 PixPin）：底部圆弧与两侧斜边精确相切，C1 平滑过渡至水滴尖顶。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let c = Vec2::new(12.0, 14.2);
                let r = 5.3f32;
                let apex = Vec2::new(12.0, 4.5);
                let dist_ac = c.y - apex.y;
                let sin_t = (r / dist_ac).clamp(-0.99, 0.99);
                let cos_t = (1.0 - sin_t * sin_t).sqrt();
                let theta = sin_t.asin();
                let tr = Vec2::new(c.x + r * cos_t, c.y - r * sin_t);
                let tl = Vec2::new(c.x - r * cos_t, c.y - r * sin_t);
                let mut d = sd_arc(p, c, r, -theta, PI + 2.0 * theta);
                d = d.min(sd_segment(p, apex, tl));
                d = d.min(sd_segment(p, apex, tr));
                d - hs
            });
        }
        ToolbarAction::Tool(ToolKind::Step) => {
            // 视觉补偿圆形 ①（直径 16.4 与 15.0 方框视觉等大）+ 视觉居中的清晰数字 1。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let ring = sd_circle(p, center, 8.2).abs() - hs;
                let mut one = sd_segment(p, Vec2::new(12.3, 8.0), Vec2::new(12.3, 15.9));
                one = one.min(sd_segment(p, Vec2::new(10.2, 9.7), Vec2::new(12.3, 8.0)));
                one = one.min(sd_segment(p, Vec2::new(10.6, 15.9), Vec2::new(14.0, 15.9)));
                ring.min(one - hs_d)
            });
        }
        ToolbarAction::Tool(ToolKind::Mosaic) => {
            // 无边框 3×3 圆角像素块：四角与中心 5 块实心，其余 4 块 30% 浓度。
            const CENTERS: [f32; 3] = [6.5, 12.0, 17.5];
            rasterize_coverage(surface, cx, cy, box_px, color, |p, unit| {
                let mut solid = f32::INFINITY;
                let mut soft = f32::INFINITY;
                for (r, &ty) in CENTERS.iter().enumerate() {
                    for (c, &tx) in CENTERS.iter().enumerate() {
                        let d = sd_rounded_box(p, Vec2::new(tx, ty), 1.9, 1.9, 0.75);
                        if (r + c) % 2 == 0 {
                            solid = solid.min(d);
                        } else {
                            soft = soft.min(d);
                        }
                    }
                }
                fill_cov(solid, unit).max(fill_cov(soft, unit) * 0.30)
            });
        }
        ToolbarAction::Tool(ToolKind::Eraser) => {
            // 严格 45° 圆角矩形橡皮本体 + 中缝分隔线 + 严丝合缝贴合底角的右侧基准线。
            let origin = Vec2::new(12.0, 12.1);
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let q = p.to_diag45(origin);
                let body = sd_rounded_box(q, Vec2::new(0.0, 0.0), 6.4, 3.65, 1.6).abs();
                let seam = sd_segment(q, Vec2::new(-1.1, -3.65), Vec2::new(-1.1, 3.65));
                let ground = sd_segment(p, Vec2::new(9.8, 18.55), Vec2::new(19.4, 18.55));
                body.min(seam).min(ground) - hs
            });
        }
        ToolbarAction::Undo => {
            // 精确半圆弧回旋撤销图标：左向箭头 + 水平上臂 + 180° 圆弧 + 底部回折尾。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let tip = Vec2::new(4.8, 9.2);
                let mut d = sd_segment(p, tip, Vec2::new(14.2, 9.2));
                d = d.min(sd_segment(p, Vec2::new(8.8, 5.2), tip));
                d = d.min(sd_segment(p, Vec2::new(8.8, 13.2), tip));
                d = d.min(sd_arc(p, Vec2::new(14.2, 13.9), 4.7, -FRAC_PI_2, PI));
                d = d.min(sd_segment(p, Vec2::new(14.2, 18.6), Vec2::new(8.2, 18.6)));
                d - hs
            });
        }
        ToolbarAction::LongScreenshot => {
            // 顶部圆角敞口画幅框 + 两侧延展虚点 + 独立通透的向下滚动箭头，高低 DPI 皆清晰利落。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let r = 2.3;
                let mut d = f32::INFINITY;
                // 上半敞口圆角外框
                d = d.min(sd_segment(p, Vec2::new(7.1, 4.4), Vec2::new(16.9, 4.4)));
                d = d.min(sd_arc(p, Vec2::new(7.1, 6.7), r, PI, FRAC_PI_2));
                d = d.min(sd_arc(p, Vec2::new(16.9, 6.7), r, -FRAC_PI_2, FRAC_PI_2));
                d = d.min(sd_segment(p, Vec2::new(4.8, 6.7), Vec2::new(4.8, 13.4)));
                d = d.min(sd_segment(p, Vec2::new(19.2, 6.7), Vec2::new(19.2, 13.4)));
                // 中央向下延展滚动箭头（与外框留出充足呼吸空间）
                d = d.min(sd_segment(p, Vec2::new(12.0, 9.0), Vec2::new(12.0, 19.6)));
                d = d.min(sd_segment(p, Vec2::new(8.6, 16.2), Vec2::new(12.0, 19.6)));
                d = d.min(sd_segment(p, Vec2::new(15.4, 16.2), Vec2::new(12.0, 19.6)));
                // 两侧向下延展微圆点，强化“长图向下续接”语义
                let dots = sd_circle(p, Vec2::new(4.8, 17.0), 1.05).min(sd_circle(
                    p,
                    Vec2::new(19.2, 17.0),
                    1.05,
                ));
                (d - hs).min(dots)
            });
        }
        ToolbarAction::RecordScreen => {
            // 圆角摄像机身 + 圆润收口镜头梯形。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let body = sd_rounded_box(p, Vec2::new(9.2, 12.0), 5.6, 5.4, 2.3).abs();
                let mut lens = sd_segment(p, Vec2::new(14.8, 10.1), Vec2::new(19.8, 7.2));
                lens = lens.min(sd_segment(p, Vec2::new(19.8, 7.2), Vec2::new(20.4, 7.7)));
                lens = lens.min(sd_segment(p, Vec2::new(20.4, 7.7), Vec2::new(20.4, 16.3)));
                lens = lens.min(sd_segment(p, Vec2::new(20.4, 16.3), Vec2::new(19.8, 16.8)));
                lens = lens.min(sd_segment(p, Vec2::new(19.8, 16.8), Vec2::new(14.8, 13.9)));
                body.min(lens) - hs
            });
        }
        ToolbarAction::Translate => {
            // 左上精致曲线「文」+ 右下几何「A」，采用轻量字重避免与简单几何图标对比过重。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let mut d = f32::INFINITY;
                // 「文」
                d = d.min(sd_segment(p, Vec2::new(8.4, 3.8), Vec2::new(8.4, 5.8)));
                d = d.min(sd_segment(p, Vec2::new(4.1, 6.5), Vec2::new(12.7, 6.5)));
                d = d.min(sd_quad_bezier(
                    p,
                    Vec2::new(11.1, 6.5),
                    Vec2::new(9.8, 10.6),
                    Vec2::new(4.5, 13.2),
                ));
                d = d.min(sd_quad_bezier(
                    p,
                    Vec2::new(6.0, 8.3),
                    Vec2::new(8.1, 10.6),
                    Vec2::new(11.2, 12.4),
                ));
                // 「A」
                d = d.min(sd_segment(p, Vec2::new(15.8, 11.4), Vec2::new(12.2, 19.8)));
                d = d.min(sd_segment(p, Vec2::new(15.8, 11.4), Vec2::new(19.4, 19.8)));
                d = d.min(sd_segment(p, Vec2::new(13.4, 17.0), Vec2::new(18.2, 17.0)));
                d - hs_d
            });
        }
        ToolbarAction::Pin => {
            // 对称 45° 现代图钉：局部坐标系统一 SDF 合成，平顶帽 + 收腰钉身 + 宽挡盘 + 细针尖。
            let origin = Vec2::new(11.8, 12.2);
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let q = p.to_diag45(origin);
                let mut d = f32::INFINITY;
                d = d.min(sd_segment(q, Vec2::new(7.6, -3.5), Vec2::new(7.6, 3.5)));
                d = d.min(sd_segment(q, Vec2::new(7.6, -2.4), Vec2::new(1.8, -2.1)));
                d = d.min(sd_segment(q, Vec2::new(7.6, 2.4), Vec2::new(1.8, 2.1)));
                d = d.min(sd_segment(q, Vec2::new(1.8, -2.1), Vec2::new(-0.7, -4.8)));
                d = d.min(sd_segment(q, Vec2::new(1.8, 2.1), Vec2::new(-0.7, 4.8)));
                d = d.min(sd_segment(q, Vec2::new(-0.7, -4.8), Vec2::new(-0.7, 4.8)));
                d = d.min(sd_segment(q, Vec2::new(-0.7, 0.0), Vec2::new(-9.1, 0.0)));
                d - hs
            });
        }
        ToolbarAction::Save => {
            // 下载箭头 + 圆角底托盘。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let r = 2.2;
                let mut d = f32::INFINITY;
                // 向下箭头
                d = d.min(sd_segment(p, Vec2::new(12.0, 4.2), Vec2::new(12.0, 14.4)));
                d = d.min(sd_segment(p, Vec2::new(8.0, 10.4), Vec2::new(12.0, 14.4)));
                d = d.min(sd_segment(p, Vec2::new(16.0, 10.4), Vec2::new(12.0, 14.4)));
                // 圆角 U 形托盘
                d = d.min(sd_segment(p, Vec2::new(4.5, 14.8), Vec2::new(4.5, 17.4)));
                d = d.min(sd_arc(p, Vec2::new(6.7, 17.4), r, FRAC_PI_2, FRAC_PI_2));
                d = d.min(sd_segment(p, Vec2::new(6.7, 19.6), Vec2::new(17.3, 19.6)));
                d = d.min(sd_arc(p, Vec2::new(17.3, 17.4), r, 0.0, FRAC_PI_2));
                d = d.min(sd_segment(p, Vec2::new(19.5, 17.4), Vec2::new(19.5, 14.8)));
                d - hs
            });
        }
        ToolbarAction::Cancel => {
            // 视觉平衡的对称 ×。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let d1 = sd_segment(p, Vec2::new(6.0, 6.0), Vec2::new(18.0, 18.0));
                let d2 = sd_segment(p, Vec2::new(18.0, 6.0), Vec2::new(6.0, 18.0));
                d1.min(d2) - hs
            });
        }
        ToolbarAction::Copy => {
            // 双层叠放卡片：通过 SDF 差集自动遮挡后卡片被前卡片盖住的部分，内部 100% 透明适配悬停灰底。
            rasterize_sdf(surface, cx, cy, box_px, color, |p| {
                let front_box = sd_rounded_box(p, Vec2::new(14.4, 14.4), 5.2, 5.2, 2.0);
                let back_box = sd_rounded_box(p, Vec2::new(9.6, 9.6), 5.2, 5.2, 2.0);
                let front_stroke = front_box.abs() - hs;
                let back_stroke = (back_box.abs() - hs).max(-front_box);
                front_stroke.min(back_stroke)
            });
        }
        ToolbarAction::QrCode => {
            draw_qr_icon(surface, cx, cy, box_px, color);
        }
        ToolbarAction::ToggleArrowMenu
        | ToolbarAction::ToggleTextMenu
        | ToolbarAction::SelectShapeKind(_)
        | ToolbarAction::SelectArrowGroupTool(_)
        | ToolbarAction::SelectTextGroupTool(_)
        | ToolbarAction::QrCopy
        | ToolbarAction::QrOpenUrl
        | ToolbarAction::QrPrev
        | ToolbarAction::QrNext => {}
    }
}

/// 二维码识别图标（三个标准定位框 + 右下数据模块，单次 SDF 抗锯齿光栅化）。
pub fn draw_qr_icon(surface: &mut Surface<'_>, cx: f32, cy: f32, box_px: f32, color: Rgba) {
    let hs = stroke_half(box_px, SW_DETAIL);
    rasterize_sdf(surface, cx, cy, box_px, color, |p| {
        let mut d = f32::INFINITY;
        for &(fx, fy) in &[(7.2f32, 7.2f32), (16.8, 7.2), (7.2, 16.8)] {
            let c = Vec2::new(fx, fy);
            d = d.min(sd_rounded_box(p, c, 3.0, 3.0, 0.7).abs() - hs);
            d = d.min(sd_rounded_box(p, c, 0.95, 0.95, 0.2));
        }
        // 右下数据模块
        for &(mx, my) in &[(14.4f32, 14.4f32), (18.6, 14.4), (18.6, 18.6), (14.4, 18.6)] {
            d = d.min(sd_rounded_box(p, Vec2::new(mx, my), 1.15, 1.15, 0.25));
        }
        d
    });
}
