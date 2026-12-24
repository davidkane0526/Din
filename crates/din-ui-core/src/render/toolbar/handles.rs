//! 选中标注的控制点。

use crate::canvas::ShapeKind;
use crate::session::{ArrowHit, CaptureSession, DragMode, PolylineHit, ResizeHandle, ShapeHit};
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ACCENT, ACCENT_SOFT, WHITE};
use din_core::{trf, PhysicalRect, Rgba};

/// 绘制活动图形的 8 点蓝色方框缩放控点、矩形圆角控点，以及折线绘制/二次编辑时的顶点圆形控点。
pub fn draw_active_shape_handles(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let Some((kind, rect, corner_radius)) = session.canvas.active_shape() else {
        if let Some(mrect) = session.canvas.active_mosaic_rect() {
            if mrect.intersect(&mb).is_some() {
                draw_dashed_rect_outline(surface, mrect, mb, scale, ACCENT);
                let handle_sz = (7.2 * scale).round().max(6.0) as i32;
                let half = handle_sz / 2;
                let fill = Rgba::new(0xE8, 0xEC, 0xF3, 0xFF);
                let stroke = (1.3 * scale).max(1.2);
                for handle in ResizeHandle::ALL {
                    let hp = handle.position_on(mrect);
                    let hr = PhysicalRect::new(
                        hp.x - mb.x - half,
                        hp.y - mb.y - half,
                        handle_sz as u32,
                        handle_sz as u32,
                    );
                    surface.fill_rect(hr.x, hr.y, handle_sz, handle_sz, fill);
                    surface.stroke_rounded_rect(hr, 1.0, stroke, ACCENT);
                }
            }
            return;
        }
        if let Some((start, end, control)) = session.canvas.active_arrow() {
            let r = 4.4 * scale;
            let stroke = (1.6 * scale).max(1.4);
            for pt in [start, end] {
                let lx = (pt.x - mb.x) as f32;
                let ly = (pt.y - mb.y) as f32;
                surface.fill_circle(lx, ly, r, WHITE);
                surface.stroke_circle(lx, ly, r, stroke, ACCENT);
            }
            let mid = crate::canvas::quad_bezier_midpoint(start, control, end);
            let mx = (mid.x - mb.x) as f32;
            let my = (mid.y - mb.y) as f32;
            let curve_hot = session.drag == DragMode::BendingArrow
                || session.hit_active_arrow(session.cursor) == Some(ArrowHit::CurveControl);
            if curve_hot {
                surface.fill_circle(mx, my, 8.2 * scale, ACCENT_SOFT);
            }
            surface.fill_circle(mx, my, 4.6 * scale, WHITE);
            surface.stroke_circle(mx, my, 4.6 * scale, stroke, ACCENT);
            surface.fill_circle(mx, my, 1.7 * scale, ACCENT);
            return;
        }
        if let Some(pd) = &session.canvas.polyline_draft {
            let r = 4.2 * scale;
            let stroke = (1.6 * scale).max(1.4);
            for &pt in &pd.points {
                let lx = (pt.x - mb.x) as f32;
                let ly = (pt.y - mb.y) as f32;
                surface.fill_circle(lx, ly, r, WHITE);
                surface.stroke_circle(lx, ly, r, stroke, ACCENT);
            }
            return;
        }
        if let Some((pts, ctrls)) = session.canvas.active_polyline_with_controls() {
            let r = 4.2 * scale;
            let stroke = (1.6 * scale).max(1.4);
            for &pt in pts {
                let lx = (pt.x - mb.x) as f32;
                let ly = (pt.y - mb.y) as f32;
                surface.fill_circle(lx, ly, r, WHITE);
                surface.stroke_circle(lx, ly, r, stroke, ACCENT);
            }
            let hovered_seg = match session.drag {
                DragMode::BendingPolylineSegment { seg_index } => Some(seg_index),
                _ => match session.hit_active_polyline(session.cursor) {
                    Some(PolylineHit::CurveControl(idx)) => Some(idx),
                    _ => None,
                },
            };
            for (seg_idx, w) in pts.windows(2).enumerate() {
                let ctrl = ctrls.get(seg_idx).copied().flatten();
                let mid = crate::canvas::quad_bezier_midpoint(w[0], ctrl, w[1]);
                let mx = (mid.x - mb.x) as f32;
                let my = (mid.y - mb.y) as f32;
                if hovered_seg == Some(seg_idx) {
                    surface.fill_circle(mx, my, 8.2 * scale, ACCENT_SOFT);
                }
                surface.fill_circle(mx, my, 4.6 * scale, WHITE);
                surface.stroke_circle(mx, my, 4.6 * scale, stroke, ACCENT);
                surface.fill_circle(mx, my, 1.7 * scale, ACCENT);
            }
        }
        return;
    };
    if rect.intersect(&mb).is_none() {
        return;
    }

    let handle_sz = (7.2 * scale).round().max(6.0) as i32;
    let half = handle_sz / 2;
    let fill = Rgba::new(0xE8, 0xEC, 0xF3, 0xFF);
    let stroke = (1.3 * scale).max(1.2);
    for handle in ResizeHandle::ALL {
        let hp = handle.position_on(rect);
        let hr = PhysicalRect::new(
            hp.x - mb.x - half,
            hp.y - mb.y - half,
            handle_sz as u32,
            handle_sz as u32,
        );
        surface.fill_rect(hr.x, hr.y, handle_sz, handle_sz, fill);
        surface.stroke_rounded_rect(hr, 1.0, stroke, ACCENT);
    }

    if kind == ShapeKind::Rect {
        if let Some(cp) = session.active_shape_corner_handle() {
            let lx = (cp.x - mb.x) as f32;
            let ly = (cp.y - mb.y) as f32;
            let dragging = session.drag == DragMode::AdjustingCornerRadius;
            let hovering = dragging
                || session.hit_active_shape(session.cursor) == Some(ShapeHit::CornerRadius);

            if hovering {
                let right_x = (rect.right() - mb.x) as f32;
                surface.draw_line_aa(lx, ly, right_x, ly, (1.2 * scale).max(1.0), ACCENT_SOFT);
                surface.fill_circle(lx, ly, 8.2 * scale, ACCENT_SOFT);
            }

            let knob_r = 4.8 * scale;
            surface.fill_circle(lx, ly, knob_r, WHITE);
            surface.stroke_circle(lx, ly, knob_r, (1.6 * scale).max(1.4), ACCENT);
            surface.fill_circle(lx, ly, 1.7 * scale, ACCENT);

            if dragging {
                let max_r = (rect.width.min(rect.height) / 2).min(200);
                let cur_r = corner_radius.round() as u32;
                let badge = if cur_r >= max_r && max_r > 0 {
                    trf!("圆角 {cur_r}px · 最大", "Radius {cur_r}px · max")
                } else {
                    trf!("圆角 {cur_r}px", "Radius {cur_r}px")
                };
                let bw = (measure_text_width(&badge, TextStyle::UiCaption, scale).ceil() as i32
                    + (16.0 * scale).round() as i32)
                    .max((72.0 * scale).round() as i32);
                let bh = (24.0 * scale).round() as i32;
                let bx = (lx.round() as i32 - bw / 2).clamp(8, (mb.width as i32 - bw - 8).max(8));
                let by = (ly.round() as i32 - bh - (12.0 * scale).round() as i32).max(8);
                let br = PhysicalRect::new(bx, by, bw as u32, bh as u32);
                surface.draw_material_panel(
                    br,
                    6.0 * scale,
                    (2.0 * scale).round() as i32,
                    ov().bg,
                    scale,
                );
                surface.stroke_rounded_rect(br, 6.0 * scale, 1.0, ov().border);
                texts.push(TextRun {
                    x: br.x,
                    y: br.y,
                    width: bw,
                    height: bh,
                    text: badge,
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: ov().text_primary,
                });
            }
        }
    }
}

pub fn draw_dashed_rect_outline(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    mb: PhysicalRect,
    scale: f32,
    color: Rgba,
) {
    let lx = rect.x - mb.x;
    let ly = rect.y - mb.y;
    let lw = rect.width as i32;
    let lh = rect.height as i32;
    if lw < 2 || lh < 2 {
        return;
    }
    let thick = (1.4 * scale).round().max(1.0) as i32;
    let dash = (6.0 * scale).round().max(4.0) as i32;
    let gap = (4.0 * scale).round().max(3.0) as i32;
    let step = dash + gap;

    let mut x = 0;
    while x < lw {
        let len = dash.min(lw - x);
        surface.fill_rect(lx + x, ly, len, thick, color);
        surface.fill_rect(lx + x, ly + lh - thick, len, thick, color);
        x += step;
    }
    let mut y = 0;
    while y < lh {
        let len = dash.min(lh - y);
        surface.fill_rect(lx, ly + y, thick, len, color);
        surface.fill_rect(lx + lw - thick, ly + y, thick, len, color);
        y += step;
    }
}
