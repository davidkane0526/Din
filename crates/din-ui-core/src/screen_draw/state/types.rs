//! 画笔工具、图形与会话中的数据。

use din_core::{tr, PhysicalPoint, Rgba};

pub const DRAW_COLORS: [Rgba; 6] = [
    Rgba::new(0xEF, 0x44, 0x44, 0xFF), // 红
    Rgba::new(0xF5, 0x9E, 0x0B, 0xFF), // 琥珀黄
    Rgba::new(0x22, 0xC5, 0x5E, 0xFF), // 翠绿
    Rgba::new(0x06, 0xB6, 0xD4, 0xFF), // 亮青
    Rgba::new(0xFF, 0xFF, 0xFF, 0xFF), // 纯白
    Rgba::new(0x1E, 0x29, 0x3B, 0xFF), // 墨黑
];

pub const STROKE_WIDTHS: [f32; 3] = [1.5, 3.0, 6.0];
/// 荧光笔比同一档的画笔宽多少倍。
pub const HIGHLIGHTER_WIDTH: f32 = 5.5;
/// 激光笔要远远看得见，也比画笔粗。
pub const LASER_WIDTH: f32 = 1.6;
pub const LASER_LIFETIME_MS: u64 = 1400;
pub const HIGHLIGHTER_ALPHA: u8 = 110;
pub const SPOTLIGHT_DIM_ALPHA: u8 = 175;
pub const MAX_UNDO_DEPTH: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockOrientation {
    Vertical,
    Horizontal,
}

impl DockOrientation {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::Vertical,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
        }
    }

    pub fn from_str_key(s: &str) -> Self {
        if s.eq_ignore_ascii_case("horizontal") {
            Self::Horizontal
        } else {
            Self::Vertical
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawShapeKind {
    Line,
    Arrow,
    Circle,
    Ellipse,
    Rect,
}

impl DrawShapeKind {
    pub const ALL: [Self; 5] = [
        Self::Line,
        Self::Arrow,
        Self::Circle,
        Self::Ellipse,
        Self::Rect,
    ];

    pub const fn cycle(self) -> Self {
        match self {
            Self::Line => Self::Arrow,
            Self::Arrow => Self::Circle,
            Self::Circle => Self::Ellipse,
            Self::Ellipse => Self::Rect,
            Self::Rect => Self::Line,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => tr!("直线", "Line"),
            Self::Arrow => tr!("箭头", "Arrow"),
            Self::Circle => tr!("圆形", "Circle"),
            Self::Ellipse => tr!("椭圆", "Ellipse"),
            Self::Rect => tr!("矩形", "Rectangle"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawTool {
    Pen,
    Highlighter,
    Laser,
    Trace,
    Shape,
    Text,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMode {
    Transparent,
    Whiteboard,
    Blackboard,
}

impl BoardMode {
    pub const ALL: [Self; 3] = [Self::Transparent, Self::Whiteboard, Self::Blackboard];

    pub const fn cycle(self) -> Self {
        match self {
            Self::Transparent => Self::Whiteboard,
            Self::Whiteboard => Self::Blackboard,
            Self::Blackboard => Self::Transparent,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawItem {
    Pen {
        points: Vec<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
    },
    Highlighter {
        points: Vec<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
    },
    Line {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Rect {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Ellipse {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Arrow {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Text {
        pos: PhysicalPoint,
        text: String,
        color: Rgba,
        font_size: u32,
    },
}

impl DrawItem {
    #[inline]
    pub const fn color(&self) -> Rgba {
        match self {
            Self::Pen { color, .. }
            | Self::Highlighter { color, .. }
            | Self::Line { color, .. }
            | Self::Rect { color, .. }
            | Self::Ellipse { color, .. }
            | Self::Arrow { color, .. }
            | Self::Text { color, .. } => *color,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaserPoint {
    pub pos: PhysicalPoint,
    pub born_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaserStroke {
    pub points: Vec<LaserPoint>,
    pub color: Rgba,
    pub thickness: f32,
}

#[derive(Debug, Clone)]
pub enum ActiveDraft {
    Pen(Vec<PhysicalPoint>),
    Highlighter(Vec<PhysicalPoint>),
    /// 描边时按住滑过的路径。
    Trace(Vec<PhysicalPoint>),
    Shape {
        kind: DrawShapeKind,
        start: PhysicalPoint,
        end: PhysicalPoint,
    },
}

#[derive(Debug, Clone)]
pub struct TextDraft {
    pub pos: PhysicalPoint,
    pub text: String,
    pub color: Rgba,
    pub font_size: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SpotlightState {
    pub enabled: bool,
    pub center: PhysicalPoint,
    pub radius: f32,
    pub dim_alpha: u8,
}
