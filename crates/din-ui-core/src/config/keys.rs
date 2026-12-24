//! 枚举与颜色在配置文件里的写法。

use crate::canvas::{ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, StrokeMode};
use din_core::Rgba;

pub fn format_hex_rgb(c: Rgba) -> String {
    if c.a == 255 {
        format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", c.r, c.g, c.b, c.a)
    }
}

pub fn parse_hex_rgb(s: &str) -> Option<Rgba> {
    let hex = s.trim().strip_prefix('#')?;
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Rgba::new(r, g, b, 255))
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Rgba::new(r, g, b, a))
        }
        _ => None,
    }
}

pub const fn shape_kind_key(k: ShapeKind) -> &'static str {
    match k {
        ShapeKind::Rect => "rect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Circle => "circle",
        ShapeKind::Line => "line",
    }
}

pub fn parse_shape_kind(s: &str) -> ShapeKind {
    match s {
        "rect" => ShapeKind::Rect,
        "ellipse" => ShapeKind::Ellipse,
        "circle" => ShapeKind::Circle,
        _ => ShapeKind::Line,
    }
}

pub const fn line_style_key(s: LineStyle) -> &'static str {
    match s {
        LineStyle::Solid => "solid",
        LineStyle::Dash => "dash",
        LineStyle::Dot => "dot",
        LineStyle::DashDot => "dash_dot",
        LineStyle::DashDotDot => "dash_dot_dot",
    }
}

pub fn parse_line_style(s: &str) -> LineStyle {
    match s {
        "dash" => LineStyle::Dash,
        "dot" => LineStyle::Dot,
        "dash_dot" => LineStyle::DashDot,
        "dash_dot_dot" => LineStyle::DashDotDot,
        _ => LineStyle::Solid,
    }
}

pub const fn arrow_style_key(s: ArrowStyle) -> &'static str {
    match s {
        ArrowStyle::OpenSingle => "open_single",
        ArrowStyle::OpenDouble => "open_double",
        ArrowStyle::FilledSingle => "filled_single",
        ArrowStyle::FilledDouble => "filled_double",
        ArrowStyle::Tapered => "tapered",
        ArrowStyle::Dimension => "dimension",
        ArrowStyle::DimensionArrow => "dimension_arrow",
    }
}

pub fn parse_arrow_style(s: &str) -> ArrowStyle {
    match s {
        "open_double" => ArrowStyle::OpenDouble,
        "filled_single" => ArrowStyle::FilledSingle,
        "filled_double" => ArrowStyle::FilledDouble,
        "tapered" => ArrowStyle::Tapered,
        "dimension" => ArrowStyle::Dimension,
        "dimension_arrow" => ArrowStyle::DimensionArrow,
        _ => ArrowStyle::OpenSingle,
    }
}

pub const fn step_format_key(f: StepFormat) -> &'static str {
    match f {
        StepFormat::Arabic => "arabic",
        StepFormat::Roman => "roman",
        StepFormat::LowerAlpha => "lower_alpha",
        StepFormat::UpperAlpha => "upper_alpha",
        StepFormat::Chinese => "chinese",
    }
}

pub fn parse_step_format(s: &str) -> StepFormat {
    match s {
        "roman" => StepFormat::Roman,
        "lower_alpha" => StepFormat::LowerAlpha,
        "upper_alpha" => StepFormat::UpperAlpha,
        "chinese" => StepFormat::Chinese,
        _ => StepFormat::Arabic,
    }
}

pub const fn stroke_mode_key(m: StrokeMode) -> &'static str {
    match m {
        StrokeMode::Rect => "rect",
        StrokeMode::Brush => "brush",
    }
}

pub fn parse_stroke_mode(s: &str) -> StrokeMode {
    match s {
        "rect" => StrokeMode::Rect,
        _ => StrokeMode::Brush,
    }
}

pub const fn mosaic_effect_key(e: MosaicEffect) -> &'static str {
    match e {
        MosaicEffect::Pixelate => "pixelate",
        MosaicEffect::Blur => "blur",
    }
}

pub fn parse_mosaic_effect(s: &str) -> MosaicEffect {
    match s {
        "blur" => MosaicEffect::Blur,
        _ => MosaicEffect::Pixelate,
    }
}
