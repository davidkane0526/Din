//! 选区边框。

use super::super::{push_clamped, shadow_bounds};
use crate::session::{compute_region_pill_local_rect, ResizeHandle};
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ACCENT, CONTRAST_OUTLINE, WHITE};
use din_core::{PhysicalRect, Rgba};

#[allow(clippy::too_many_arguments)]
pub fn collect_region_frame_bounds(
    sel: PhysicalRect,
    mb: PhysicalRect,
    scale: f32,
    with_handles: bool,
    show_pill: bool,
    label: &str,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let lx = sel.x - mb.x;
    let ly = sel.y - mb.y;
    let lw = sel.width as i32;
    let lh = sel.height as i32;
    let border = if with_handles {
        (1.5 * scale).round().max(1.0) as i32
    } else {
        (2.0 * scale).round().max(2.0) as i32
    };
    let t = border + 2;

    // 4 条边框细条（不覆盖选区内部）
    push_clamped(
        out,
        PhysicalRect::new(lx - t, ly - t, (lw + t * 2).max(0) as u32, (t + 1) as u32),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(
            lx - t,
            ly + lh - 1,
            (lw + t * 2).max(0) as u32,
            (t + 1) as u32,
        ),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(lx - t, ly, (t + 1) as u32, lh.max(0) as u32),
        mon_local,
    );
    push_clamped(
        out,
        PhysicalRect::new(lx + lw - 1, ly, (t + 1) as u32, lh.max(0) as u32),
        mon_local,
    );

    if with_handles {
        let handle_r = 4.2 * scale;
        let pad = (handle_r + scale + 3.0).ceil() as i32;
        let side = (pad * 2 + 1) as u32;
        for handle in ResizeHandle::ALL {
            let hp = handle.position_on(sel);
            push_clamped(
                out,
                PhysicalRect::new(hp.x - mb.x - pad, hp.y - mb.y - pad, side, side),
                mon_local,
            );
        }
    }

    if show_pill {
        if let Some(pill_rect) = compute_region_pill_local_rect(sel, mb, scale, label) {
            push_clamped(
                out,
                shadow_bounds(pill_rect, (2.0 * scale).round() as i32),
                mon_local,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_region_frame(
    surface: &mut Surface<'_>,
    sel: PhysicalRect,
    mb: PhysicalRect,
    scale: f32,
    with_handles: bool,
    badge_highlighted: bool,
    show_pill: bool,
    label: &str,
    texts: &mut Vec<TextRun>,
) {
    let lx = sel.x - mb.x;
    let ly = sel.y - mb.y;
    let lw = sel.width as i32;
    let lh = sel.height as i32;
    let border = if with_handles {
        (1.5 * scale).round().max(1.0) as i32
    } else {
        (2.0 * scale).round().max(2.0) as i32
    };

    surface.stroke_rect(
        lx - border - 1,
        ly - border - 1,
        lw + (border + 1) * 2,
        lh + (border + 1) * 2,
        1,
        CONTRAST_OUTLINE,
    );
    surface.stroke_rect(
        lx - border,
        ly - border,
        lw + border * 2,
        lh + border * 2,
        border,
        ACCENT,
    );

    if with_handles {
        let handle_r = 4.2 * scale;
        for handle in ResizeHandle::ALL {
            let hp = handle.position_on(sel);
            let hx = (hp.x - mb.x) as f32;
            let hy = (hp.y - mb.y) as f32;
            surface.fill_circle(hx, hy + scale, handle_r + 1.0, Rgba::new(0, 0, 0, 90));
            surface.fill_circle(hx, hy, handle_r, WHITE);
            surface.stroke_circle(hx, hy, handle_r, 1.5 * scale, ACCENT);
        }
    }

    if show_pill {
        if let Some(pill_rect) = compute_region_pill_local_rect(sel, mb, scale, label) {
            let radius = 6.0 * scale;
            surface.draw_material_panel(
                pill_rect,
                radius,
                (2.0 * scale).round() as i32,
                ov().bg,
                scale,
            );
            surface.stroke_rounded_rect(
                pill_rect,
                radius,
                if badge_highlighted { 1.5 } else { 1.0 },
                if badge_highlighted {
                    ACCENT
                } else {
                    ov().border
                },
            );

            texts.push(TextRun {
                x: pill_rect.x,
                y: pill_rect.y,
                width: pill_rect.width as i32,
                height: pill_rect.height as i32,
                text: label.to_owned(),
                style: TextStyle::UiSemibold,
                align: TextAlign::Center,
                color: ov().text_primary,
            });
        }
    }
}

pub fn expand_rect(r: PhysicalRect, pad: i32) -> PhysicalRect {
    PhysicalRect::new(
        r.x - pad,
        r.y - pad,
        (r.width as i32 + pad * 2).max(0) as u32,
        (r.height as i32 + pad * 2).max(0) as u32,
    )
}
