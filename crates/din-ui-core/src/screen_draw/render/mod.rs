//! 屏幕画笔预乘 BGRA 光栅化与动态合成引擎（适配 `UpdateLayeredWindow` + `AC_SRC_ALPHA`）。

mod cursor;
mod shapes;

pub use cursor::trace_cursor;

use self::shapes::{
    draw_arrow, draw_capsule, draw_ellipse, draw_highlighter, draw_polyline, draw_rect,
};
use super::state::{
    ActiveDraft, BoardMode, DrawItem, DrawShapeKind, LaserStroke, ScreenDrawState, TextDraft,
    HIGHLIGHTER_WIDTH, LASER_LIFETIME_MS,
};
use crate::text::rasterize_text_mask;
use din_core::{PhysicalPoint, Rgba};

struct PremulBuf<'a> {
    bgra: &'a mut [u8],
    w: usize,
    h: usize,
}

impl<'a> PremulBuf<'a> {
    #[inline]
    fn blend(&mut self, x: i32, y: i32, color: Rgba, alpha: u8) {
        if alpha == 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let idx = (y as usize * self.w + x as usize) * 4;
        let a = alpha as u32;
        if a == 255 {
            self.bgra[idx] = color.b;
            self.bgra[idx + 1] = color.g;
            self.bgra[idx + 2] = color.r;
            self.bgra[idx + 3] = 255;
            return;
        }
        let inv = 255 - a;
        let src_b = (color.b as u32 * a + 127) / 255;
        let src_g = (color.g as u32 * a + 127) / 255;
        let src_r = (color.r as u32 * a + 127) / 255;
        self.bgra[idx] = (src_b + (self.bgra[idx] as u32 * inv + 127) / 255).min(255) as u8;
        self.bgra[idx + 1] = (src_g + (self.bgra[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
        self.bgra[idx + 2] = (src_r + (self.bgra[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
        self.bgra[idx + 3] = (a + (self.bgra[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
    }

    #[inline]
    fn blend_dark_scrim(&mut self, idx: usize, alpha: u8) {
        let inv = 255 - alpha as u32;
        self.bgra[idx] = ((self.bgra[idx] as u32 * inv + 127) / 255) as u8;
        self.bgra[idx + 1] = ((self.bgra[idx + 1] as u32 * inv + 127) / 255) as u8;
        self.bgra[idx + 2] = ((self.bgra[idx + 2] as u32 * inv + 127) / 255) as u8;
        self.bgra[idx + 3] =
            (alpha as u32 + (self.bgra[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
    }
}

pub fn render_static_layer(state: &ScreenDrawState, bgra: &mut [u8]) {
    let w = state.bounds.width as usize;
    let h = state.bounds.height as usize;
    let needed = w * h * 4;
    if bgra.len() < needed {
        return;
    }
    let bg_pixel: [u8; 4] = match state.board {
        BoardMode::Transparent => {
            if state.click_through {
                [0, 0, 0, 0]
            } else {
                // alpha = 1（肉眼不可见，确保透明模式下桌面仍可完整拦截鼠标点击）
                [0, 0, 0, 1]
            }
        }
        BoardMode::Whiteboard => [0xFC, 0xFA, 0xF8, 255],
        BoardMode::Blackboard => [0x27, 0x18, 0x11, 255],
    };
    for px in bgra[..needed].as_chunks_mut::<4>().0 {
        *px = bg_pixel;
    }

    let mut buf = PremulBuf {
        bgra: &mut bgra[..needed],
        w,
        h,
    };
    if state.ink_visible {
        for item in &state.items {
            if !state.is_color_hidden(item.color()) {
                draw_item(&mut buf, item);
            }
        }
    }
}

pub fn composite_dynamic_frame(
    state: &ScreenDrawState,
    static_bgra: &[u8],
    dst_bgra: &mut [u8],
    now_ms: u64,
    caret_visible: bool,
) {
    let w = state.bounds.width as usize;
    let h = state.bounds.height as usize;
    let needed = w * h * 4;
    if static_bgra.len() < needed || dst_bgra.len() < needed {
        return;
    }
    dst_bgra[..needed].copy_from_slice(&static_bgra[..needed]);

    let mut buf = PremulBuf {
        bgra: &mut dst_bgra[..needed],
        w,
        h,
    };

    if let Some(draft) = &state.draft {
        let color = state.current_color();
        let thickness = state.current_stroke_width();
        match draft {
            ActiveDraft::Pen(pts) => draw_polyline(&mut buf, pts, color, thickness),
            ActiveDraft::Highlighter(pts) => {
                draw_highlighter(&mut buf, pts, color, thickness * HIGHLIGHTER_WIDTH)
            }
            // 取样轨迹保持细而清晰，不为长距离扫选分配整块荧光笔遮罩。
            ActiveDraft::Trace(pts) => draw_polyline(
                &mut buf,
                pts,
                Rgba::new(0, 144, 255, 164),
                3.0 * state.scale,
            ),
            ActiveDraft::Shape { kind, start, end } => match kind {
                DrawShapeKind::Line => {
                    draw_capsule(&mut buf, *start, *end, color, thickness, color.a)
                }
                DrawShapeKind::Arrow => draw_arrow(&mut buf, *start, *end, color, thickness),
                DrawShapeKind::Circle | DrawShapeKind::Ellipse => {
                    draw_ellipse(&mut buf, *start, *end, color, thickness)
                }
                DrawShapeKind::Rect => draw_rect(&mut buf, *start, *end, color, thickness),
            },
        }
    }

    if let Some(td) = &state.text_draft {
        draw_text_draft(&mut buf, td, caret_visible);
    }

    for stroke in &state.laser_strokes {
        draw_laser_stroke(&mut buf, stroke, now_ms);
    }

    if state.spotlight.enabled {
        draw_spotlight(
            &mut buf,
            state.spotlight.center,
            state.spotlight.radius,
            state.spotlight.dim_alpha,
            state.scale,
        );
    }
}

fn draw_item(buf: &mut PremulBuf<'_>, item: &DrawItem) {
    match item {
        DrawItem::Pen {
            points,
            color,
            thickness,
        } => draw_polyline(buf, points, *color, *thickness),
        DrawItem::Highlighter {
            points,
            color,
            thickness,
        } => draw_highlighter(buf, points, *color, *thickness),
        DrawItem::Line {
            start,
            end,
            color,
            thickness,
        } => draw_capsule(buf, *start, *end, *color, *thickness, color.a),
        DrawItem::Rect {
            start,
            end,
            color,
            thickness,
        } => draw_rect(buf, *start, *end, *color, *thickness),
        DrawItem::Ellipse {
            start,
            end,
            color,
            thickness,
        } => draw_ellipse(buf, *start, *end, *color, *thickness),
        DrawItem::Arrow {
            start,
            end,
            color,
            thickness,
        } => draw_arrow(buf, *start, *end, *color, *thickness),
        DrawItem::Text {
            pos,
            text,
            color,
            font_size,
        } => draw_text_item(buf, *pos, text, *color, *font_size),
    }
}

fn draw_text_item(
    buf: &mut PremulBuf<'_>,
    pos: PhysicalPoint,
    text: &str,
    color: Rgba,
    font_size: u32,
) {
    if text.is_empty() {
        return;
    }
    let Some((mask, mw, mh)) = rasterize_text_mask(text, font_size as i32, true, false, false)
    else {
        return;
    };
    let is_dark = (color.r as u16 + color.g as u16 + color.b as u16) < 280;
    let outline = if is_dark {
        Rgba::new(255, 255, 255, 220)
    } else {
        Rgba::new(15, 23, 42, 220)
    };
    for dy in 0..mh as i32 {
        let row = dy as usize * mw;
        for dx in 0..mw as i32 {
            let a = mask[row + dx as usize];
            if a < 16 {
                continue;
            }
            for &(ox, oy) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
                buf.blend(
                    pos.x + dx + ox,
                    pos.y + dy + oy,
                    outline,
                    ((a as u32 * outline.a as u32 + 127) / 255) as u8,
                );
            }
        }
    }
    for dy in 0..mh as i32 {
        let row = dy as usize * mw;
        for dx in 0..mw as i32 {
            let a = mask[row + dx as usize];
            if a > 0 {
                buf.blend(pos.x + dx, pos.y + dy, color, a);
            }
        }
    }
}

fn draw_text_draft(buf: &mut PremulBuf<'_>, td: &TextDraft, caret_visible: bool) {
    draw_text_item(buf, td.pos, &td.text, td.color, td.font_size);
    let (mw, mh) = if td.text.is_empty() {
        (0usize, td.font_size as usize)
    } else {
        rasterize_text_mask(&td.text, td.font_size as i32, true, false, false)
            .map(|(_, w, h)| (w, h))
            .unwrap_or((0, td.font_size as usize))
    };
    let box_w = (mw as i32 + 16).max(60);
    let box_h = (mh as i32 + 10).max(td.font_size as i32 + 8);
    draw_rect(
        buf,
        PhysicalPoint::new(td.pos.x - 6, td.pos.y - 4),
        PhysicalPoint::new(td.pos.x - 6 + box_w, td.pos.y - 4 + box_h),
        Rgba::new(0x06, 0xB6, 0xD4, 0xFF),
        1.5,
    );
    if caret_visible {
        let cx = td.pos.x + mw as i32 + 2;
        let cy0 = td.pos.y + 2;
        let cy1 = cy0 + td.font_size as i32;
        draw_capsule(
            buf,
            PhysicalPoint::new(cx, cy0),
            PhysicalPoint::new(cx, cy1),
            td.color,
            2.0,
            255,
        );
    }
}

fn draw_laser_stroke(buf: &mut PremulBuf<'_>, stroke: &LaserStroke, now_ms: u64) {
    if stroke.points.is_empty() {
        return;
    }
    let white_core = Rgba::new(
        stroke.color.r.saturating_add(110),
        stroke.color.g.saturating_add(110),
        stroke.color.b.saturating_add(110),
        255,
    );
    let seg_count = stroke.points.len().saturating_sub(1).max(1);
    for i in 0..seg_count {
        let p0 = stroke.points[i];
        let p1 = stroke.points[(i + 1).min(stroke.points.len() - 1)];
        let age = now_ms.saturating_sub(p1.born_ms);
        if age >= LASER_LIFETIME_MS {
            continue;
        }
        let life = 1.0 - age as f32 / LASER_LIFETIME_MS as f32;
        let glow_w = stroke.thickness * 1.9 * (0.4 + 0.6 * life);
        let glow_a = (150.0 * life).round().clamp(0.0, 255.0) as u8;
        draw_capsule(buf, p0.pos, p1.pos, stroke.color, glow_w, glow_a);

        let core_w = stroke.thickness * 0.72 * (0.3 + 0.7 * life);
        let core_a = (255.0 * life).round().clamp(0.0, 255.0) as u8;
        draw_capsule(buf, p0.pos, p1.pos, white_core, core_w, core_a);
    }
}

fn draw_spotlight(
    buf: &mut PremulBuf<'_>,
    center: PhysicalPoint,
    radius: f32,
    dim_alpha: u8,
    scale: f32,
) {
    let feather = 24.0 * scale;
    let r_inner = radius.max(20.0);
    let r_outer = r_inner + feather;
    let r_outer_sq = r_outer * r_outer;
    let cx = center.x as f32;
    let cy = center.y as f32;
    let rx0 = (cx - r_outer - 2.0).floor().max(0.0) as usize;
    let rx1 = (cx + r_outer + 2.0).ceil().min(buf.w as f32) as usize;
    let ry0 = (cy - r_outer - 2.0).floor().max(0.0) as usize;
    let ry1 = (cy + r_outer + 2.0).ceil().min(buf.h as f32) as usize;
    let rim_color = Rgba::new(0x22, 0xD3, 0xEE, 0xFF);

    for py in 0..buf.h {
        let row = py * buf.w;
        if py < ry0 || py >= ry1 {
            for px in 0..buf.w {
                buf.blend_dark_scrim((row + px) * 4, dim_alpha);
            }
            continue;
        }
        for px in 0..rx0 {
            buf.blend_dark_scrim((row + px) * 4, dim_alpha);
        }
        let dy = py as f32 + 0.5 - cy;
        for px in rx0..rx1 {
            let dx = px as f32 + 0.5 - cx;
            let d2 = dx * dx + dy * dy;
            if d2 >= r_outer_sq {
                buf.blend_dark_scrim((row + px) * 4, dim_alpha);
                continue;
            }
            let d = d2.sqrt();
            if d > r_inner {
                let t = ((d - r_inner) / feather).clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                let a = (dim_alpha as f32 * smooth).round() as u8;
                if a > 0 {
                    buf.blend_dark_scrim((row + px) * 4, a);
                }
            }
            let rim_d = (d - r_inner).abs() - 0.85 * scale;
            let rim_cov = (0.5 - rim_d).clamp(0.0, 1.0);
            if rim_cov > 0.0 {
                buf.blend(
                    px as i32,
                    py as i32,
                    rim_color,
                    (170.0 * rim_cov).round() as u8,
                );
            }
        }
        for px in rx1..buf.w {
            buf.blend_dark_scrim((row + px) * 4, dim_alpha);
        }
    }
}

#[cfg(test)]
mod tests;
