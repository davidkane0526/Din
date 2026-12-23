//! 没有接入字体引擎的平台用的占位实现：宽度靠估算，不画字。

use super::{fallback_estimate_width, TextStyle};

pub fn measure_text_width(text: &str, _style: TextStyle, scale: f32) -> f32 {
    fallback_estimate_width(text, scale)
}

pub fn rasterize_text_mask(
    _text: &str,
    _font_px: i32,
    _bold: bool,
    _italic: bool,
    _centered: bool,
) -> Option<(Vec<u8>, usize, usize)> {
    None
}

pub fn measure_text_caret_offset(font_px: i32, _bold: bool, _italic: bool) -> (i32, i32) {
    (2, (font_px.max(10) as f32 * 0.68).round() as i32)
}

pub fn measure_multiline_text(
    _text: &str,
    max_width: f32,
    font_px: f32,
    _semibold: bool,
) -> (i32, i32) {
    (max_width as i32, (font_px * 1.4).ceil() as i32)
}

/// 某个缩放下的整套字体。占位实现不持有字体，接入字体引擎时在这里创建。
pub struct FontSet;

impl FontSet {
    pub fn new(_scale: f32) -> Self {
        Self
    }
}
