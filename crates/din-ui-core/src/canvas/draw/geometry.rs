//! 曲线、距离与吸附等几何计算。

use din_core::{PhysicalPoint, PhysicalRect};

pub fn rounded_rect_outline_points(rect: PhysicalRect, r: f32) -> Vec<PhysicalPoint> {
    let x0 = rect.x as f32;
    let y0 = rect.y as f32;
    let x1 = rect.right() as f32;
    let y1 = rect.bottom() as f32;
    let steps = ((r * 0.5).ceil() as usize).clamp(6, 24);
    let corners = [
        (x1 - r, y0 + r, -std::f32::consts::FRAC_PI_2, 0.0),
        (x1 - r, y1 - r, 0.0, std::f32::consts::FRAC_PI_2),
        (
            x0 + r,
            y1 - r,
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            x0 + r,
            y0 + r,
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];

    let mut pts = Vec::with_capacity(steps * 4 + 5);
    for (cx, cy, a0, a1) in corners {
        for i in 0..=steps {
            let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
            pts.push(PhysicalPoint::new(
                (cx + r * a.cos()).round() as i32,
                (cy + r * a.sin()).round() as i32,
            ));
        }
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    pts
}

/// 计算二次贝塞尔曲线在 t=0.5 处的曲线中点（控制点为 None 时即直线中点）。
pub fn quad_bezier_midpoint(
    a: PhysicalPoint,
    control: Option<PhysicalPoint>,
    b: PhysicalPoint,
) -> PhysicalPoint {
    match control {
        Some(c) => PhysicalPoint::new(
            (0.25 * a.x as f32 + 0.5 * c.x as f32 + 0.25 * b.x as f32).round() as i32,
            (0.25 * a.y as f32 + 0.5 * c.y as f32 + 0.25 * b.y as f32).round() as i32,
        ),
        None => PhysicalPoint::new((a.x + b.x) / 2, (a.y + b.y) / 2),
    }
}

/// 根据用户拖拽后的曲线中点反推二次贝塞尔控制点，使曲线精确穿过拖拽点；
/// 若拖拽点贴近弦中点（6px 内）则自动吸附恢复为笔直直线（返回 None）。
pub fn quad_control_from_midpoint(
    a: PhysicalPoint,
    mid: PhysicalPoint,
    b: PhysicalPoint,
) -> Option<PhysicalPoint> {
    let chord_mx = (a.x + b.x) as f32 * 0.5;
    let chord_my = (a.y + b.y) as f32 * 0.5;
    if (mid.x as f32 - chord_mx).hypot(mid.y as f32 - chord_my) <= 6.0 {
        return None;
    }
    Some(PhysicalPoint::new(
        (2.0 * mid.x as f32 - chord_mx).round() as i32,
        (2.0 * mid.y as f32 - chord_my).round() as i32,
    ))
}

pub fn sample_quad_bezier(
    p0: PhysicalPoint,
    c: PhysicalPoint,
    p1: PhysicalPoint,
) -> Vec<PhysicalPoint> {
    let l1 = ((c.x - p0.x) as f32).hypot((c.y - p0.y) as f32);
    let l2 = ((p1.x - c.x) as f32).hypot((p1.y - c.y) as f32);
    let steps = ((l1 + l2) / 6.0).ceil().clamp(16.0, 96.0) as usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let inv = 1.0 - t;
        let x = inv * inv * p0.x as f32 + 2.0 * inv * t * c.x as f32 + t * t * p1.x as f32;
        let y = inv * inv * p0.y as f32 + 2.0 * inv * t * c.y as f32 + t * t * p1.y as f32;
        pts.push(PhysicalPoint::new(x.round() as i32, y.round() as i32));
    }
    pts
}

pub fn dist_to_quad_bezier(
    pt: PhysicalPoint,
    a: PhysicalPoint,
    control: Option<PhysicalPoint>,
    b: PhysicalPoint,
) -> f32 {
    let Some(c) = control else {
        return dist_to_segment(pt, a, b);
    };
    let pts = sample_quad_bezier(a, c, b);
    pts.windows(2)
        .map(|w| dist_to_segment(pt, w[0], w[1]))
        .fold(f32::INFINITY, f32::min)
}

pub fn quad_bezier_bounds(
    a: PhysicalPoint,
    control: Option<PhysicalPoint>,
    b: PhysicalPoint,
) -> PhysicalRect {
    let Some(c) = control else {
        return PhysicalRect::from_points(a, b);
    };
    let min_x = a.x.min(b.x).min(c.x);
    let min_y = a.y.min(b.y).min(c.y);
    let max_x = a.x.max(b.x).max(c.x);
    let max_y = a.y.max(b.y).max(c.y);
    PhysicalRect::from_points(
        PhysicalPoint::new(min_x, min_y),
        PhysicalPoint::new(max_x, max_y),
    )
}

pub fn trim_polyline_end(pts: &[PhysicalPoint], trim: f32) -> Vec<PhysicalPoint> {
    if pts.len() < 2 || trim <= 0.5 {
        return pts.to_vec();
    }
    let mut out = pts.to_vec();
    let mut rem = trim;
    while out.len() >= 2 && rem > 0.0 {
        let last = *out.last().unwrap();
        let prev = out[out.len() - 2];
        let seg = ((last.x - prev.x) as f32).hypot((last.y - prev.y) as f32);
        if seg <= rem && out.len() > 2 {
            out.pop();
            rem -= seg;
        } else if seg > 0.5 {
            let keep = ((seg - rem) / seg).clamp(0.0, 1.0);
            let nx = (prev.x as f32 + (last.x - prev.x) as f32 * keep).round() as i32;
            let ny = (prev.y as f32 + (last.y - prev.y) as f32 * keep).round() as i32;
            *out.last_mut().unwrap() = PhysicalPoint::new(nx, ny);
            break;
        } else {
            break;
        }
    }
    out
}

pub fn trim_polyline_start(pts: &[PhysicalPoint], trim: f32) -> Vec<PhysicalPoint> {
    let mut rev: Vec<PhysicalPoint> = pts.iter().copied().rev().collect();
    rev = trim_polyline_end(&rev, trim);
    rev.reverse();
    rev
}

#[inline]
pub fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

/// 按住 Shift 时将当前线段端点吸附至最近 45° 方向（水平/垂直/45° 斜线）。
pub fn snap_45_degrees(anchor: PhysicalPoint, pt: PhysicalPoint) -> PhysicalPoint {
    let dx = (pt.x - anchor.x) as f32;
    let dy = (pt.y - anchor.y) as f32;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return pt;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    PhysicalPoint::new(
        anchor.x + (angle.cos() * dist).round() as i32,
        anchor.y + (angle.sin() * dist).round() as i32,
    )
}

pub fn dist_to_segment(pt: PhysicalPoint, a: PhysicalPoint, b: PhysicalPoint) -> f32 {
    let ax = a.x as f32;
    let ay = a.y as f32;
    let bx = b.x as f32;
    let by = b.y as f32;
    let vx = bx - ax;
    let vy = by - ay;
    let len_sq = vx * vx + vy * vy;
    let t = if len_sq > 0.0001 {
        (((pt.x as f32 - ax) * vx + (pt.y as f32 - ay) * vy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pt.x as f32 - (ax + vx * t)).hypot(pt.y as f32 - (ay + vy * t))
}
