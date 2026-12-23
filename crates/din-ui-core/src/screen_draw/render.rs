//! 屏幕画笔预乘 BGRA 光栅化与动态合成引擎（适配 `UpdateLayeredWindow` + `AC_SRC_ALPHA`）。

use din_core::{PhysicalPoint, Rgba};

use crate::text::rasterize_text_mask;

use super::state::{
    ActiveDraft, BoardMode, DrawItem, DrawShapeKind, LaserStroke, ScreenDrawState, TextDraft,
    HIGHLIGHTER_ALPHA, LASER_LIFETIME_MS,
};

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
                draw_highlighter(&mut buf, pts, color, thickness * 2.6)
            }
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

fn draw_polyline(buf: &mut PremulBuf<'_>, points: &[PhysicalPoint], color: Rgba, thickness: f32) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        draw_capsule(buf, points[0], points[0], color, thickness, color.a);
        return;
    }
    for seg in points.windows(2) {
        draw_capsule(buf, seg[0], seg[1], color, thickness, color.a);
    }
}

fn draw_capsule(
    buf: &mut PremulBuf<'_>,
    a: PhysicalPoint,
    b: PhysicalPoint,
    color: Rgba,
    thickness: f32,
    alpha: u8,
) {
    let radius = (thickness * 0.5).max(0.6);
    let pad = radius + 1.5;
    let x0 = (a.x.min(b.x) as f32 - pad).floor().max(0.0) as i32;
    let y0 = (a.y.min(b.y) as f32 - pad).floor().max(0.0) as i32;
    let x1 = (a.x.max(b.x) as f32 + pad).ceil().min(buf.w as f32) as i32;
    let y1 = (a.y.max(b.y) as f32 + pad).ceil().min(buf.h as f32) as i32;

    let vx = (b.x - a.x) as f32;
    let vy = (b.y - a.y) as f32;
    let len_sq = vx * vx + vy * vy;

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let wx = fx - a.x as f32;
            let wy = fy - a.y as f32;
            let t = if len_sq <= 1e-4 {
                0.0
            } else {
                ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
            };
            let dx = fx - (a.x as f32 + t * vx);
            let dy = fy - (a.y as f32 + t * vy);
            let d = (dx * dx + dy * dy).sqrt() - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let pa = ((alpha as f32) * cov).round() as u8;
                buf.blend(px, py, color, pa);
            }
        }
    }
}

/// 荧光笔先在局部覆盖率遮罩上取 max 覆盖率，避免自交折返处叠加变深，最后一次性按统一透明度混合。
fn draw_highlighter(
    buf: &mut PremulBuf<'_>,
    points: &[PhysicalPoint],
    color: Rgba,
    thickness: f32,
) {
    if points.is_empty() {
        return;
    }
    let radius = (thickness * 0.5).max(3.0);
    let pad = (radius + 2.0).ceil() as i32;
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for p in points {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    let bx0 = (min_x - pad).max(0);
    let by0 = (min_y - pad).max(0);
    let bx1 = (max_x + pad).min(buf.w as i32);
    let by1 = (max_y + pad).min(buf.h as i32);
    if bx1 <= bx0 || by1 <= by0 {
        return;
    }
    let bw = (bx1 - bx0) as usize;
    let bh = (by1 - by0) as usize;
    let mut mask = vec![0u8; bw * bh];

    let seg_count = points.len().saturating_sub(1).max(1);
    for i in 0..seg_count {
        let a = points[i];
        let b = points[(i + 1).min(points.len() - 1)];
        let sx0 = (a.x.min(b.x) - pad).max(bx0);
        let sy0 = (a.y.min(b.y) - pad).max(by0);
        let sx1 = (a.x.max(b.x) + pad).min(bx1);
        let sy1 = (a.y.max(b.y) + pad).min(by1);
        let vx = (b.x - a.x) as f32;
        let vy = (b.y - a.y) as f32;
        let len_sq = vx * vx + vy * vy;
        for py in sy0..sy1 {
            let fy = py as f32 + 0.5;
            let row = (py - by0) as usize * bw;
            for px in sx0..sx1 {
                let fx = px as f32 + 0.5;
                let wx = fx - a.x as f32;
                let wy = fy - a.y as f32;
                let t = if len_sq <= 1e-4 {
                    0.0
                } else {
                    ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
                };
                let dx = fx - (a.x as f32 + t * vx);
                let dy = fy - (a.y as f32 + t * vy);
                let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - radius)).clamp(0.0, 1.0);
                let ucov = (cov * 255.0).round() as u8;
                let slot = &mut mask[row + (px - bx0) as usize];
                if ucov > *slot {
                    *slot = ucov;
                }
            }
        }
    }

    for my in 0..bh {
        let py = by0 + my as i32;
        let row = my * bw;
        for mx in 0..bw {
            let m = mask[row + mx];
            if m > 0 {
                let alpha = ((m as u32 * HIGHLIGHTER_ALPHA as u32 + 127) / 255) as u8;
                buf.blend(bx0 + mx as i32, py, color, alpha);
            }
        }
    }
}

fn draw_rect(
    buf: &mut PremulBuf<'_>,
    start: PhysicalPoint,
    end: PhysicalPoint,
    color: Rgba,
    thickness: f32,
) {
    let x0 = start.x.min(end.x) as f32;
    let y0 = start.y.min(end.y) as f32;
    let x1 = start.x.max(end.x) as f32;
    let y1 = start.y.max(end.y) as f32;
    let hw = (x1 - x0) * 0.5;
    let hh = (y1 - y0) * 0.5;
    if hw < 1.0 || hh < 1.0 {
        return;
    }
    let cx = x0 + hw;
    let cy = y0 + hh;
    let r = 4.0f32.min(hw).min(hh);
    let half_t = (thickness * 0.5).max(0.6);
    let pad = (half_t + 1.5).ceil() as i32;
    let px0 = (x0.floor() as i32 - pad).max(0);
    let py0 = (y0.floor() as i32 - pad).max(0);
    let px1 = (x1.ceil() as i32 + pad).min(buf.w as i32);
    let py1 = (y1.ceil() as i32 + pad).min(buf.h as i32);

    for py in py0..py1 {
        let qy = (py as f32 + 0.5 - cy).abs() - (hh - r);
        for px in px0..px1 {
            let qx = (px as f32 + 0.5 - cx).abs() - (hw - r);
            let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
            let inside = qx.max(qy).min(0.0);
            let sd = (outside + inside - r).abs() - half_t;
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 {
                buf.blend(px, py, color, (255.0 * cov).round() as u8);
            }
        }
    }
}

fn draw_ellipse(
    buf: &mut PremulBuf<'_>,
    start: PhysicalPoint,
    end: PhysicalPoint,
    color: Rgba,
    thickness: f32,
) {
    let x0 = start.x.min(end.x) as f32;
    let y0 = start.y.min(end.y) as f32;
    let x1 = start.x.max(end.x) as f32;
    let y1 = start.y.max(end.y) as f32;
    let rx = (x1 - x0) * 0.5;
    let ry = (y1 - y0) * 0.5;
    if rx < 1.0 || ry < 1.0 {
        return;
    }
    let cx = x0 + rx;
    let cy = y0 + ry;
    let half_t = (thickness * 0.5).max(0.6);
    let pad = (half_t + 1.5).ceil() as i32;
    let px0 = (x0.floor() as i32 - pad).max(0);
    let py0 = (y0.floor() as i32 - pad).max(0);
    let px1 = (x1.ceil() as i32 + pad).min(buf.w as i32);
    let py1 = (y1.ceil() as i32 + pad).min(buf.h as i32);

    for py in py0..py1 {
        let dy = py as f32 + 0.5 - cy;
        let ny = dy / ry;
        for px in px0..px1 {
            let dx = px as f32 + 0.5 - cx;
            let nx = dx / rx;
            let f = nx * nx + ny * ny - 1.0;
            let gx = 2.0 * dx / (rx * rx);
            let gy = 2.0 * dy / (ry * ry);
            let grad = (gx * gx + gy * gy).sqrt().max(1e-5);
            let sd = (f / grad).abs() - half_t;
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 {
                buf.blend(px, py, color, (255.0 * cov).round() as u8);
            }
        }
    }
}

fn draw_arrow(
    buf: &mut PremulBuf<'_>,
    start: PhysicalPoint,
    end: PhysicalPoint,
    color: Rgba,
    thickness: f32,
) {
    let dx = (end.x - start.x) as f32;
    let dy = (end.y - start.y) as f32;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 2.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head_len = (thickness * 3.4).clamp(12.0, len * 0.65);
    let head_w = head_len * 0.62;
    let shaft_end = PhysicalPoint::new(
        (end.x as f32 - ux * head_len * 0.65).round() as i32,
        (end.y as f32 - uy * head_len * 0.65).round() as i32,
    );
    draw_capsule(buf, start, shaft_end, color, thickness, color.a);

    let bx = end.x as f32 - ux * head_len;
    let by = end.y as f32 - uy * head_len;
    let px = -uy * head_w;
    let py = ux * head_w;
    fill_triangle(
        buf,
        (end.x as f32, end.y as f32),
        (bx + px, by + py),
        (bx - px, by - py),
        color,
    );
}

fn fill_triangle(
    buf: &mut PremulBuf<'_>,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    color: Rgba,
) {
    let x0 = (a.0.min(b.0).min(c.0) - 1.5).floor().max(0.0) as i32;
    let y0 = (a.1.min(b.1).min(c.1) - 1.5).floor().max(0.0) as i32;
    let x1 = (a.0.max(b.0).max(c.0) + 1.5).ceil().min(buf.w as f32) as i32;
    let y1 = (a.1.max(b.1).max(c.1) + 1.5).ceil().min(buf.h as f32) as i32;

    let area_sign = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).signum();
    if area_sign == 0.0 {
        return;
    }
    let edges = [(a, b), (b, c), (c, a)];
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let mut min_dist = f32::INFINITY;
            let mut inside = true;
            for &(p0, p1) in &edges {
                let ex = p1.0 - p0.0;
                let ey = p1.1 - p0.1;
                let vx = fx - p0.0;
                let vy = fy - p0.1;
                let cross = (ex * vy - ey * vx) * area_sign;
                if cross < 0.0 {
                    inside = false;
                }
                let elen2 = (ex * ex + ey * ey).max(1e-6);
                let t = ((vx * ex + vy * ey) / elen2).clamp(0.0, 1.0);
                let dx = vx - ex * t;
                let dy = vy - ey * t;
                min_dist = min_dist.min((dx * dx + dy * dy).sqrt());
            }
            let sd = if inside { -min_dist } else { min_dist };
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 {
                buf.blend(px, py, color, (255.0 * cov).round() as u8);
            }
        }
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
mod tests {
    use din_core::PhysicalRect;

    use super::super::state::{DrawTool, SPOTLIGHT_DIM_ALPHA};
    use super::*;

    #[test]
    fn transparent_vs_click_through_and_board_backgrounds() {
        let bounds = PhysicalRect::new(0, 0, 80, 60);
        let mut st = ScreenDrawState::new(bounds, 1.0);
        let mut buf = vec![0u8; 80 * 60 * 4];

        render_static_layer(&st, &mut buf);
        assert_eq!(&buf[0..4], &[0, 0, 0, 1]);

        st.toggle_click_through();
        render_static_layer(&st, &mut buf);
        assert_eq!(&buf[0..4], &[0, 0, 0, 0]);

        st.set_board(BoardMode::Whiteboard);
        render_static_layer(&st, &mut buf);
        assert_eq!(&buf[0..4], &[0xFC, 0xFA, 0xF8, 255]);

        st.set_board(BoardMode::Blackboard);
        render_static_layer(&st, &mut buf);
        assert_eq!(&buf[0..4], &[0x27, 0x18, 0x11, 255]);
    }

    #[test]
    fn highlighter_laser_and_spotlight_maintain_premul_invariants() {
        let bounds = PhysicalRect::new(0, 0, 160, 120);
        let mut st = ScreenDrawState::new(bounds, 1.0);
        st.select_tool(DrawTool::Highlighter);
        st.begin_pointer(PhysicalPoint::new(20, 40), 10);
        st.move_pointer(PhysicalPoint::new(80, 40), false, 20);
        st.move_pointer(PhysicalPoint::new(30, 40), false, 30);
        st.end_pointer();

        let mut static_buf = vec![0u8; 160 * 120 * 4];
        render_static_layer(&st, &mut static_buf);
        let off = (40 * 160 + 50) * 4;
        // 重叠往返处透明度仍严格受限于 HIGHLIGHTER_ALPHA + 背景 1
        assert!(static_buf[off + 3] <= HIGHLIGHTER_ALPHA + 2);
        for px in static_buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }

        // Laser + Spotlight composite
        st.select_tool(DrawTool::Laser);
        st.begin_pointer(PhysicalPoint::new(100, 90), 1000);
        st.move_pointer(PhysicalPoint::new(130, 90), false, 1100);
        st.end_pointer();
        st.toggle_spotlight(PhysicalPoint::new(60, 60));
        st.spotlight.radius = 25.0;

        let mut dyn_buf = vec![0u8; 160 * 120 * 4];
        composite_dynamic_frame(&st, &static_buf, &mut dyn_buf, 1200, false);
        let center_off = (60 * 160 + 60) * 4;
        let corner_off = 0;
        assert!(dyn_buf[center_off + 3] <= 2);
        assert!(dyn_buf[corner_off + 3] >= SPOTLIGHT_DIM_ALPHA);
        for px in dyn_buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }

    #[test]
    fn ink_visible_false_hides_items_without_deleting() {
        let bounds = PhysicalRect::new(0, 0, 80, 60);
        let mut st = ScreenDrawState::new(bounds, 1.0);
        st.begin_pointer(PhysicalPoint::new(10, 10), 10);
        st.move_pointer(PhysicalPoint::new(50, 40), false, 20);
        st.end_pointer();
        assert_eq!(st.items.len(), 1);

        st.toggle_ink_visible();
        let mut buf = vec![0u8; 80 * 60 * 4];
        render_static_layer(&st, &mut buf);
        for px in buf.as_chunks::<4>().0 {
            assert_eq!(*px, [0, 0, 0, 1]);
        }
        assert_eq!(st.items.len(), 1);
    }

    #[test]
    fn line_shape_renders_visible_premul_pixels() {
        let bounds = PhysicalRect::new(0, 0, 80, 60);
        let mut st = ScreenDrawState::new(bounds, 1.0);
        st.select_shape_kind(DrawShapeKind::Line);
        st.begin_pointer(PhysicalPoint::new(10, 30), 10);
        st.move_pointer(PhysicalPoint::new(70, 30), false, 20);
        assert!(st.end_pointer());

        let mut buf = vec![0u8; 80 * 60 * 4];
        render_static_layer(&st, &mut buf);
        let mid = (30 * 80 + 40) * 4;
        assert!(buf[mid + 3] > 200);
        for px in buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }
}
