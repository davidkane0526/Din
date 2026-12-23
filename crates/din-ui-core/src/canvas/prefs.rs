//! 标注工具上次使用的样式，随配置保存。

use din_core::Rgba;

use super::{
    default_watermark_text, ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, StrokeMode,
    COLOR_PALETTE,
};

/// 标注工具样式持久化偏好（粗细、颜色、线型、箭头、圆角、字号、序号、马赛克、水印与子工具记忆）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationPrefs {
    pub palette: [Rgba; 6],
    pub color: Rgba,
    pub thickness: u32,
    pub shape_kind: ShapeKind,
    pub shape_filled: bool,
    pub shape_corner_radius: u32,
    pub line_style: LineStyle,
    pub arrow_style: ArrowStyle,
    pub text_size: u32,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_outline: bool,
    pub step_format: StepFormat,
    pub step_size: u32,
    pub mosaic_mode: StrokeMode,
    pub mosaic_effect: MosaicEffect,
    pub mosaic_strength: u32,
    pub mosaic_brush_size: u32,
    pub eraser_mode: StrokeMode,
    pub eraser_size: u32,
    pub watermark_text: String,
    pub watermark_color: Rgba,
    pub watermark_size: u32,
    pub watermark_opacity: u8,
    pub watermark_angle: i32,
    pub watermark_spacing: u32,
    pub arrow_group_polyline: bool,
    pub text_group_watermark: bool,
}

impl Default for AnnotationPrefs {
    fn default() -> Self {
        Self {
            palette: COLOR_PALETTE,
            color: Rgba::new(0xD9, 0x4B, 0x38, 0xFF),
            thickness: 6,
            shape_kind: ShapeKind::Line,
            shape_filled: false,
            shape_corner_radius: 0,
            line_style: LineStyle::Solid,
            arrow_style: ArrowStyle::OpenSingle,
            text_size: 50,
            text_bold: true,
            text_italic: false,
            text_outline: true,
            step_format: StepFormat::Arabic,
            step_size: 36,
            mosaic_mode: StrokeMode::Rect,
            mosaic_effect: MosaicEffect::Pixelate,
            mosaic_strength: 14,
            mosaic_brush_size: 24,
            eraser_mode: StrokeMode::Brush,
            eraser_size: 16,
            watermark_text: default_watermark_text().into(),
            watermark_color: Rgba::new(0x88, 0x90, 0x9E, 0xFF),
            watermark_size: 24,
            watermark_opacity: 28,
            watermark_angle: -30,
            watermark_spacing: 90,
            arrow_group_polyline: false,
            text_group_watermark: false,
        }
    }
}
