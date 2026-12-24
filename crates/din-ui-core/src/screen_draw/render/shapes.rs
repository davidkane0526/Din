//! 各种笔画与图形。

use super::super::state::HIGHLIGHTER_ALPHA;
use super::PremulBuf;
use din_core::{PhysicalPoint, Rgba};

pub fn draw_polyline(
    buf: &mut PremulBuf<'_>,
    points: &[PhysicalPoint],
    color: Rgba,
    thickness: f32,
) {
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

pub fn draw_capsule(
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
pub fn draw_highlighter(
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

pub fn draw_rect(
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

pub fn draw_ellipse(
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

pub fn draw_arrow(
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

pub fn fill_triangle(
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
