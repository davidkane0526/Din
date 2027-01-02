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

pub(crate) use backend::line_metrics;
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

/// 样式的逻辑字号（DIP，scale=1）。间距推导以它为基准（见 `button_spacing`）。
pub fn font_size_logical(style: TextStyle) -> f32 {
    match style {
        TextStyle::UiTitle => FONT_SIZE_UI_TITLE,
        TextStyle::UiBody | TextStyle::UiBodySemibold => FONT_SIZE_UI_BODY,
        TextStyle::UiRegular => FONT_SIZE_UI_REGULAR,
        TextStyle::UiSemibold => FONT_SIZE_UI_SEMIBOLD,
        TextStyle::UiValue => FONT_SIZE_UI_VALUE,
        TextStyle::UiCaption => FONT_SIZE_UI_CAPTION,
        TextStyle::MonoSemibold => FONT_SIZE_MONO_SEMIBOLD,
        TextStyle::MonoRegular => FONT_SIZE_MONO_REGULAR,
        TextStyle::UiDisplay => 64.0,
    }
}

/// 代表字形（汉字/大写字母）的墨迹高占字号的比例。
/// 微软雅黑汉字墨迹约 0.88em，行盒其余部分即文字自带空白。
pub const GLYPH_INK_HEIGHT_EM: f32 = 0.88;
/// 代表字形墨迹在基线以下的部分（em）：汉字基本坐在基线上，留少量下伸。
const GLYPH_INK_BELOW_BASELINE_EM: f32 = 0.02;

/// 行盒内文字自带的上下空白（物理 px）：行盒高与基线位置来自字体 metrics
/// （DirectWrite 读 font face 的 ascent/descent/lineGap，portable 读 ab_glyph
/// ascent/descent），墨迹高按代表字形比例。按钮上下内边距用它扣除
/// （目标视觉留白 − 固有空白，见 `button_spacing::vertical_pads`）。
pub fn line_blank(style: TextStyle, scale: f32) -> (f32, f32) {
    let s = scale.clamp(1.0, 3.0);
    let font_px = (font_size_logical(style) * s).round().max(10.0);
    let (line_h, baseline) = line_metrics(style, s).unwrap_or((font_px * 1.32, font_px * 1.06));
    let ink_top = baseline - font_px * (GLYPH_INK_HEIGHT_EM - GLYPH_INK_BELOW_BASELINE_EM);
    let ink_bottom = baseline + font_px * GLYPH_INK_BELOW_BASELINE_EM;
    (
        ink_top.clamp(0.0, line_h),
        (line_h - ink_bottom).clamp(0.0, line_h),
    )
}

/// 实测墨迹中心校正（物理 px）：单行文字按行盒段落居中放进高 `box_height`
/// 的矩形时，实际字形墨迹（黑盒）中心相对矩形中心的偏移，取反即绘制时
/// 应给文字矩形 y 加的平移量，正值下移、负值上移。
///
/// 代表字形模型（[`line_blank`]）与真实字体/文案偏差可达 1px 量级：
/// 微软雅黑 UI 的 ascent/descent 不对称、全角标点墨迹顶低于汉字，
/// 模型校正量在 scale=1 时甚至被取整成 0（beta.17 实测 tooltip 墨迹
/// 中心仍偏下约 1px）。因此绘制侧优先用这里量到的真实墨迹上下界：
/// Windows 读 DirectWrite 布局的 `GetOverhangMetrics`（墨迹相对布局盒
/// 的溢出量，负值即盒内留白），portable 读字形轮廓 bounds。
/// 量不到（无字体/空文案）返回 `None`，调用方回退模型校正。
///
/// 结果按（文案、样式、缩放、盒高）缓存，绘制热路径不重复建布局。
pub fn ink_center_correction(
    text: &str,
    style: TextStyle,
    scale: f32,
    box_height: i32,
) -> Option<f32> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    type CacheKey = (String, TextStyle, u16, i32);
    thread_local! {
        static CACHE: RefCell<HashMap<CacheKey, Option<f32>>> = RefCell::new(HashMap::new());
    }
    if text.is_empty() || box_height <= 0 {
        return None;
    }
    let scale_key = (scale.clamp(1.0, 3.0) * 100.0).round() as u16;
    let key = (text.to_string(), style, scale_key, box_height);
    if let Some(cached) = CACHE.with(|c| c.borrow().get(&key).copied()) {
        return cached;
    }
    let font_px = font_size_logical(style) * scale.clamp(1.0, 3.0);
    let measured = backend::ink_bounds_y(text, style, scale, box_height)
        .and_then(|(ink_top, ink_bottom, baseline)| {
            if !(ink_top.is_finite() && ink_bottom.is_finite() && baseline.is_finite())
                || ink_bottom <= ink_top
            {
                return None;
            }
            // 绘制时基线会被网格拟合吸附到整数像素（DirectWrite DEFAULT
            // 渲染模式 / portable 取整基线），设计墨迹界不含这一步：
            // beta.17 快照里墨迹行 9..20、上/下留白 9/7，设计中心却只
            // 偏下不到半像素，吸附把整行又往下推。校正须按吸附后的
            // 实际墨迹位置算，否则取整后仍为 0、视觉上继续偏下。
            let snap = baseline.round() - baseline;
            let (ink_top, ink_bottom, baseline) =
                (ink_top + snap, ink_bottom + snap, baseline + snap);
            // 视觉中心以字身主体为准：g/y 降部、全角标点尾巴等稀疏笔画
            // 会把全文墨迹界中心拉偏（英文文案实测多偏约 1px），故上下界
            // 钳制在字身主体范围内（基线上 1.0em、基线下 0.10em），
            // 汉字/数字/大写字母墨迹不受影响，只截降部与标点尾巴。
            let top = ink_top.max(baseline - font_px);
            let bottom = ink_bottom.min(baseline + font_px * 0.10);
            Some(box_height as f32 * 0.5 - (top + bottom) * 0.5)
        })
        // 校正量不可能超过半个字号量级；超出说明量测异常，宁可回退模型。
        .filter(|v| v.is_finite() && v.abs() <= font_px);
    CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert(key, measured);
    });
    measured
}

#[cfg(test)]
mod ink_diag {
    use super::*;
    #[test]
    fn ink_bounds_diagnostic() {
        let mut out = String::new();
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for (label, text, style, h) in [
                (
                    "zh",
                    "描边：点一下或按住滑过几块，滚轮换层",
                    TextStyle::UiRegular,
                    (28.0 * scale).round() as i32,
                ),
                (
                    "en",
                    "Outline: click or drag across regions, scroll to change layer",
                    TextStyle::UiRegular,
                    (28.0 * scale).round() as i32,
                ),
                (
                    "badge",
                    "7",
                    TextStyle::UiCaption,
                    (18.0 * scale).round() as i32,
                ),
                (
                    "pill",
                    "已复制到剪贴板",
                    TextStyle::UiBodySemibold,
                    (43.0 * scale).round() as i32,
                ),
            ] {
                out.push_str(&format!(
                    "scale={scale} {label} h={h} bounds={:?} corr={:?}\n",
                    backend::ink_bounds_y(text, style, scale, h),
                    ink_center_correction(text, style, scale, h)
                ));
            }
        }
        panic!("INK DIAGNOSTIC\n{out}");
    }
}
