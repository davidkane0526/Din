//! 界面与标注文字：样式、排版数据，以及各平台的文字实现。
//!
//! 每个平台的实现都提供同样的一组接口：
//! - [`measure_text_width`]：单行文字宽度；
//! - [`measure_multiline_text`]：自动换行后的尺寸；
//! - [`rasterize_text_mask`]：把一行文字画成灰度遮罩；
//! - [`measure_text_caret_offset`]：输入光标相对遮罩左上角的位置；
//! - [`FontSet`]：某个缩放下的整套字体，由窗口持有。
//!
//! Windows 用 `directwrite`；其他平台用 `portable`，它读取系统字体并自行画字。
//! 想用系统文字接口（如 Core Text）时，新增一个实现文件并在这里按平台选用。

use din_core::Rgba;

use crate::theme::{
    FONT_MONO_FAMILY, FONT_SIZE_MONO_REGULAR, FONT_SIZE_MONO_SEMIBOLD, FONT_SIZE_UI_BODY,
    FONT_SIZE_UI_CAPTION, FONT_SIZE_UI_REGULAR, FONT_SIZE_UI_SEMIBOLD, FONT_SIZE_UI_TITLE,
    FONT_SIZE_UI_VALUE, FONT_UI_FAMILY,
};

#[cfg(windows)]
mod directwrite;
#[cfg(windows)]
use directwrite as backend;
// Windows 上只为测试而编译，这样不必换机器就能验证它。
#[cfg(any(not(windows), test))]
#[cfg_attr(windows, allow(dead_code))]
mod portable;
#[cfg(not(windows))]
use portable as backend;

pub use backend::{
    measure_multiline_text, measure_text_caret_offset, measure_text_width, rasterize_text_mask,
    FontSet,
};
#[cfg(windows)]
pub(crate) use directwrite::{
    create_canvas_text_layout, end_draw, release_dwrite_cache, with_canvas_d2d,
};
#[cfg(windows)]
pub use directwrite::{draw_multiline_text, set_text_audit};
#[cfg(not(windows))]
pub use portable::{draw_multiline_text, TextSurface};

// 字重取值与 OpenType / DirectWrite 一致。
const WEIGHT_SEMI_LIGHT: i32 = 350;
const WEIGHT_NORMAL: i32 = 400;
const WEIGHT_MEDIUM: i32 = 500;
const WEIGHT_SEMI_BOLD: i32 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextStyle {
    UiTitle,
    UiBody,
    UiBodySemibold,
    UiRegular,
    UiSemibold,
    UiValue,
    UiCaption,
    MonoSemibold,
    MonoRegular,
    /// 大号数字（倒计时等），细字重。
    UiDisplay,
}

impl TextStyle {
    #[cfg(windows)]
    const COUNT: usize = 10;
    #[cfg(windows)]
    const ALL: [Self; Self::COUNT] = [
        Self::UiTitle,
        Self::UiBody,
        Self::UiBodySemibold,
        Self::UiRegular,
        Self::UiSemibold,
        Self::UiValue,
        Self::UiCaption,
        Self::MonoSemibold,
        Self::MonoRegular,
        Self::UiDisplay,
    ];

    #[cfg(windows)]
    #[inline]
    const fn index(self) -> usize {
        match self {
            Self::UiTitle => 0,
            Self::UiBody => 1,
            Self::UiBodySemibold => 2,
            Self::UiRegular => 3,
            Self::UiSemibold => 4,
            Self::UiValue => 5,
            Self::UiCaption => 6,
            Self::MonoSemibold => 7,
            Self::MonoRegular => 8,
            Self::UiDisplay => 9,
        }
    }

    #[inline]
    fn spec(self, scale: f32) -> (&'static str, f32, i32) {
        let s = scale.clamp(1.0, 3.0);
        // 像素取整字号，确保微软雅黑在 100%/125%/150% DPI 下横竖笔画严格对齐物理像素网格。
        match self {
            Self::UiTitle => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_TITLE * s).round().max(11.0),
                WEIGHT_SEMI_BOLD,
            ),
            Self::UiBody => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_BODY * s).round().max(11.0),
                WEIGHT_NORMAL,
            ),
            Self::UiBodySemibold => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_BODY * s).round().max(11.0),
                WEIGHT_SEMI_BOLD,
            ),
            Self::UiRegular => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_REGULAR * s).round().max(10.0),
                WEIGHT_NORMAL,
            ),
            // 微软雅黑没有 Medium/Semibold 字重，Semibold 会落到 Bold 显得发粗；
            // 工具栏、提示卡等小字号改用 Medium（实际落到 Regular），观感更细。
            Self::UiSemibold => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_SEMIBOLD * s).round().max(10.0),
                WEIGHT_MEDIUM,
            ),
            Self::UiValue => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_VALUE * s).round().max(11.0),
                WEIGHT_MEDIUM,
            ),
            Self::UiCaption => (
                FONT_UI_FAMILY,
                (FONT_SIZE_UI_CAPTION * s).round().max(10.0),
                WEIGHT_NORMAL,
            ),
            Self::MonoSemibold => (
                FONT_MONO_FAMILY,
                (FONT_SIZE_MONO_SEMIBOLD * s).round().max(10.0),
                WEIGHT_SEMI_BOLD,
            ),
            Self::MonoRegular => (
                FONT_MONO_FAMILY,
                (FONT_SIZE_MONO_REGULAR * s).round().max(10.0),
                WEIGHT_NORMAL,
            ),
            Self::UiDisplay => ("Segoe UI", (64.0 * s).round(), WEIGHT_SEMI_LIGHT),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    LeftEllipsis,
    Center,
}

impl TextAlign {
    #[cfg(windows)]
    #[inline]
    const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::LeftEllipsis => 1,
            Self::Center => 2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextRun {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub text: String,
    pub style: TextStyle,
    pub align: TextAlign,
    pub color: Rgba,
}

/// 没有字体引擎时按字符粗略估算宽度。
fn fallback_estimate_width(text: &str, scale: f32) -> f32 {
    let base: f32 = text
        .chars()
        .map(|ch| {
            if ch == ' ' {
                4.2
            } else if ch.is_ascii() {
                7.6
            } else {
                13.2
            }
        })
        .sum();
    base * scale.clamp(1.0, 3.0)
}
