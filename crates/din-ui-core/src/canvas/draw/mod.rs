//! 矢量标注光栅化引擎。
//!
//! 负责将 [Annotation] 渲染到 32 位 BGRA 像素缓冲中：
//! - 几何图形（抗锯齿圆角矩形、椭圆、虚线相位连续折线、7 种箭头）；
//! - 区域马赛克与可调半径高斯模糊；
//! - 基于 DirectWrite 灰度遮罩的标注文字与圆形平滑描边；
//! - 基于线程级双线性旋转缓存的斜铺防截屏水印。

mod arrow;
mod geometry;
mod mosaic;
mod stroke;
mod text;
mod watermark;

use self::arrow::draw_arrow;
pub use self::geometry::{
    dist_to_quad_bezier, quad_bezier_midpoint, quad_control_from_midpoint, sample_quad_bezier,
    snap_45_degrees,
};
pub(super) use self::geometry::{dist_to_segment, quad_bezier_bounds};
pub(super) use self::mosaic::draw_mosaic_annotation;
pub(super) use self::stroke::draw_styled_segment;
use self::stroke::{draw_ellipse, draw_polyline_with_curves, draw_shape_rect, fill_circle_clipped};
use self::text::draw_centered_gdi_text;
pub(super) use self::text::{draw_text_label, to_alpha, to_chinese, to_roman};
pub(super) use self::watermark::draw_watermark_tile;
use super::{Annotation, ShapeKind, WHITE};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

pub(super) fn draw_annotation(
    item: &Annotation,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
    watermark_origin: Option<PhysicalPoint>,
) {
    match item {
        Annotation::Mosaic {
            mode,
            rect,
            points,
            brush_radius,
            effect,
            strength,
        } => {
            draw_mosaic_annotation(
                *mode,
                *rect,
                points,
                *brush_radius,
                *effect,
                *strength,
                bgra,
                width,
                height,
                origin,
                clip,
            );
        }
        Annotation::Shape {
            kind,
            rect,
            color,
            thickness,
            line_style,
            filled,
            corner_radius,
        } => match kind {
            ShapeKind::Rect => draw_shape_rect(
                *rect,
                *color,
                *thickness,
                *line_style,
                *filled,
                *corner_radius,
                bgra,
                width,
                height,
                origin,
                clip,
            ),
            ShapeKind::Ellipse | ShapeKind::Circle => draw_ellipse(
                *rect,
                *color,
                *thickness,
                *line_style,
                *filled,
                bgra,
                width,
                height,
                origin,
                clip,
            ),
            ShapeKind::Line => {
                let _ = draw_styled_segment(
                    PhysicalPoint::new(rect.x, rect.y),
                    PhysicalPoint::new(rect.right(), rect.bottom()),
                    *color,
                    *thickness,
                    *line_style,
                    0.0,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
            }
        },
        Annotation::Arrow {
            start,
            end,
            control,
            color,
            thickness,
            style,
        } => {
            draw_arrow(
                *start, *end, *control, *color, *thickness, *style, bgra, width, height, origin,
                clip,
            );
        }
        Annotation::Polyline {
            points,
            controls,
            color,
            thickness,
            line_style,
        } => {
            draw_polyline_with_curves(
                points,
                controls,
                *color,
                *thickness,
                *line_style,
                bgra,
                width,
                height,
                origin,
                clip,
            );
        }
        Annotation::Pen {
            points,
            color,
            thickness,
            line_style,
        } => {
            let mut phase = 0.0f32;
            for seg in points.windows(2) {
                phase = draw_styled_segment(
                    seg[0],
                    seg[1],
                    *color,
                    *thickness,
                    *line_style,
                    phase,
                    bgra,
                    width,
                    height,
                    origin,
                    clip,
                );
            }
        }
        Annotation::Text {
            pos,
            text,
            color,
            font_size,
            bold,
            italic,
            outline,
        } => {
            draw_text_label(
                *pos, text, *color, *font_size, *bold, *italic, *outline, bgra, width, height,
                origin, clip,
            );
        }
        Annotation::Step {
            center,
            number,
            format,
            color,
            size,
        } => {
            let radius = *size as f32 * 0.5;
            let cx = (center.x - origin.x) as f32;
            let cy = (center.y - origin.y) as f32;
            let border = (radius * 0.12).clamp(2.0, 4.0);
            fill_circle_clipped(
                bgra,
                width,
                height,
                cx,
                cy,
                radius + border,
                WHITE,
                clip,
                origin,
            );
            fill_circle_clipped(bgra, width, height, cx, cy, radius, *color, clip, origin);
            let label = format.format_value(*number);
            let text_color = if *color == WHITE {
                Rgba::new(0x1F, 0x23, 0x29, 0xFF)
            } else {
                WHITE
            };
            draw_centered_gdi_text(
                *center, &label, *size, text_color, bgra, width, height, origin, clip,
            );
        }
        Annotation::Watermark {
            text,
            color,
            font_size,
            opacity,
            angle_deg,
            spacing,
            offset_x,
            offset_y,
        } => {
            draw_watermark_tile(
                text,
                *color,
                *font_size,
                *opacity,
                *angle_deg,
                *spacing,
                *offset_x,
                *offset_y,
                bgra,
                width,
                height,
                origin,
                clip,
                watermark_origin,
            );
        }
    }
}
