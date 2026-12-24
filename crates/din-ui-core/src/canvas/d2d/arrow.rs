//! 箭头。

use super::super::{ArrowStyle, LineStyle};
use super::shapes::{make_stroke_style, sub_quad_bezier};
use super::{pt_f, rgba_to_d2d};
use din_core::{PhysicalPoint, Rgba};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_POINT_2F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, D2D1_QUADRATIC_BEZIER_SEGMENT,
};

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_arrow_d2d(
    d2d: &ID2D1Factory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    start: PhysicalPoint,
    end: PhysicalPoint,
    control: Option<PhysicalPoint>,
    color: Rgba,
    thickness: f32,
    style: ArrowStyle,
    origin: PhysicalPoint,
) {
    let s = pt_f(start, origin);
    let e = pt_f(end, origin);
    let dx = e.x - s.x;
    let dy = e.y - s.y;
    let chord_len = dx.hypot(dy);
    if chord_len < 4.0 && control.is_none() {
        return;
    }
    let base_ux = if chord_len > 0.5 { dx / chord_len } else { 1.0 };
    let base_uy = if chord_len > 0.5 { dy / chord_len } else { 0.0 };

    let ctrl_f = control.map(|c| pt_f(c, origin));
    let (ux0, uy0, ux1, uy1, approx_len) = if let Some(c) = ctrl_f {
        let sdx = c.x - s.x;
        let sdy = c.y - s.y;
        let slen = sdx.hypot(sdy);
        let (u0x, u0y) = if slen > 1.0 {
            (sdx / slen, sdy / slen)
        } else {
            (base_ux, base_uy)
        };
        let edx = e.x - c.x;
        let edy = e.y - c.y;
        let elen = edx.hypot(edy);
        let (u1x, u1y) = if elen > 1.0 {
            (edx / elen, edy / elen)
        } else {
            (base_ux, base_uy)
        };
        (u0x, u0y, u1x, u1y, (chord_len + slen + elen) * 0.5)
    } else {
        (base_ux, base_uy, base_ux, base_uy, chord_len)
    };

    let head = (thickness * 3.6).clamp(14.0, 56.0);
    let wing = head * 0.56;
    let round_stroke = make_stroke_style(d2d, LineStyle::Solid, false);
    brush.SetColor(&rgba_to_d2d(color));

    let draw_shaft_trimmed = |trim_start: f32, trim_end: f32| {
        let t0 = (trim_start / approx_len.max(1.0)).clamp(0.0, 0.45);
        let t1 = (1.0 - trim_end / approx_len.max(1.0)).clamp(t0 + 0.02, 1.0);
        if let Some(c) = ctrl_f {
            let (q0, qc, q1) = sub_quad_bezier((s.x, s.y), (c.x, c.y), (e.x, e.y), t0, t1);
            if let Ok(path) = d2d.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: q0.0, y: q0.1 }, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: qc.0, y: qc.1 },
                        point2: D2D_POINT_2F { x: q1.0, y: q1.1 },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    dc_rt.DrawGeometry(&path, brush, thickness, round_stroke.as_ref());
                }
            }
        } else {
            let p0 = D2D_POINT_2F {
                x: s.x + base_ux * trim_start,
                y: s.y + base_uy * trim_start,
            };
            let p1 = D2D_POINT_2F {
                x: e.x - base_ux * trim_end,
                y: e.y - base_uy * trim_end,
            };
            dc_rt.DrawLine(p0, p1, brush, thickness, round_stroke.as_ref());
        }
    };

    let draw_open_head = |tip: D2D_POINT_2F, ux: f32, uy: f32, h: f32, w: f32| {
        let bx = tip.x - ux * h;
        let by = tip.y - uy * h;
        let left = D2D_POINT_2F {
            x: bx - uy * w,
            y: by + ux * w,
        };
        let right = D2D_POINT_2F {
            x: bx + uy * w,
            y: by - ux * w,
        };
        if let Ok(path) = d2d.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(left, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLine(tip);
                sink.AddLine(right);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                dc_rt.DrawGeometry(&path, brush, thickness, round_stroke.as_ref());
            }
        }
    };

    let draw_filled_head = |tip: D2D_POINT_2F, ux: f32, uy: f32, h: f32, w: f32| {
        let bx = tip.x - ux * h;
        let by = tip.y - uy * h;
        let left = D2D_POINT_2F {
            x: bx - uy * w,
            y: by + ux * w,
        };
        let right = D2D_POINT_2F {
            x: bx + uy * w,
            y: by - ux * w,
        };
        if let Ok(path) = d2d.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(tip, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(left);
                sink.AddLine(right);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                dc_rt.FillGeometry(&path, brush, None);
            }
        }
    };

    let draw_end_bar = |pt: D2D_POINT_2F, ux: f32, uy: f32, half_len: f32| {
        let a = D2D_POINT_2F {
            x: pt.x - uy * half_len,
            y: pt.y + ux * half_len,
        };
        let b = D2D_POINT_2F {
            x: pt.x + uy * half_len,
            y: pt.y - ux * half_len,
        };
        dc_rt.DrawLine(a, b, brush, thickness, round_stroke.as_ref());
    };

    match style {
        ArrowStyle::Tapered => {
            // 锥形单路径闭合多边形（支持直线与二次贝塞尔弯曲），一次 FillGeometry 彻底零接缝零锯齿。
            let t1 = (1.0 - (head * 0.78) / approx_len.max(1.0)).clamp(0.1, 1.0);
            let c_eff = ctrl_f.unwrap_or(D2D_POINT_2F {
                x: (s.x + e.x) * 0.5,
                y: (s.y + e.y) * 0.5,
            });
            let (q0, qc, q1) = sub_quad_bezier((s.x, s.y), (c_eff.x, c_eff.y), (e.x, e.y), 0.0, t1);
            let steps = if ctrl_f.is_some() { 24usize } else { 2usize };
            let r_start = (thickness * 0.14).max(0.7);
            let r_end = thickness * 0.58;
            let mut left_pts = Vec::with_capacity(steps + 1);
            let mut right_pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let inv = 1.0 - t;
                let px = inv * inv * q0.0 + 2.0 * inv * t * qc.0 + t * t * q1.0;
                let py = inv * inv * q0.1 + 2.0 * inv * t * qc.1 + t * t * q1.1;
                let tx = 2.0 * inv * (qc.0 - q0.0) + 2.0 * t * (q1.0 - qc.0);
                let ty = 2.0 * inv * (qc.1 - q0.1) + 2.0 * t * (q1.1 - qc.1);
                let tl = tx.hypot(ty).max(1e-4);
                let nx = -ty / tl;
                let ny = tx / tl;
                let r = r_start + (r_end - r_start) * t;
                left_pts.push(D2D_POINT_2F {
                    x: px + nx * r,
                    y: py + ny * r,
                });
                right_pts.push(D2D_POINT_2F {
                    x: px - nx * r,
                    y: py - ny * r,
                });
            }
            if let Ok(path) = d2d.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(left_pts[0], D2D1_FIGURE_BEGIN_FILLED);
                    for &p in &left_pts[1..] {
                        sink.AddLine(p);
                    }
                    // 顺滑衔接箭头实心三角翼与尖端，整支锥形箭头单次填充完成！
                    let bx = e.x - ux1 * head;
                    let by = e.y - uy1 * head;
                    let head_left = D2D_POINT_2F {
                        x: bx - uy1 * wing,
                        y: by + ux1 * wing,
                    };
                    let head_right = D2D_POINT_2F {
                        x: bx + uy1 * wing,
                        y: by - ux1 * wing,
                    };
                    sink.AddLine(head_left);
                    sink.AddLine(e);
                    sink.AddLine(head_right);
                    for &p in right_pts.iter().rev() {
                        sink.AddLine(p);
                    }
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    dc_rt.FillGeometry(&path, brush, None);
                }
            }
        }
        ArrowStyle::OpenSingle => {
            draw_shaft_trimmed(0.0, 0.0);
            draw_open_head(e, ux1, uy1, head, wing);
        }
        ArrowStyle::OpenDouble => {
            draw_shaft_trimmed(0.0, 0.0);
            draw_open_head(e, ux1, uy1, head, wing);
            draw_open_head(s, -ux0, -uy0, head, wing);
        }
        ArrowStyle::FilledSingle => {
            draw_shaft_trimmed(0.0, head * 0.72);
            draw_filled_head(e, ux1, uy1, head, wing);
        }
        ArrowStyle::FilledDouble => {
            draw_shaft_trimmed(head * 0.72, head * 0.72);
            draw_filled_head(e, ux1, uy1, head, wing);
            draw_filled_head(s, -ux0, -uy0, head, wing);
        }
        ArrowStyle::Dimension => {
            draw_shaft_trimmed(0.0, 0.0);
            draw_end_bar(s, ux0, uy0, wing);
            draw_end_bar(e, ux1, uy1, wing);
        }
        ArrowStyle::DimensionArrow => {
            draw_shaft_trimmed(0.0, 0.0);
            draw_open_head(e, ux1, uy1, head * 0.85, wing * 0.85);
            draw_open_head(s, -ux0, -uy0, head * 0.85, wing * 0.85);
            draw_end_bar(s, ux0, uy0, wing);
            draw_end_bar(e, ux1, uy1, wing);
        }
    }
}
