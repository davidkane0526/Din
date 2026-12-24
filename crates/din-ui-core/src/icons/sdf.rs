//! 有向距离场与光栅化工具。

use crate::surface::Surface;
use din_core::Rgba;
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

#[derive(Debug, Clone, Copy)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y
    }

    #[inline]
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// 变换到 45° 局部坐标系：`+u` 指向右上 `(+1,-1)/√2`，`+v` 指向右下 `(+1,+1)/√2`。
    #[inline]
    pub fn to_diag45(self, origin: Self) -> Self {
        let dx = self.x - origin.x;
        let dy = self.y - origin.y;
        Self::new((dx - dy) * FRAC_1_SQRT_2, (dx + dy) * FRAC_1_SQRT_2)
    }
}

#[inline]
pub fn stroke_half(box_px: f32, units: f32) -> f32 {
    let unit = (box_px / 24.0).max(0.25);
    let min_units = 1.55 / unit;
    units.max(min_units) * 0.5
}

#[inline]
pub fn sd_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let pa = p.sub(a);
    let ba = b.sub(a);
    let denom = ba.dot(ba).max(1e-8);
    let h = (pa.dot(ba) / denom).clamp(0.0, 1.0);
    Vec2::new(pa.x - ba.x * h, pa.y - ba.y * h).len()
}

#[inline]
pub fn sd_rounded_box(p: Vec2, c: Vec2, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh).max(0.0);
    let qx = (p.x - c.x).abs() - (hw - r);
    let qy = (p.y - c.y).abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let outside = (ox * ox + oy * oy).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

#[inline]
pub fn sd_circle(p: Vec2, c: Vec2, r: f32) -> f32 {
    p.sub(c).len() - r
}

/// 精确圆弧距离场（屏幕坐标系：`0` 为右侧 3 点钟方向，`+π/2` 为下方 6 点钟方向，正 `sweep` 顺时针）。
#[inline]
pub fn sd_arc(p: Vec2, c: Vec2, r: f32, start: f32, sweep: f32) -> f32 {
    let (start, sweep) = if sweep >= 0.0 {
        (start, sweep)
    } else {
        (start + sweep, -sweep)
    };
    let half = sweep * 0.5;
    let mid = start + half;
    let (sa, ca) = mid.sin_cos();
    let d = p.sub(c);
    let lx = d.x * ca + d.y * sa;
    let ly = (-d.x * sa + d.y * ca).abs();
    let (sh, ch) = half.sin_cos();
    if ly * ch <= lx * sh {
        ((lx * lx + ly * ly).sqrt() - r).abs()
    } else {
        let ex = lx - r * ch;
        let ey = ly - r * sh;
        (ex * ex + ey * ey).sqrt()
    }
}

/// 二次贝塞尔曲线距离场：在同一 SDF 内合并 8 段折线，接头完全平滑无二次叠加黑斑。
#[inline]
pub fn sd_quad_bezier(p: Vec2, p0: Vec2, p1: Vec2, p2: Vec2) -> f32 {
    const SEGS: usize = 8;
    let mut best = f32::INFINITY;
    let mut prev = p0;
    for i in 1..=SEGS {
        let t = i as f32 / SEGS as f32;
        let inv = 1.0 - t;
        let cur = Vec2::new(
            inv * inv * p0.x + 2.0 * inv * t * p1.x + t * t * p2.x,
            inv * inv * p0.y + 2.0 * inv * t * p1.y + t * t * p2.y,
        );
        best = best.min(sd_segment(p, prev, cur));
        prev = cur;
    }
    best
}

/// 实心三角形有符号距离（`< 0` 表示三角形内部），减去 `round` 可获得圆角实心三角。
#[inline]
pub fn sd_triangle_filled(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let e0 = b.sub(a);
    let v0 = p.sub(a);
    let e1 = c.sub(b);
    let v1 = p.sub(b);
    let e2 = a.sub(c);
    let v2 = p.sub(c);

    let t0 = (v0.dot(e0) / e0.dot(e0).max(1e-8)).clamp(0.0, 1.0);
    let t1 = (v1.dot(e1) / e1.dot(e1).max(1e-8)).clamp(0.0, 1.0);
    let t2 = (v2.dot(e2) / e2.dot(e2).max(1e-8)).clamp(0.0, 1.0);

    let pq0 = Vec2::new(v0.x - e0.x * t0, v0.y - e0.y * t0);
    let pq1 = Vec2::new(v1.x - e1.x * t1, v1.y - e1.y * t1);
    let pq2 = Vec2::new(v2.x - e2.x * t2, v2.y - e2.y * t2);

    let s = (e0.x * e2.y - e0.y * e2.x).signum();
    let d_sq = pq0.dot(pq0).min(pq1.dot(pq1)).min(pq2.dot(pq2));
    let side = (s * (v0.x * e0.y - v0.y * e0.x))
        .min(s * (v1.x * e1.y - v1.y * e1.x))
        .min(s * (v2.x * e2.y - v2.y * e2.x));
    let dist = d_sq.sqrt();
    if side > 0.0 {
        -dist
    } else {
        dist
    }
}

/// 光栅化任意 24×24 坐标系 SDF 图标：整个图标单次抗锯齿合成，彻底消除线段接头重影与像素抖动。
#[inline]
pub fn rasterize_sdf<F>(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
    eval: F,
) where
    F: Fn(Vec2) -> f32,
{
    rasterize_coverage(surface, cx, cy, box_px, color, |p, unit| {
        fill_cov(eval(p), unit)
    });
}

/// 24×24 坐标系里的有符号距离换算成像素覆盖率。
#[inline]
pub fn fill_cov(d: f32, unit: f32) -> f32 {
    (0.5 - d * unit).clamp(0.0, 1.0)
}

/// 同 [`rasterize_sdf`]，但由 `eval(坐标, 每单位像素数)` 直接给出覆盖率，供深浅两种浓度的图标使用。
#[inline]
pub fn rasterize_coverage<F>(
    surface: &mut Surface<'_>,
    cx: f32,
    cy: f32,
    box_px: f32,
    color: Rgba,
    eval: F,
) where
    F: Fn(Vec2, f32) -> f32,
{
    let unit = (box_px / 24.0).max(0.25);
    let half_px = box_px * 0.5 + 2.0;
    let x0 = (cx - half_px).floor().max(0.0) as i32;
    let y0 = (cy - half_px).floor().max(0.0) as i32;
    let x1 = (cx + half_px).ceil().min(surface.width() as f32) as i32;
    let y1 = (cy + half_px).ceil().min(surface.height() as f32) as i32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let inv_unit = 1.0 / unit;
    for py in y0..y1 {
        let uy = (py as f32 + 0.5 - cy) * inv_unit + 12.0;
        for px in x0..x1 {
            let ux = (px as f32 + 0.5 - cx) * inv_unit + 12.0;
            let cov = eval(Vec2::new(ux, uy), unit);
            if cov > 0.0 {
                surface.blend_pixel(px, py, color, cov);
            }
        }
    }
}

/// 统一绘制四角圆角取景框轮廓（供矩形选区模式、设置-截图、设置-OCR 复用）。
#[inline]
pub fn sd_viewfinder_corners(p: Vec2, half: f32, arm: f32, r: f32) -> f32 {
    let lo = 12.0 - half;
    let hi = 12.0 + half;
    let c_lo = lo + r;
    let c_hi = hi - r;

    let mut d = f32::INFINITY;
    // 左上
    d = d.min(sd_arc(p, Vec2::new(c_lo, c_lo), r, PI, FRAC_PI_2));
    d = d.min(sd_segment(p, Vec2::new(c_lo, lo), Vec2::new(lo + arm, lo)));
    d = d.min(sd_segment(p, Vec2::new(lo, c_lo), Vec2::new(lo, lo + arm)));
    // 右上
    d = d.min(sd_arc(p, Vec2::new(c_hi, c_lo), r, -FRAC_PI_2, FRAC_PI_2));
    d = d.min(sd_segment(p, Vec2::new(hi - arm, lo), Vec2::new(c_hi, lo)));
    d = d.min(sd_segment(p, Vec2::new(hi, c_lo), Vec2::new(hi, lo + arm)));
    // 右下
    d = d.min(sd_arc(p, Vec2::new(c_hi, c_hi), r, 0.0, FRAC_PI_2));
    d = d.min(sd_segment(p, Vec2::new(hi - arm, hi), Vec2::new(c_hi, hi)));
    d = d.min(sd_segment(p, Vec2::new(hi, hi - arm), Vec2::new(hi, c_hi)));
    // 左下
    d = d.min(sd_arc(p, Vec2::new(c_lo, c_hi), r, FRAC_PI_2, FRAC_PI_2));
    d = d.min(sd_segment(p, Vec2::new(c_lo, hi), Vec2::new(lo + arm, hi)));
    d = d.min(sd_segment(p, Vec2::new(lo, hi - arm), Vec2::new(lo, c_hi)));
    d
}

pub fn polygon_signed_distance(pts: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let n = pts.len();
    let mut d2 = f32::MAX;
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let ex = xj - xi;
        let ey = yj - yi;
        let wx = x - xi;
        let wy = y - yi;
        let len2 = ex * ex + ey * ey;
        let t = if len2 > 0.0 {
            ((wx * ex + wy * ey) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dx = wx - ex * t;
        let dy = wy - ey * t;
        d2 = d2.min(dx * dx + dy * dy);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    let d = d2.sqrt();
    if inside {
        -d
    } else {
        d
    }
}

/// 实心抗锯齿三角形（供二级样式条实心箭头/锥形箭头预览使用）。
pub fn fill_triangle_aa(
    surface: &mut Surface<'_>,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
    round: f32,
    color: Rgba,
) {
    let va = Vec2::new(a.0, a.1);
    let vb = Vec2::new(b.0, b.1);
    let vc = Vec2::new(c.0, c.1);
    let pad = round + 1.5;
    let x0 = (a.0.min(b.0).min(c.0) - pad).floor().max(0.0) as i32;
    let y0 = (a.1.min(b.1).min(c.1) - pad).floor().max(0.0) as i32;
    let x1 = (a.0.max(b.0).max(c.0) + pad)
        .ceil()
        .min(surface.width() as f32) as i32;
    let y1 = (a.1.max(b.1).max(c.1) + pad)
        .ceil()
        .min(surface.height() as f32) as i32;
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let d = sd_triangle_filled(Vec2::new(fx, fy), va, vb, vc) - round;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                surface.blend_pixel(px, py, color, cov);
            }
        }
    }
}
