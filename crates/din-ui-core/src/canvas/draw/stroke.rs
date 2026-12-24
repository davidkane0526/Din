//! 线段、矩形、椭圆等基本笔画。

use super::super::LineStyle;
use super::geometry::{rounded_rect_outline_points, sample_quad_bezier};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

#[allow(clippy::too_many_arguments)]
pub fn draw_shape_rect(
    rect: PhysicalRect,
    color: Rgba,
    thickness: f32,
    style: LineStyle,
    filled: bool,
    corner_radius: f32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let r = corner_radius.min(rect.width.min(rect.height) as f32 * 0.5);
    if filled || (r > 0.5 && style == LineStyle::Solid) {
        let half_w = rect.width as f32 * 0.5;
        let half_h = rect.height as f32 * 0.5;
        let cx = (rect.x - origin.x) as f32 + half_w;
        let cy = (rect.y - origin.y) as f32 + half_h;
        let half_t = thickness * 0.5;
        let pad = if filled { 2.0 } else { half_t + 2.0 };
        let x0 = (cx - half_w - pad).floor() as i32;
        let y0 = (cy - half_h - pad).floor() as i32;
        let x1 = (cx + half_w + pad).ceil() as i32;
        let y1 = (cy + half_h + pad).ceil() as i32;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - (half_w - r);
                let dy = (py as f32 + 0.5 - cy).abs() - (half_h - r);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                let cov = if filled {
                    (0.5 - d).clamp(0.0, 1.0)
                } else {
                    (half_t + 0.5 - d.abs()).clamp(0.0, 1.0)
                };
                if cov > 0.0 {
                    put_pixel(bgra, width, height, px, py, color, cov, clip, origin);
                }
            }
        }
        return;
    }

    if r > 0.5 {
        // 虚线/点线圆角矩形：按圆角周界折线连续传递虚线相位，保证拐角过渡平滑。
        let pts = rounded_rect_outline_points(rect, r);
        let mut phase = 0.0;
        for pair in pts.windows(2) {
            phase = draw_styled_segment(
                pair[0], pair[1], color, thickness, style, phase, bgra, width, height, origin, clip,
            );
        }
        return;
    }

    let tl = PhysicalPoint::new(rect.x, rect.y);
    let tr = PhysicalPoint::new(rect.right(), rect.y);
    let br = PhysicalPoint::new(rect.right(), rect.bottom());
    let bl = PhysicalPoint::new(rect.x, rect.bottom());
    let p = draw_styled_segment(
        tl, tr, color, thickness, style, 0.0, bgra, width, height, origin, clip,
    );
    let p = draw_styled_segment(
        tr, br, color, thickness, style, p, bgra, width, height, origin, clip,
    );
    let p = draw_styled_segment(
        br, bl, color, thickness, style, p, bgra, width, height, origin, clip,
    );
    let _ = draw_styled_segment(
        bl, tl, color, thickness, style, p, bgra, width, height, origin, clip,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_polyline_with_curves(
    points: &[PhysicalPoint],
    controls: &[Option<PhysicalPoint>],
    color: Rgba,
    thickness: f32,
    line_style: LineStyle,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let mut phase = 0.0f32;
    for (idx, seg) in points.windows(2).enumerate() {
        if let Some(ctrl) = controls.get(idx).copied().flatten() {
            let sampled = sample_quad_bezier(seg[0], ctrl, seg[1]);
            for w in sampled.windows(2) {
                phase = draw_styled_segment(
                    w[0], w[1], color, thickness, line_style, phase, bgra, width, height, origin,
                    clip,
                );
            }
        } else {
            phase = draw_styled_segment(
                seg[0], seg[1], color, thickness, line_style, phase, bgra, width, height, origin,
                clip,
            );
        }
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub fn put_pixel(
    bgra: &mut [u8],
    width: usize,
    height: usize,
    x: i32,
    y: i32,
    c: Rgba,
    alpha_scale: f32,
    clip: Option<PhysicalRect>,
    origin: PhysicalPoint,
) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    if let Some(cl) = clip {
        if !cl.contains(PhysicalPoint::new(origin.x + x, origin.y + y)) {
            return;
        }
    }
    let a = ((c.a as f32) * alpha_scale).round().clamp(0.0, 255.0) as u32;
    if a == 0 {
        return;
    }
    let idx = (y as usize * width + x as usize) * 4;
    if a == 255 {
        bgra[idx] = c.b;
        bgra[idx + 1] = c.g;
        bgra[idx + 2] = c.r;
        bgra[idx + 3] = 255;
    } else {
        let inv = 255 - a;
        bgra[idx] = ((c.b as u32 * a + bgra[idx] as u32 * inv) / 255) as u8;
        bgra[idx + 1] = ((c.g as u32 * a + bgra[idx + 1] as u32 * inv) / 255) as u8;
        bgra[idx + 2] = ((c.r as u32 * a + bgra[idx + 2] as u32 * inv) / 255) as u8;
        bgra[idx + 3] = 255;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fill_circle_clipped(
    bgra: &mut [u8],
    width: usize,
    height: usize,
    cx: f32,
    cy: f32,
    r: f32,
    c: Rgba,
    clip: Option<PhysicalRect>,
    origin: PhysicalPoint,
) {
    let x0 = (cx - r - 1.0).floor() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                put_pixel(bgra, width, height, px, py, c, cov, clip, origin);
            }
        }
    }
}

/// 按给定虚线模式沿线段切分绘制，返回末端累计相位供折线/矩形连续衔接。
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_segment(
    a: PhysicalPoint,
    b: PhysicalPoint,
    color: Rgba,
    thickness: f32,
    style: LineStyle,
    start_phase: f32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) -> f32 {
    let pattern = style.pattern();
    let dx = (b.x - a.x) as f32;
    let dy = (b.y - a.y) as f32;
    let seg_len = dx.hypot(dy);
    if seg_len < 0.5 {
        return start_phase;
    }
    if pattern.is_empty() {
        draw_segment(a, b, color, thickness, bgra, width, height, origin, clip);
        return start_phase + seg_len;
    }

    let unit = thickness.max(2.0);
    let period: f32 = pattern.iter().sum::<f32>() * unit;
    let ux = dx / seg_len;
    let uy = dy / seg_len;

    let mut pos = 0.0f32;
    while pos < seg_len {
        let mut p = (start_phase + pos).rem_euclid(period);
        let mut draw = true;
        let mut rem_in_run = period;
        for &mult in pattern {
            let run_len = mult * unit;
            if p < run_len {
                rem_in_run = run_len - p;
                break;
            }
            p -= run_len;
            draw = !draw;
        }

        let step = rem_in_run.min(seg_len - pos).max(0.5);
        if draw {
            let p0 = PhysicalPoint::new(
                (a.x as f32 + ux * pos).round() as i32,
                (a.y as f32 + uy * pos).round() as i32,
            );
            let p1 = PhysicalPoint::new(
                (a.x as f32 + ux * (pos + step)).round() as i32,
                (a.y as f32 + uy * (pos + step)).round() as i32,
            );
            draw_segment(p0, p1, color, thickness, bgra, width, height, origin, clip);
        }
        pos += step;
    }

    start_phase + seg_len
}

#[allow(clippy::too_many_arguments)]
pub fn draw_segment(
    a: PhysicalPoint,
    b: PhysicalPoint,
    color: Rgba,
    thickness: f32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let ax = (a.x - origin.x) as f32;
    let ay = (a.y - origin.y) as f32;
    let bx = (b.x - origin.x) as f32;
    let by = (b.y - origin.y) as f32;
    let half = thickness * 0.5;
    let x0 = (ax.min(bx) - half - 2.0).floor() as i32;
    let y0 = (ay.min(by) - half - 2.0).floor() as i32;
    let x1 = (ax.max(bx) + half + 2.0).ceil() as i32;
    let y1 = (ay.max(by) + half + 2.0).ceil() as i32;
    let vx = bx - ax;
    let vy = by - ay;
    let len_sq = vx * vx + vy * vy;

    for py in y0..=y1 {
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let fy = py as f32 + 0.5;
            let t = if len_sq > 0.0001 {
                (((fx - ax) * vx + (fy - ay) * vy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dist = (fx - (ax + vx * t)).hypot(fy - (ay + vy * t)) - half;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                put_pixel(bgra, width, height, px, py, color, cov, clip, origin);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_ellipse(
    rect: PhysicalRect,
    color: Rgba,
    thickness: f32,
    style: LineStyle,
    filled: bool,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let rx = (rect.width as f32 * 0.5).max(1.0);
    let ry = (rect.height as f32 * 0.5).max(1.0);
    let cx = rect.x as f32 + rx;
    let cy = rect.y as f32 + ry;

    if filled || style == LineStyle::Solid {
        let lcx = cx - origin.x as f32;
        let lcy = cy - origin.y as f32;
        let half = thickness * 0.5;
        let pad = if filled { 2.0 } else { half + 2.0 };
        let x0 = (lcx - rx - pad).floor() as i32;
        let y0 = (lcy - ry - pad).floor() as i32;
        let x1 = (lcx + rx + pad).ceil() as i32;
        let y1 = (lcy + ry + pad).ceil() as i32;

        for py in y0..=y1 {
            for px in x0..=x1 {
                let nx = (px as f32 + 0.5 - lcx) / rx;
                let ny = (py as f32 + 0.5 - lcy) / ry;
                let norm = nx.hypot(ny);
                if norm < 0.0001 {
                    if filled {
                        put_pixel(bgra, width, height, px, py, color, 1.0, clip, origin);
                    }
                    continue;
                }
                let gx = nx / rx;
                let gy = ny / ry;
                let signed = (norm - 1.0) / gx.hypot(gy);
                let cov = if filled {
                    (0.5 - signed).clamp(0.0, 1.0)
                } else {
                    (half + 0.5 - signed.abs()).clamp(0.0, 1.0)
                };
                if cov > 0.0 {
                    put_pixel(bgra, width, height, px, py, color, cov, clip, origin);
                }
            }
        }
        return;
    }

    let steps = ((rx + ry) * 0.6).clamp(36.0, 180.0) as usize;
    let mut phase = 0.0f32;
    let mut prev = PhysicalPoint::new((cx + rx).round() as i32, cy.round() as i32);
    for i in 1..=steps {
        let theta = std::f32::consts::TAU * (i as f32 / steps as f32);
        let next = PhysicalPoint::new(
            (cx + theta.cos() * rx).round() as i32,
            (cy + theta.sin() * ry).round() as i32,
        );
        phase = draw_styled_segment(
            prev, next, color, thickness, style, phase, bgra, width, height, origin, clip,
        );
        prev = next;
    }
}
