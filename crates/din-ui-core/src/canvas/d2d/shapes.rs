//! 图形、折线与画笔。

use super::super::{LineStyle, ShapeKind};
use super::{pt_f, rgba_to_d2d};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_LINE_JOIN_MITER, D2D1_LINE_JOIN_ROUND, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES,
};

pub unsafe fn make_stroke_style(
    d2d: &ID2D1Factory,
    line_style: LineStyle,
    sharp_join: bool,
) -> Option<ID2D1StrokeStyle> {
    let pattern = line_style.pattern();
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: if sharp_join {
            D2D1_LINE_JOIN_MITER
        } else {
            D2D1_LINE_JOIN_ROUND
        },
        miterLimit: 4.0,
        dashStyle: if pattern.is_empty() {
            D2D1_DASH_STYLE_SOLID
        } else {
            D2D1_DASH_STYLE_CUSTOM
        },
        dashOffset: 0.0,
    };
    if pattern.is_empty() {
        d2d.CreateStrokeStyle(&props, None).ok()
    } else {
        d2d.CreateStrokeStyle(&props, Some(pattern)).ok()
    }
}

pub unsafe fn draw_dashed_guide_rect_d2d(
    d2d: &ID2D1Factory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: PhysicalRect,
    color: Rgba,
    thickness: f32,
    origin: PhysicalPoint,
) {
    let l = (rect.x - origin.x) as f32 + 0.5;
    let t = (rect.y - origin.y) as f32 + 0.5;
    let r = (rect.right() - origin.x) as f32 - 0.5;
    let b = (rect.bottom() - origin.y) as f32 - 0.5;
    if r <= l || b <= t {
        return;
    }
    let stroke = make_stroke_style(d2d, LineStyle::Dash, true);
    brush.SetColor(&rgba_to_d2d(color));
    dc_rt.DrawRectangle(
        &D2D_RECT_F {
            left: l,
            top: t,
            right: r,
            bottom: b,
        },
        brush,
        thickness,
        stroke.as_ref(),
    );
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_shape_d2d(
    d2d: &ID2D1Factory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    kind: ShapeKind,
    rect: PhysicalRect,
    color: Rgba,
    thickness: f32,
    line_style: LineStyle,
    filled: bool,
    corner_radius: f32,
    origin: PhysicalPoint,
) {
    brush.SetColor(&rgba_to_d2d(color));
    let l = (rect.x - origin.x) as f32;
    let t = (rect.y - origin.y) as f32;
    let r = l + rect.width as f32;
    let b = t + rect.height as f32;

    match kind {
        ShapeKind::Rect => {
            let rad = corner_radius.min(rect.width.min(rect.height) as f32 * 0.5);
            if filled {
                let d2r = D2D_RECT_F {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                };
                if rad > 0.5 {
                    dc_rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: d2r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        brush,
                    );
                } else {
                    dc_rt.FillRectangle(&d2r, brush);
                }
            } else {
                // 奇数像素线宽做 0.5px 网格对齐，让水平/垂直边框 100% 锐利不发虚。
                let snap = if (thickness.round() as i32) % 2 != 0 {
                    0.5
                } else {
                    0.0
                };
                let d2r = D2D_RECT_F {
                    left: l + snap,
                    top: t + snap,
                    right: r - snap,
                    bottom: b - snap,
                };
                let stroke = make_stroke_style(d2d, line_style, rad <= 0.5);
                if rad > 0.5 {
                    dc_rt.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: d2r,
                            radiusX: rad,
                            radiusY: rad,
                        },
                        brush,
                        thickness,
                        stroke.as_ref(),
                    );
                } else {
                    dc_rt.DrawRectangle(&d2r, brush, thickness, stroke.as_ref());
                }
            }
        }
        ShapeKind::Ellipse | ShapeKind::Circle => {
            let ell = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: (l + r) * 0.5,
                    y: (t + b) * 0.5,
                },
                radiusX: (rect.width as f32 * 0.5).max(0.5),
                radiusY: (rect.height as f32 * 0.5).max(0.5),
            };
            if filled {
                dc_rt.FillEllipse(&ell, brush);
            } else {
                let stroke = make_stroke_style(d2d, line_style, false);
                dc_rt.DrawEllipse(&ell, brush, thickness, stroke.as_ref());
            }
        }
        ShapeKind::Line => {
            let stroke = make_stroke_style(d2d, line_style, false);
            dc_rt.DrawLine(
                D2D_POINT_2F { x: l, y: t },
                D2D_POINT_2F { x: r, y: b },
                brush,
                thickness,
                stroke.as_ref(),
            );
        }
    }
}

/// 沿二次贝塞尔曲线 `B(t)` 采样精确的解析子曲线控制点（de Casteljau 裁剪 `[t0, t1]`），
/// 用于实心/锥形弯曲箭头截短杆身，彻底避免箭头尖端穿帮。
pub fn sub_quad_bezier(
    p0: (f32, f32),
    c: (f32, f32),
    p1: (f32, f32),
    t0: f32,
    t1: f32,
) -> ((f32, f32), (f32, f32), (f32, f32)) {
    let eval = |t: f32| {
        let inv = 1.0 - t;
        (
            inv * inv * p0.0 + 2.0 * inv * t * c.0 + t * t * p1.0,
            inv * inv * p0.1 + 2.0 * inv * t * c.1 + t * t * p1.1,
        )
    };
    let deriv = |t: f32| {
        (
            2.0 * (1.0 - t) * (c.0 - p0.0) + 2.0 * t * (p1.0 - c.0),
            2.0 * (1.0 - t) * (c.1 - p0.1) + 2.0 * t * (p1.1 - c.1),
        )
    };
    let q0 = eval(t0);
    let q1 = eval(t1);
    let d0 = deriv(t0);
    let dt = (t1 - t0) * 0.5;
    let qc = (q0.0 + d0.0 * dt, q0.1 + d0.1 * dt);
    (q0, qc, q1)
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_polyline_d2d(
    d2d: &ID2D1Factory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    points: &[PhysicalPoint],
    controls: &[Option<PhysicalPoint>],
    color: Rgba,
    thickness: f32,
    line_style: LineStyle,
    origin: PhysicalPoint,
) {
    if points.len() < 2 {
        return;
    }
    let Ok(path) = d2d.CreatePathGeometry() else {
        return;
    };
    let Ok(sink) = path.Open() else {
        return;
    };
    sink.BeginFigure(pt_f(points[0], origin), D2D1_FIGURE_BEGIN_HOLLOW);
    for (idx, w) in points.windows(2).enumerate() {
        let end = pt_f(w[1], origin);
        if let Some(ctrl) = controls.get(idx).copied().flatten() {
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: pt_f(ctrl, origin),
                point2: end,
            });
        } else {
            sink.AddLine(end);
        }
    }
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sink.Close();
    let stroke = make_stroke_style(d2d, line_style, false);
    brush.SetColor(&rgba_to_d2d(color));
    dc_rt.DrawGeometry(&path, brush, thickness, stroke.as_ref());
}

/// 自由画笔采用二次贝塞尔中点平滑单路径渲染，高速鼠标书写丝滑顺畅且无透明度叠加斑点。
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_pen_smooth_d2d(
    d2d: &ID2D1Factory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    points: &[PhysicalPoint],
    color: Rgba,
    thickness: f32,
    line_style: LineStyle,
    origin: PhysicalPoint,
) {
    if points.len() < 2 {
        return;
    }
    let Ok(path) = d2d.CreatePathGeometry() else {
        return;
    };
    let Ok(sink) = path.Open() else {
        return;
    };
    let p0 = pt_f(points[0], origin);
    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
    if points.len() == 2 {
        sink.AddLine(pt_f(points[1], origin));
    } else {
        for i in 1..(points.len() - 1) {
            let cur = pt_f(points[i], origin);
            let next = pt_f(points[i + 1], origin);
            let mid = D2D_POINT_2F {
                x: (cur.x + next.x) * 0.5,
                y: (cur.y + next.y) * 0.5,
            };
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: cur,
                point2: mid,
            });
        }
        sink.AddLine(pt_f(*points.last().unwrap(), origin));
    }
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sink.Close();
    let stroke = make_stroke_style(d2d, line_style, false);
    brush.SetColor(&rgba_to_d2d(color));
    dc_rt.DrawGeometry(&path, brush, thickness, stroke.as_ref());
}
