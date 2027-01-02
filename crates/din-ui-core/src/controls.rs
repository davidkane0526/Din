//! 工具栏与面板共用的控件绘制：按钮、下拉框、输入框与工具栏底板。

use din_core::{PhysicalRect, Rgba};

use crate::button_spacing::{text_button_width, PadDensity};
use crate::icons::draw_chevron_icon;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{
    PanelTheme, ToolbarTheme, UiPalette, ACCENT, ACCENT_HOVER, ACCENT_TRACK, DANGER_BTN_BG,
    DANGER_BTN_HOVER, WHITE,
};

/// 按当前运行时调色板绘制支持半透明预乘合成的圆角工具栏底板与左侧 6 点抓手。
pub fn draw_toolbar_shell_themed(
    surface: &mut Surface<'_>,
    width: i32,
    height: i32,
    grip_rect: PhysicalRect,
    t: ToolbarTheme,
    palette: &UiPalette,
) {
    let full = PhysicalRect::new(0, 0, width as u32, height as u32);
    surface.clear_transparent();
    surface.fill_rounded_rect(full, t.bar_radius, palette.toolbar_bg);
    surface.stroke_rounded_rect(full, t.bar_radius, t.border_width, palette.border);

    let grip_cx = grip_rect.x as f32 + grip_rect.width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    for col in [-1.0f32, 1.0] {
        for row in [-1.0f32, 0.0, 1.0] {
            surface.fill_circle(
                grip_cx + col * 2.2 * t.scale,
                cy + row * 4.2 * t.scale,
                1.1 * t.scale,
                palette.grip,
            );
        }
    }
}

pub fn draw_toolbar_button_bg_themed(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    active: bool,
    hovered: bool,
    disabled: bool,
    t: ToolbarTheme,
    palette: &UiPalette,
) {
    if active {
        surface.fill_rounded_rect(rect, t.btn_radius, palette.active_bg);
    } else if hovered && !disabled {
        surface.fill_rounded_rect(rect, t.btn_radius, palette.hover);
    }
}

pub fn toolbar_icon_color_themed(active: bool, disabled: bool, palette: &UiPalette) -> Rgba {
    if active {
        ACCENT
    } else if disabled {
        palette.icon_disabled
    } else {
        palette.text_primary
    }
}

pub fn draw_toolbar_divider_themed(
    surface: &mut Surface<'_>,
    x: i32,
    bar_h: i32,
    scale: f32,
    palette: &UiPalette,
) {
    let div_y = (9.0 * scale).round() as i32;
    let div_h = (bar_h - (18.0 * scale).round() as i32).max(4);
    surface.fill_rect(x, div_y, 1, div_h, palette.divider);
}

pub fn draw_panel_card_themed(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    pt: PanelTheme,
    palette: &UiPalette,
) {
    surface.fill_rounded_rect(rect, pt.card_radius, palette.card_bg);
    surface.stroke_rounded_rect(rect, pt.card_radius, 1.0, palette.border);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_modern_dropdown_themed(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    label: &str,
    open: bool,
    hovered: bool,
    pt: PanelTheme,
    palette: &UiPalette,
    texts: &mut Vec<TextRun>,
) {
    surface.fill_rounded_rect(rect, pt.ctrl_radius, palette.input_bg);
    let border = if open || hovered {
        ACCENT
    } else {
        palette.control_border
    };
    surface.stroke_rounded_rect(rect, pt.ctrl_radius, if open { 1.4 } else { 1.0 }, border);
    let pad = (12.0 * pt.scale).round() as i32;
    texts.push(TextRun {
        x: rect.x + pad,
        y: rect.y,
        width: (rect.width as i32 - pad - (28.0 * pt.scale).round() as i32).max(20),
        height: rect.height as i32,
        text: label.into(),
        style: TextStyle::UiBody,
        align: TextAlign::LeftEllipsis,
        color: palette.text_primary,
    });
    draw_chevron_icon(
        surface,
        rect.right() as f32 - 15.0 * pt.scale,
        rect.y as f32 + rect.height as f32 * 0.5,
        pt.scale * 1.15,
        open,
        palette.text_hint,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Danger,
}

#[derive(Debug, Clone, Copy)]
pub struct ButtonStyle {
    pub variant: ButtonVariant,
    pub hovered: bool,
    pub disabled: bool,
}

/// 按钮宽度，`base` 为设计稿宽度（DIP）：按内容定宽，左右留白随字号推导
/// （Regular 档 14 字号左右各 12，与改造前一致）。
pub fn button_width(base: f32, labels: &[&str], scale: f32) -> i32 {
    let base = (base * scale).round() as i32;
    text_button_width(
        labels,
        TextStyle::UiBodySemibold,
        PadDensity::Regular,
        scale,
        base,
    )
}

pub fn draw_modern_button_themed(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    label: &str,
    style: ButtonStyle,
    pt: PanelTheme,
    palette: &UiPalette,
    texts: &mut Vec<TextRun>,
) {
    let (bg, border, fg) = match style.variant {
        ButtonVariant::Primary => {
            if style.disabled {
                (palette.hover, None, palette.icon_disabled)
            } else if style.hovered {
                (ACCENT_HOVER, None, WHITE)
            } else {
                (ACCENT, None, WHITE)
            }
        }
        ButtonVariant::Secondary => {
            if style.disabled {
                (palette.hover, Some(palette.border), palette.icon_disabled)
            } else if style.hovered {
                (
                    palette.hover,
                    Some(palette.control_border),
                    palette.text_primary,
                )
            } else {
                (
                    palette.card_bg,
                    Some(palette.control_border),
                    palette.text_primary,
                )
            }
        }
        ButtonVariant::Danger => {
            if style.disabled {
                (palette.hover, None, palette.icon_disabled)
            } else if style.hovered {
                (DANGER_BTN_HOVER, None, WHITE)
            } else {
                (DANGER_BTN_BG, None, WHITE)
            }
        }
    };

    surface.fill_rounded_rect(rect, pt.ctrl_radius, bg);
    if let Some(bc) = border {
        surface.stroke_rounded_rect(rect, pt.ctrl_radius, 1.0, bc);
    }
    texts.push(TextRun {
        x: rect.x,
        y: rect.y,
        width: rect.width as i32,
        height: rect.height as i32,
        text: label.into(),
        style: TextStyle::UiBodySemibold,
        align: TextAlign::Center,
        color: fg,
    });
}

/// 进行中的主按钮：深色底上由亮色填充 `span`（占宽度比例的左右端），文字始终居中。
/// `flowing` 表示进度未知，亮色画成两端渐隐的流光。
pub fn draw_progress_button(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    label: &str,
    span: (f32, f32),
    flowing: bool,
    pt: PanelTheme,
    texts: &mut Vec<TextRun>,
) {
    surface.fill_rounded_rect(rect, pt.ctrl_radius, ACCENT_TRACK);
    surface.fill_rounded_rect_span(rect, pt.ctrl_radius, span, flowing, ACCENT);
    texts.push(TextRun {
        x: rect.x,
        y: rect.y,
        width: rect.width as i32,
        height: rect.height as i32,
        text: label.into(),
        style: TextStyle::UiBodySemibold,
        align: TextAlign::Center,
        color: WHITE,
    });
}

#[allow(clippy::too_many_arguments)]
pub fn draw_modern_input_themed(
    surface: &mut Surface<'_>,
    rect: PhysicalRect,
    value: &str,
    focused: bool,
    hovered: bool,
    pt: PanelTheme,
    palette: &UiPalette,
    texts: &mut Vec<TextRun>,
) {
    surface.fill_rounded_rect(rect, pt.ctrl_radius, palette.input_bg);
    let border = if focused {
        ACCENT
    } else if hovered {
        palette.text_hint
    } else {
        palette.control_border
    };
    surface.stroke_rounded_rect(
        rect,
        pt.ctrl_radius,
        if focused { 1.5 } else { 1.0 },
        border,
    );
    let pad = (12.0 * pt.scale).round() as i32;
    if !focused {
        texts.push(TextRun {
            x: rect.x + pad,
            y: rect.y,
            width: (rect.width as i32 - pad * 2).max(20),
            height: rect.height as i32,
            text: value.to_string(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: palette.text_primary,
        });
    }
}
