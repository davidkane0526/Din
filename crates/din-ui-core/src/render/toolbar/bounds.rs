//! 各浮层的占用范围，供脏区计算。

use super::super::{push_clamped, shadow_bounds};
use super::bar::toolbar_action_tooltip;
use crate::canvas::ShapeKind;
use crate::session::{
    CaptureSession, DragMode, PopupLayout, ResizeHandle, ShapeHit, ToolbarAction,
};
use crate::text::{measure_text_width, TextStyle};
use crate::theme::ToolbarTheme;
use crate::widgets::measure_tooltip;
use din_core::{trf, PhysicalPoint, PhysicalRect};

#[allow(clippy::too_many_arguments)]
pub fn collect_active_shape_bounds(
    session: &CaptureSession,
    kind: ShapeKind,
    rect: PhysicalRect,
    corner_radius: f32,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let handle_sz = (7.2 * scale).round().max(6.0) as i32;
    let half = handle_sz / 2;
    let pad = 3;
    let side = (handle_sz + pad * 2) as u32;
    for handle in ResizeHandle::ALL {
        let hp = handle.position_on(rect);
        push_clamped(
            out,
            PhysicalRect::new(
                hp.x - mb.x - half - pad,
                hp.y - mb.y - half - pad,
                side,
                side,
            ),
            mon_local,
        );
    }

    if kind == ShapeKind::Rect {
        if let Some(cp) = session.active_shape_corner_handle() {
            let lx = cp.x - mb.x;
            let ly = cp.y - mb.y;
            let kpad = (8.2 * scale + 3.0).ceil() as i32;
            push_clamped(
                out,
                PhysicalRect::new(
                    lx - kpad,
                    ly - kpad,
                    (kpad * 2 + 1) as u32,
                    (kpad * 2 + 1) as u32,
                ),
                mon_local,
            );
            let dragging = session.drag == DragMode::AdjustingCornerRadius;
            let hovering = dragging
                || session.hit_active_shape(session.cursor) == Some(ShapeHit::CornerRadius);
            if hovering {
                let right_x = rect.right() - mb.x;
                let x0 = lx.min(right_x) - 3;
                let x1 = lx.max(right_x) + 3;
                let lh = (3.0 * scale).ceil().max(4.0) as i32;
                push_clamped(
                    out,
                    PhysicalRect::new(x0, ly - lh, (x1 - x0).max(1) as u32, (lh * 2 + 1) as u32),
                    mon_local,
                );
            }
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
                let bx = (lx - bw / 2).clamp(8, (mb.width as i32 - bw - 8).max(8));
                let by = (ly - bh - (12.0 * scale).round() as i32).max(8);
                let br = PhysicalRect::new(bx, by, bw as u32, bh as u32);
                push_clamped(
                    out,
                    shadow_bounds(br, (2.0 * scale).round() as i32),
                    mon_local,
                );
            }
        }
    }
}

pub fn collect_mosaic_rect_bounds(
    rect: PhysicalRect,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let lx = rect.x - mb.x;
    let ly = rect.y - mb.y;
    let lw = rect.width as i32;
    let lh = rect.height as i32;
    let t = (2.0 * scale).ceil().max(2.0) as i32;
    // 4 条虚线框边条
    push_clamped(
        out,
        PhysicalRect::new(
            lx - t,
            ly - t,
            (lw + t * 2).max(0) as u32,
            (t * 2 + 1) as u32,
        ),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(
            lx - t,
            ly + lh - t,
            (lw + t * 2).max(0) as u32,
            (t * 2 + 1) as u32,
        ),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(
            lx - t,
            ly - t,
            (t * 2 + 1) as u32,
            (lh + t * 2).max(0) as u32,
        ),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(
            lx + lw - t,
            ly - t,
            (t * 2 + 1) as u32,
            (lh + t * 2).max(0) as u32,
        ),
        mon_local,
    );

    let handle_sz = (7.2 * scale).round().max(6.0) as i32;
    let half = handle_sz / 2;
    let pad = 3;
    let side = (handle_sz + pad * 2) as u32;
    for handle in ResizeHandle::ALL {
        let hp = handle.position_on(rect);
        push_clamped(
            out,
            PhysicalRect::new(
                hp.x - mb.x - half - pad,
                hp.y - mb.y - half - pad,
                side,
                side,
            ),
            mon_local,
        );
    }
}

pub fn collect_arrow_handle_bounds(
    start: PhysicalPoint,
    end: PhysicalPoint,
    control: Option<PhysicalPoint>,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let end_pad = (5.0 * scale + 3.0).ceil() as i32;
    let end_side = (end_pad * 2 + 1) as u32;
    for pt in [start, end] {
        push_clamped(
            out,
            PhysicalRect::new(
                pt.x - mb.x - end_pad,
                pt.y - mb.y - end_pad,
                end_side,
                end_side,
            ),
            mon_local,
        );
    }
    let mid = crate::canvas::quad_bezier_midpoint(start, control, end);
    let curve_pad = (8.5 * scale + 3.0).ceil() as i32;
    let curve_side = (curve_pad * 2 + 1) as u32;
    push_clamped(
        out,
        PhysicalRect::new(
            mid.x - mb.x - curve_pad,
            mid.y - mb.y - curve_pad,
            curve_side,
            curve_side,
        ),
        mon_local,
    );
}

pub fn collect_polyline_handle_bounds(
    points: &[PhysicalPoint],
    controls: &[Option<PhysicalPoint>],
    is_draft: bool,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let pad = (5.0 * scale + 3.0).ceil() as i32;
    let side = (pad * 2 + 1) as u32;
    for &pt in points {
        push_clamped(
            out,
            PhysicalRect::new(pt.x - mb.x - pad, pt.y - mb.y - pad, side, side),
            mon_local,
        );
    }
    if !is_draft {
        let curve_pad = (8.5 * scale + 3.0).ceil() as i32;
        let curve_side = (curve_pad * 2 + 1) as u32;
        for (seg_idx, w) in points.windows(2).enumerate() {
            let ctrl = controls.get(seg_idx).copied().flatten();
            let mid = crate::canvas::quad_bezier_midpoint(w[0], ctrl, w[1]);
            push_clamped(
                out,
                PhysicalRect::new(
                    mid.x - mb.x - curve_pad,
                    mid.y - mb.y - curve_pad,
                    curve_side,
                    curve_side,
                ),
                mon_local,
            );
        }
    }
}

pub fn collect_toolbar_bounds(
    session: &CaptureSession,
    layout: &crate::session::ToolbarLayout,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let bar_local = PhysicalRect::new(
        layout.bar_rect.x - mb.x,
        layout.bar_rect.y - mb.y,
        layout.bar_rect.width,
        layout.bar_rect.height,
    );
    push_clamped(
        out,
        shadow_bounds(bar_local, (3.0 * scale).round() as i32),
        mon_local,
    );

    if let Some(menu) = session.shape_menu_layout() {
        let menu_local = PhysicalRect::new(
            menu.rect.x - mb.x,
            menu.rect.y - mb.y,
            menu.rect.width,
            menu.rect.height,
        );
        push_clamped(
            out,
            shadow_bounds(menu_local, (3.5 * scale).round() as i32),
            mon_local,
        );
        return;
    }

    if let Some(menu) = session.toolbar_menu_layout() {
        let menu_local = PhysicalRect::new(
            menu.rect.x - mb.x,
            menu.rect.y - mb.y,
            menu.rect.width,
            menu.rect.height,
        );
        push_clamped(
            out,
            shadow_bounds(menu_local, (3.5 * scale).round() as i32),
            mon_local,
        );
        return;
    }

    if let Some(qr_menu) = session.qr_menu_layout() {
        let menu_local = PhysicalRect::new(
            qr_menu.rect.x - mb.x,
            qr_menu.rect.y - mb.y,
            qr_menu.rect.width,
            qr_menu.rect.height,
        );
        push_clamped(
            out,
            shadow_bounds(menu_local, (3.5 * scale).round() as i32),
            mon_local,
        );
        return;
    }

    if let Some(hovered_action) = session.hovered_action {
        let anchor_local = if hovered_action == ToolbarAction::ToggleArrowMenu {
            Some(PhysicalRect::new(
                layout.arrow_chevron_rect.x - mb.x,
                layout.arrow_chevron_rect.y - mb.y,
                layout.arrow_chevron_rect.width,
                layout.arrow_chevron_rect.height,
            ))
        } else if hovered_action == ToolbarAction::ToggleTextMenu {
            Some(PhysicalRect::new(
                layout.text_chevron_rect.x - mb.x,
                layout.text_chevron_rect.y - mb.y,
                layout.text_chevron_rect.width,
                layout.text_chevron_rect.height,
            ))
        } else if hovered_action == ToolbarAction::QrCode {
            layout
                .qr_button
                .map(|r| PhysicalRect::new(r.x - mb.x, r.y - mb.y, r.width, r.height))
        } else {
            layout
                .buttons
                .iter()
                .find(|b| b.action == hovered_action)
                .map(|btn| {
                    PhysicalRect::new(
                        btn.rect.x - mb.x,
                        btn.rect.y - mb.y,
                        btn.rect.width,
                        btn.rect.height,
                    )
                })
        };
        if let Some(btn_local) = anchor_local {
            let theme = ToolbarTheme::for_scale(scale);
            let (label, keys) = toolbar_action_tooltip(session, hovered_action);
            if !label.is_empty() {
                let (tip_w, tip_h, _, _) = measure_tooltip(label, keys, scale);
                let tip_x = (btn_local.x + btn_local.width as i32 / 2 - tip_w / 2)
                    .clamp(8, (mb.width as i32 - tip_w - 8).max(8));
                let tip_gap = theme.tooltip_gap;
                let tip_y = if bar_local.y - tip_gap - tip_h >= 4 {
                    bar_local.y - tip_gap - tip_h
                } else {
                    (bar_local.bottom() + tip_gap).min((mb.height as i32 - tip_h - 4).max(4))
                };
                let tip_rect = PhysicalRect::new(tip_x, tip_y, tip_w as u32, tip_h as u32);
                push_clamped(
                    out,
                    shadow_bounds(tip_rect, (2.5 * scale).round() as i32),
                    mon_local,
                );
            }
        }
    }
}

pub fn collect_style_bar_bounds(
    layout: &crate::session::StyleBarLayout,
    popup: Option<&PopupLayout>,
    mb: PhysicalRect,
    scale: f32,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let bar_local = PhysicalRect::new(
        layout.bar_rect.x - mb.x,
        layout.bar_rect.y - mb.y,
        layout.bar_rect.width,
        layout.bar_rect.height,
    );
    push_clamped(
        out,
        shadow_bounds(bar_local, (2.5 * scale).round() as i32),
        mon_local,
    );

    if let Some(pop) = popup {
        let (gr, extra_caret) = match pop {
            PopupLayout::LineStyles { rect, .. }
            | PopupLayout::ArrowStyles { rect, .. }
            | PopupLayout::StepFormats { rect, .. }
            | PopupLayout::MosaicEffects { rect, .. } => (*rect, 0),
            PopupLayout::Slider { rect, .. } => (*rect, (5.5 * scale).round().max(4.0) as i32 + 3),
        };
        let local_pop = PhysicalRect::new(gr.x - mb.x, gr.y - mb.y, gr.width, gr.height);
        let mut sb = shadow_bounds(local_pop, (3.0 * scale).round() as i32);
        if extra_caret > 0 {
            sb = PhysicalRect::new(
                sb.x,
                sb.y - extra_caret,
                sb.width,
                sb.height + (extra_caret * 2) as u32,
            );
        }
        push_clamped(out, sb, mon_local);
    }
}
