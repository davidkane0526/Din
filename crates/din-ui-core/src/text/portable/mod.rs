//! 不依赖系统文字接口的实现：读取系统自带字体，用 `ab_glyph` 画字。
//!
//! 一个字体都找不到时退回估算宽度，并且不画字。

mod fonts;
mod layout;
mod raster;
#[cfg(test)]
mod tests;

use din_core::{PhysicalRect, Rgba};

use self::fonts::Role;
use self::layout::Setter;
use self::raster::Mask;
pub use self::raster::TextSurface;
use super::{fallback_estimate_width, TextAlign, TextRun, TextStyle, WEIGHT_SEMI_BOLD};
use crate::theme::FONT_MONO_FAMILY;

fn setter(style: TextStyle, scale: f32) -> Option<Setter> {
    let (family, px, weight) = style.spec(scale);
    let role = if family == FONT_MONO_FAMILY {
        Role::Mono
    } else if weight >= WEIGHT_SEMI_BOLD {
        Role::Bold
    } else {
        Role::Regular
    };
    Setter::new(role, px)
}

fn weight_role(bold: bool) -> Role {
    if bold {
        Role::Bold
    } else {
        Role::Regular
    }
}

/// 行盒高与基线位置（物理 px），来自 ab_glyph ascent/descent。
pub fn line_metrics(style: TextStyle, scale: f32) -> Option<(f32, f32)> {
    let setter = setter(style, scale)?;
    let (ascent, descent) = setter.ascent_descent();
    Some((ascent + descent, ascent))
}

/// 实测墨迹上下界与基线（相对盒顶，见 `text::ink_center_correction`）：
/// 绘制侧基线落在盒内 `(box_height - 行盒高) / 2 + ascent` 处，
/// 字形轮廓 bounds 相对基线给出墨迹上下界。
pub fn ink_bounds_y(
    text: &str,
    style: TextStyle,
    scale: f32,
    box_height: i32,
) -> Option<(f32, f32, f32)> {
    let setter = setter(style, scale)?;
    let (ink_top, ink_bottom) = setter.ink_bounds_y(text)?;
    let (ascent, descent) = setter.ascent_descent();
    let baseline = (box_height as f32 - ascent - descent) * 0.5 + ascent;
    Some((baseline + ink_top, baseline + ink_bottom, baseline))
}

pub fn measure_text_width(text: &str, style: TextStyle, scale: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    setter(style, scale).map_or_else(
        || fallback_estimate_width(text, scale),
        |s| s.line(text).width,
    )
}

/// 遮罩四周的留白，与 Windows 实现一致，标注位置才不会随平台偏移。
const PAD: f32 = 2.0;

pub fn rasterize_text_mask(
    text: &str,
    font_px: i32,
    bold: bool,
    italic: bool,
    centered: bool,
) -> Option<(Vec<u8>, usize, usize)> {
    if text.is_empty() {
        return None;
    }
    let setter = Setter::new(weight_role(bold), font_px.max(10) as f32)?;
    let lines: Vec<_> = text.split('\n').map(|l| setter.line(l)).collect();
    let text_w = lines.iter().fold(0.0f32, |w, l| w.max(l.width)).ceil();
    let line_h = setter.line_height();
    let pad_right = if italic {
        (font_px / 4).max(4) as f32
    } else {
        PAD + 1.0
    };
    let w = (text_w + PAD + pad_right).clamp(4.0, 2048.0);
    let h = ((line_h * lines.len() as f32).ceil() + PAD * 2.0).clamp(4.0, 512.0);
    let mut mask = Mask::new(w as usize, h as usize);
    let x = if centered {
        ((w - text_w) * 0.5).round()
    } else {
        PAD
    };
    let ascent = setter.ascent_descent().0;
    for (i, line) in lines.iter().enumerate() {
        let baseline = (PAD + ascent + line_h * i as f32).round();
        mask.draw_line(&setter, line, x, baseline);
    }
    if italic {
        mask.slant(PAD + ascent + line_h * (lines.len() - 1) as f32);
    }
    Some((mask.data, mask.width, mask.height))
}

pub fn measure_text_caret_offset(font_px: i32, bold: bool, _italic: bool) -> (i32, i32) {
    let px = font_px.max(10) as f32;
    let Some(setter) = Setter::new(weight_role(bold), px) else {
        return (2, (px * 0.68).round() as i32);
    };
    let x = PAD + setter.line("|").width * 0.5;
    let y = PAD + setter.line_height() * 0.5;
    (x.round() as i32, y.round() as i32)
}

pub fn measure_multiline_text(
    text: &str,
    max_width: f32,
    font_px: f32,
    semibold: bool,
) -> (i32, i32) {
    if text.is_empty() {
        return (0, font_px.ceil() as i32);
    }
    let Some(setter) = Setter::new(weight_role(semibold), font_px) else {
        return (max_width as i32, (font_px * 1.4).ceil() as i32);
    };
    let lines = setter.wrap(text, max_width.max(32.0));
    let width = lines
        .iter()
        .fold(0.0f32, |w, l| w.max(setter.line(l).width));
    let height = setter.line_height() * lines.len() as f32;
    (width.ceil() as i32, height.ceil() as i32)
}

/// 在矩形内绘制自动换行的文字，超出部分裁掉。
pub fn draw_multiline_text(
    surface: &mut TextSurface,
    rect: PhysicalRect,
    text: &str,
    font_px: f32,
    semibold: bool,
    color: Rgba,
) {
    let Some(setter) = Setter::new(weight_role(semibold), font_px) else {
        return;
    };
    let mut mask = Mask::new(rect.width as usize, rect.height as usize);
    let ascent = setter.ascent_descent().0;
    let lines = setter.wrap(text, (rect.width as f32).max(32.0));
    for (i, line) in lines.iter().enumerate() {
        let baseline = (ascent + setter.line_height() * i as f32).round();
        mask.draw_line(&setter, &setter.line(line), 0.0, baseline);
    }
    surface.blend(&mask, rect.x, rect.y, color);
}

/// 某个缩放下的整套字体。字体文件全局共用，这里只记缩放。
pub struct FontSet {
    scale: f32,
}

impl FontSet {
    pub fn new(scale: f32) -> Self {
        Self {
            scale: scale.clamp(1.0, 3.0),
        }
    }

    pub fn draw_runs(&self, surface: &mut TextSurface, runs: &[TextRun]) {
        for run in runs {
            self.draw_run(surface, run);
        }
    }

    fn draw_run(&self, surface: &mut TextSurface, run: &TextRun) {
        let Some(setter) = setter(run.style, self.scale) else {
            return;
        };
        let box_w = run.width as f32;
        let line = match run.align {
            TextAlign::LeftEllipsis => setter.line_with_ellipsis(&run.text, box_w),
            TextAlign::Left | TextAlign::Center => setter.line(&run.text),
        };
        if line.glyphs.is_empty() {
            return;
        }
        let (ascent, descent) = setter.ascent_descent();
        let mut mask = Mask::new(
            (line.width + PAD * 2.0).ceil() as usize,
            (ascent + descent + PAD * 2.0).ceil() as usize,
        );
        mask.draw_line(&setter, &line, PAD, (PAD + ascent).round());
        let x = match run.align {
            TextAlign::Center => run.x as f32 + (box_w - line.width) * 0.5,
            TextAlign::Left | TextAlign::LeftEllipsis => run.x as f32,
        };
        let y = run.y as f32 + (run.height as f32 - ascent - descent) * 0.5;
        surface.blend(
            &mask,
            (x - PAD).round() as i32,
            (y - PAD).round() as i32,
            run.color,
        );
    }
}
