//! 各种箭头。

use super::super::ArrowStyle;
use super::geometry::{edge_fn, sample_quad_bezier, trim_polyline_end, trim_polyline_start};
use super::stroke::{draw_segment, put_pixel};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

#[allow(clippy::too_many_arguments)]
pub fn draw_arrow(
    start: PhysicalPoint,
    end: PhysicalPoint,
    control: Option<PhysicalPoint>,
    color: Rgba,
    thickness: f32,
    style: ArrowStyle,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let dx = (end.x - start.x) as f32;
    let dy = (end.y - start.y) as f32;
    let len = dx.hypot(dy);
    if len < 4.0 && control.is_none() {
        return;
    }
    let base_ux = if len > 0.5 { dx / len } else { 1.0 };
    let base_uy = if len > 0.5 { dy / len } else { 0.0 };

    // 起点与终点的切向单位向量（直线时与弦方向一致，曲线时沿二次贝塞尔端点切线方向）。
    let (ux0, uy0, ux1, uy1) = if let Some(c) = control {
        let sdx = (c.x - start.x) as f32;
        let sdy = (c.y - start.y) as f32;
        let slen = sdx.hypot(sdy);
        let (u0x, u0y) = if slen > 1.0 {
            (sdx / slen, sdy / slen)
        } else {
            (base_ux, base_uy)
        };
        let edx = (end.x - c.x) as f32;
        let edy = (end.y - c.y) as f32;
        let elen = edx.hypot(edy);
        let (u1x, u1y) = if elen > 1.0 {
            (edx / elen, edy / elen)
        } else {
            (base_ux, base_uy)
        };
        (u0x, u0y, u1x, u1y)
    } else {
        (base_ux, base_uy, base_ux, base_uy)
    };

    let head = (thickness * 3.6).clamp(14.0, 56.0);
    let wing = head * 0.56;

    if let Some(c) = control {
        let curve_pts = sample_quad_bezier(start, c, end);
        match style {
            ArrowStyle::Tapered => {
                let shaft = trim_polyline_end(&curve_pts, head * 0.72);
                let w0 = (thickness * 0.25).max(1.2);
                let w1 = thickness * 1.15;
                let total_segs = shaft.len().saturating_sub(1).max(1) as f32;
                for (i, w) in shaft.windows(2).enumerate() {
                    let t0 = i as f32 / total_segs;
                    let t1 = (i + 1) as f32 / total_segs;
                    draw_tapered_shaft(
                        w[0],
                        w[1],
                        w0 + (w1 - w0) * t0,
                        w0 + (w1 - w0) * t1,
                        color,
                        bgra,
                        width,
                        height,
                        origin,
                        clip,
                    );
                }
                draw_filled_arrowhead(
                    end, ux1, uy1, head, wing, color, bgra, width, height, origin, clip,
                );
            }
            ArrowStyle::OpenSingle => {
                for w in curve_pts.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_open_arrowhead(
                    end, ux1, uy1, head, wing, color, thickness, bgra, width, height, origin, clip,
                );
            }
            ArrowStyle::OpenDouble => {
                for w in curve_pts.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_open_arrowhead(
                    end, ux1, uy1, head, wing, color, thickness, bgra, width, height, origin, clip,
                );
                draw_open_arrowhead(
                    start, -ux0, -uy0, head, wing, color, thickness, bgra, width, height, origin,
                    clip,
                );
            }
            ArrowStyle::FilledSingle => {
                let shaft = trim_polyline_end(&curve_pts, head * 0.7);
                for w in shaft.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_filled_arrowhead(
                    end, ux1, uy1, head, wing, color, bgra, width, height, origin, clip,
                );
            }
            ArrowStyle::FilledDouble => {
                let shaft =
                    trim_polyline_start(&trim_polyline_end(&curve_pts, head * 0.7), head * 0.7);
                for w in shaft.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_filled_arrowhead(
                    end, ux1, uy1, head, wing, color, bgra, width, height, origin, clip,
                );
                draw_filled_arrowhead(
                    start, -ux0, -uy0, head, wing, color, bgra, width, height, origin, clip,
                );
            }
            ArrowStyle::Dimension => {
                for w in curve_pts.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_end_bar(
                    start, ux0, uy0, wing, color, thickness, bgra, width, height, origin, clip,
                );
                draw_end_bar(
                    end, ux1, uy1, wing, color, thickness, bgra, width, height, origin, clip,
                );
            }
            ArrowStyle::DimensionArrow => {
                for w in curve_pts.windows(2) {
                    draw_segment(
                        w[0], w[1], color, thickness, bgra, width, height, origin, clip,
                    );
                }
                draw_open_arrowhead(
                    end,
                    ux1,
                    uy1,
                    head * 0.85,
                    wing * 0.85,
                    color,
                    thickness,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
                draw_open_arrowhead(
                    start,
                    -ux0,
                    -uy0,
                    head * 0.85,
                    wing * 0.85,
                    color,
                    thickness,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
                draw_end_bar(
                    start, ux0, uy0, wing, color, thickness, bgra, width, height, origin, clip,
                );
                draw_end_bar(
                    end, ux1, uy1, wing, color, thickness, bgra, width, height, origin, clip,
                );
            }
        }
        return;
    }

    let ux = base_ux;
    let uy = base_uy;

    match style {
        ArrowStyle::Tapered => {
            // 锥形渐变箭头：尾部纤细，向箭头处线性加粗，末端接实心三角箭头。
            let shaft_end = PhysicalPoint::new(
                (end.x as f32 - ux * head * 0.75).round() as i32,
                (end.y as f32 - uy * head * 0.75).round() as i32,
            );
            draw_tapered_shaft(
                start,
                shaft_end,
                (thickness * 0.25).max(1.2),
                thickness * 1.15,
                color,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_filled_arrowhead(
                end, ux, uy, head, wing, color, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::OpenSingle => {
            draw_segment(
                start, end, color, thickness, bgra, width, height, origin, clip,
            );
            draw_open_arrowhead(
                end, ux, uy, head, wing, color, thickness, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::OpenDouble => {
            draw_segment(
                start, end, color, thickness, bgra, width, height, origin, clip,
            );
            draw_open_arrowhead(
                end, ux, uy, head, wing, color, thickness, bgra, width, height, origin, clip,
            );
            draw_open_arrowhead(
                start, -ux, -uy, head, wing, color, thickness, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::FilledSingle => {
            let shaft_end = PhysicalPoint::new(
                (end.x as f32 - ux * head * 0.7).round() as i32,
                (end.y as f32 - uy * head * 0.7).round() as i32,
            );
            draw_segment(
                start, shaft_end, color, thickness, bgra, width, height, origin, clip,
            );
            draw_filled_arrowhead(
                end, ux, uy, head, wing, color, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::FilledDouble => {
            let s0 = PhysicalPoint::new(
                (start.x as f32 + ux * head * 0.7).round() as i32,
                (start.y as f32 + uy * head * 0.7).round() as i32,
            );
            let s1 = PhysicalPoint::new(
                (end.x as f32 - ux * head * 0.7).round() as i32,
                (end.y as f32 - uy * head * 0.7).round() as i32,
            );
            draw_segment(s0, s1, color, thickness, bgra, width, height, origin, clip);
            draw_filled_arrowhead(
                end, ux, uy, head, wing, color, bgra, width, height, origin, clip,
            );
            draw_filled_arrowhead(
                start, -ux, -uy, head, wing, color, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::Dimension => {
            draw_segment(
                start, end, color, thickness, bgra, width, height, origin, clip,
            );
            draw_end_bar(
                start, ux, uy, wing, color, thickness, bgra, width, height, origin, clip,
            );
            draw_end_bar(
                end, ux, uy, wing, color, thickness, bgra, width, height, origin, clip,
            );
        }
        ArrowStyle::DimensionArrow => {
            draw_segment(
                start, end, color, thickness, bgra, width, height, origin, clip,
            );
            draw_open_arrowhead(
                end,
                ux,
                uy,
                head * 0.85,
                wing * 0.85,
                color,
                thickness,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_open_arrowhead(
                start,
                -ux,
                -uy,
                head * 0.85,
                wing * 0.85,
                color,
                thickness,
                bgra,
                width,
                height,
                origin,
                clip,
            );
            draw_end_bar(
                start, ux, uy, wing, color, thickness, bgra, width, height, origin, clip,
            );
            draw_end_bar(
                end, ux, uy, wing, color, thickness, bgra, width, height, origin, clip,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_open_arrowhead(
    tip: PhysicalPoint,
    ux: f32,
    uy: f32,
    head: f32,
    wing: f32,
    color: Rgba,
    thickness: f32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let bx = tip.x as f32 - ux * head;
    let by = tip.y as f32 - uy * head;
    let left = PhysicalPoint::new(
        (bx - uy * wing).round() as i32,
        (by + ux * wing).round() as i32,
    );
    let right = PhysicalPoint::new(
        (bx + uy * wing).round() as i32,
        (by - ux * wing).round() as i32,
    );
    draw_segment(
        tip, left, color, thickness, bgra, width, height, origin, clip,
    );
    draw_segment(
        tip, right, color, thickness, bgra, width, height, origin, clip,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_end_bar(
    pt: PhysicalPoint,
    ux: f32,
    uy: f32,
    half_len: f32,
    color: Rgba,
    thickness: f32,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let a = PhysicalPoint::new(
        (pt.x as f32 - uy * half_len).round() as i32,
        (pt.y as f32 + ux * half_len).round() as i32,
    );
    let b = PhysicalPoint::new(
        (pt.x as f32 + uy * half_len).round() as i32,
        (pt.y as f32 - ux * half_len).round() as i32,
    );
    draw_segment(a, b, color, thickness, bgra, width, height, origin, clip);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_filled_arrowhead(
    tip: PhysicalPoint,
    ux: f32,
    uy: f32,
    head: f32,
    wing: f32,
    color: Rgba,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
) {
    let tx = (tip.x - origin.x) as f32;
    let ty = (tip.y - origin.y) as f32;
    let bx = tx - ux * head;
    let by = ty - uy * head;
    let lx = bx - uy * wing;
    let ly = by + ux * wing;
    let rx = bx + uy * wing;
    let ry = by - ux * wing;

    let x0 = tx.min(lx).min(rx).floor() as i32 - 1;
    let y0 = ty.min(ly).min(ry).floor() as i32 - 1;
    let x1 = tx.max(lx).max(rx).ceil() as i32 + 1;
    let y1 = ty.max(ly).max(ry).ceil() as i32 + 1;

    for py in y0..=y1 {
        for px in x0..=x1 {
            let fx = px as f32 + 0.5;
            let fy = py as f32 + 0.5;
            let s1 = edge_fn(tx, ty, lx, ly, fx, fy);
            let s2 = edge_fn(lx, ly, rx, ry, fx, fy);
            let s3 = edge_fn(rx, ry, tx, ty, fx, fy);
            let inside =
                (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
            if inside {
                put_pixel(bgra, width, height, px, py, color, 1.0, clip, origin);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_tapered_shaft(
    a: PhysicalPoint,
    b: PhysicalPoint,
    w_start: f32,
    w_end: f32,
    color: Rgba,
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
    let max_r = w_start.max(w_end) * 0.5 + 2.0;
    let x0 = (ax.min(bx) - max_r).floor() as i32;
    let y0 = (ay.min(by) - max_r).floor() as i32;
    let x1 = (ax.max(bx) + max_r).ceil() as i32;
    let y1 = (ay.max(by) + max_r).ceil() as i32;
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
            let half = (w_start + (w_end - w_start) * t) * 0.5;
            let dist = (fx - (ax + vx * t)).hypot(fy - (ay + vy * t)) - half;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                put_pixel(bgra, width, height, px, py, color, cov, clip, origin);
            }
        }
    }
}
