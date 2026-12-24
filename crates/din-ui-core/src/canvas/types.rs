//! 标注的种类、样式与数据。

use super::draw::dist_to_quad_bezier;
use super::draw::{dist_to_segment, quad_bezier_bounds, to_alpha, to_chinese, to_roman};
use din_core::{tr, PhysicalPoint, PhysicalRect, Rgba, Tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Shape,
    Pen,
    Arrow,
    Polyline,
    /// 点一下物体，把它的边缘画成闭合折线。
    Trace,
    Text,
    Watermark,
    Step,
    Mosaic,
    Eraser,
}

impl ToolKind {
    /// 画出来的是折线，可以拖顶点、拉弯、整体移动。
    pub fn makes_polyline(self) -> bool {
        matches!(self, Self::Polyline | Self::Trace)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Circle,
    Line,
}

impl ShapeKind {
    pub const ALL: [Self; 4] = [Self::Line, Self::Circle, Self::Ellipse, Self::Rect];

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => tr!("直线", "Line"),
            Self::Circle => tr!("圆形", "Circle"),
            Self::Ellipse => tr!("椭圆", "Ellipse"),
            Self::Rect => tr!("矩形", "Rectangle"),
        }
    }

    pub const fn cycle(self) -> Self {
        match self {
            Self::Line => Self::Circle,
            Self::Circle => Self::Ellipse,
            Self::Ellipse => Self::Rect,
            Self::Rect => Self::Line,
        }
    }
}

/// 水印没有自定义文字时用的默认文字，跟随界面语言。
pub const DEFAULT_WATERMARK: Tr = Tr("仅供内部使用", "Internal use only");

pub fn default_watermark_text() -> &'static str {
    DEFAULT_WATERMARK.text()
}

/// 是否仍是某种语言的默认水印文字（用户没有自己改过）。
pub fn is_default_watermark(text: &str) -> bool {
    text == DEFAULT_WATERMARK.0 || text == DEFAULT_WATERMARK.1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeMode {
    Rect,
    Brush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MosaicEffect {
    Pixelate,
    Blur,
}

impl MosaicEffect {
    pub const ALL: [Self; 2] = [Self::Pixelate, Self::Blur];

    pub fn label(self) -> &'static str {
        match self {
            Self::Pixelate => tr!("马赛克", "Mosaic"),
            Self::Blur => tr!("高斯模糊", "Gaussian blur"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}

impl LineStyle {
    pub const ALL: [Self; 5] = [
        Self::Solid,
        Self::Dash,
        Self::Dot,
        Self::DashDot,
        Self::DashDotDot,
    ];

    /// 返回按线宽归一化的虚线周期模式（偶数位实、奇数位空）。
    pub fn pattern(self) -> &'static [f32] {
        match self {
            Self::Solid => &[],
            Self::Dash => &[3.6, 2.2],
            Self::Dot => &[1.1, 1.9],
            Self::DashDot => &[3.6, 1.8, 1.1, 1.8],
            Self::DashDotDot => &[3.6, 1.6, 1.1, 1.6, 1.1, 1.6],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowStyle {
    OpenSingle,
    OpenDouble,
    FilledSingle,
    FilledDouble,
    Tapered,
    Dimension,
    DimensionArrow,
}

impl ArrowStyle {
    pub const ALL: [Self; 7] = [
        Self::OpenSingle,
        Self::OpenDouble,
        Self::FilledSingle,
        Self::FilledDouble,
        Self::Tapered,
        Self::Dimension,
        Self::DimensionArrow,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepFormat {
    Arabic,
    Roman,
    LowerAlpha,
    UpperAlpha,
    Chinese,
}

impl StepFormat {
    pub const ALL: [Self; 5] = [
        Self::Arabic,
        Self::Roman,
        Self::LowerAlpha,
        Self::UpperAlpha,
        Self::Chinese,
    ];

    pub const fn preview_label(self) -> &'static str {
        match self {
            Self::Arabic => "1.2.3",
            Self::Roman => "I.II.III",
            Self::LowerAlpha => "a.b.c",
            Self::UpperAlpha => "A.B.C",
            Self::Chinese => "一.二.",
        }
    }

    pub fn format_value(self, n: u32) -> String {
        let n = n.max(1);
        match self {
            Self::Arabic => n.to_string(),
            Self::Roman => to_roman(n),
            Self::LowerAlpha => to_alpha(n, b'a'),
            Self::UpperAlpha => to_alpha(n, b'A'),
            Self::Chinese => to_chinese(n),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextEdit {
    pub anchor: PhysicalPoint,
    pub pos: PhysicalPoint,
    pub text: String,
    pub color: Rgba,
    pub font_size: u32,
    pub bold: bool,
    pub italic: bool,
    pub outline: bool,
}

#[derive(Debug, Clone)]
pub struct PolylineDraft {
    pub points: Vec<PhysicalPoint>,
    pub preview: PhysicalPoint,
    pub color: Rgba,
    pub thickness: f32,
    pub line_style: LineStyle,
    pub dragging_segment: bool,
    pub drag_start: PhysicalPoint,
}

#[derive(Debug, Clone)]
pub enum Annotation {
    Shape {
        kind: ShapeKind,
        rect: PhysicalRect,
        color: Rgba,
        thickness: f32,
        line_style: LineStyle,
        filled: bool,
        corner_radius: f32,
    },
    Arrow {
        start: PhysicalPoint,
        end: PhysicalPoint,
        control: Option<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
        style: ArrowStyle,
    },
    Polyline {
        points: Vec<PhysicalPoint>,
        /// 与每条相邻线段一一对应的二次贝塞尔控制点（`None` 表示笔直直线，`Some` 表示拖拽弯曲后的平滑曲线）。
        controls: Vec<Option<PhysicalPoint>>,
        color: Rgba,
        thickness: f32,
        line_style: LineStyle,
    },
    Pen {
        points: Vec<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
        line_style: LineStyle,
    },
    Text {
        pos: PhysicalPoint,
        text: String,
        color: Rgba,
        font_size: u32,
        bold: bool,
        italic: bool,
        outline: bool,
    },
    Step {
        center: PhysicalPoint,
        number: u32,
        format: StepFormat,
        color: Rgba,
        size: u32,
    },
    Mosaic {
        mode: StrokeMode,
        rect: PhysicalRect,
        points: Vec<PhysicalPoint>,
        brush_radius: f32,
        effect: MosaicEffect,
        strength: u32,
    },
    Watermark {
        text: String,
        color: Rgba,
        font_size: u32,
        opacity: u8,
        angle_deg: i32,
        spacing: u32,
        offset_x: i32,
        offset_y: i32,
    },
}

impl Annotation {
    /// 返回图元的主色（马赛克无前景色返回 `None`），用于简易颜色图层显隐过滤。
    #[inline]
    pub const fn color(&self) -> Option<Rgba> {
        match self {
            Self::Shape { color, .. }
            | Self::Arrow { color, .. }
            | Self::Polyline { color, .. }
            | Self::Pen { color, .. }
            | Self::Text { color, .. }
            | Self::Step { color, .. }
            | Self::Watermark { color, .. } => Some(*color),
            Self::Mosaic { .. } => None,
        }
    }

    pub fn hit_test(&self, pt: PhysicalPoint, radius: f32) -> bool {
        let pad = radius.round().max(8.0) as i32;
        match self {
            Self::Shape { rect, .. } => {
                pt.x >= rect.x - pad
                    && pt.x <= rect.right() + pad
                    && pt.y >= rect.y - pad
                    && pt.y <= rect.bottom() + pad
            }
            Self::Mosaic {
                mode,
                rect,
                points,
                brush_radius,
                ..
            } => match mode {
                StrokeMode::Rect => {
                    pt.x >= rect.x - pad
                        && pt.x <= rect.right() + pad
                        && pt.y >= rect.y - pad
                        && pt.y <= rect.bottom() + pad
                }
                StrokeMode::Brush => points.iter().any(|p| {
                    let dx = (pt.x - p.x) as f32;
                    let dy = (pt.y - p.y) as f32;
                    let lim = brush_radius + radius;
                    dx * dx + dy * dy <= lim * lim
                }),
            },
            Self::Arrow {
                start,
                end,
                control,
                ..
            } => dist_to_quad_bezier(pt, *start, *control, *end) <= radius.max(10.0),
            Self::Polyline {
                points, controls, ..
            } => points.windows(2).enumerate().any(|(idx, w)| {
                let ctrl = controls.get(idx).copied().flatten();
                dist_to_quad_bezier(pt, w[0], ctrl, w[1]) <= radius.max(10.0)
            }),
            Self::Pen { points, .. } => points
                .windows(2)
                .any(|w| dist_to_segment(pt, w[0], w[1]) <= radius.max(10.0)),
            Self::Text {
                pos,
                text,
                font_size,
                ..
            } => {
                let w = ((text.chars().count().max(1) as f32) * (*font_size as f32 * 0.85)) as i32;
                let h = (*font_size as f32 * 1.4) as i32;
                pt.x >= pos.x - pad
                    && pt.x <= pos.x + w + pad
                    && pt.y >= pos.y - pad
                    && pt.y <= pos.y + h + pad
            }
            Self::Step { center, size, .. } => {
                let r = *size as f32 * 0.5 + radius.max(6.0);
                let dx = (pt.x - center.x) as f32;
                let dy = (pt.y - center.y) as f32;
                dx * dx + dy * dy <= r * r
            }
            Self::Watermark { .. } => false,
        }
    }

    pub fn intersects_rect(&self, area: PhysicalRect) -> bool {
        match self {
            Self::Shape { rect, .. } => rect.intersect(&area).is_some(),
            Self::Mosaic {
                mode, rect, points, ..
            } => match mode {
                StrokeMode::Rect => rect.intersect(&area).is_some(),
                StrokeMode::Brush => points.iter().any(|&p| area.contains(p)),
            },
            Self::Arrow {
                start,
                end,
                control,
                ..
            } => quad_bezier_bounds(*start, *control, *end)
                .intersect(&area)
                .is_some(),
            Self::Polyline {
                points, controls, ..
            } => {
                points.windows(2).enumerate().any(|(idx, w)| {
                    let ctrl = controls.get(idx).copied().flatten();
                    quad_bezier_bounds(w[0], ctrl, w[1])
                        .intersect(&area)
                        .is_some()
                }) || points.iter().any(|&p| area.contains(p))
            }
            Self::Pen { points, .. } => points.iter().any(|&p| area.contains(p)),
            Self::Text { pos, .. } => area.contains(*pos),
            Self::Step { center, size, .. } => {
                let r = (*size / 2) as i32;
                PhysicalRect::new(center.x - r, center.y - r, *size, *size)
                    .intersect(&area)
                    .is_some()
            }
            Self::Watermark { .. } => false,
        }
    }
}
