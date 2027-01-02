//! 各工具栏与面板共用的小组件：提示气泡，以及按文字加宽的控件宽度。

use din_core::PhysicalRect;

use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, UiPalette};

/// 滚轮在一组选项里挪一格：往上滚选上一个，往下滚选下一个，到头就停。
pub fn step_option<T: Copy + PartialEq>(all: &[T], current: T, delta: i32) -> T {
    let at = all.iter().position(|&v| v == current).unwrap_or(0) as i32;
    let next = (at - delta.signum()).clamp(0, all.len() as i32 - 1);
    all[next as usize]
}

/// 使用 DirectWrite 精确测量白底圆角按键提示气泡的物理像素尺寸。
pub fn measure_tooltip(label: &str, keys: &[&str], scale: f32) -> (i32, i32, i32, [i32; 3]) {
    let t = ToolbarTheme::for_scale(scale);
    let pad_x = t.tooltip_pad_x;
    let gap = (5.0 * t.scale).round() as i32;
    let tip_h = t.tooltip_h;
    let label_w = measure_text_width(label, TextStyle::UiRegular, t.scale).ceil() as i32
        + (4.0 * t.scale).round() as i32;

    let mut key_widths = [0i32; 3];
    let mut keys_total_w = 0i32;
    for (i, key) in keys.iter().take(3).enumerate() {
        let text_w = measure_text_width(key, TextStyle::UiCaption, t.scale).ceil() as i32;
        let kw = (text_w + (11.0 * t.scale).round() as i32).max((20.0 * t.scale).round() as i32);
        key_widths[i] = kw;
        keys_total_w += gap + kw;
    }

    let tip_w = pad_x * 2 + label_w + keys_total_w;
    (tip_w, tip_h, label_w, key_widths)
}

/// 在给定 `Surface` 上绘制统一风格的白底黑字 + 灰底按键胶囊提示气泡。
pub fn draw_tooltip_card(
    surface: &mut Surface<'_>,
    tip_rect: PhysicalRect,
    label: &str,
    keys: &[&str],
    scale: f32,
    with_shadow: bool,
    texts: &mut Vec<TextRun>,
) {
    let palette = crate::theme::ov().ui();
    draw_tooltip_card_themed(
        surface,
        tip_rect,
        label,
        keys,
        scale,
        with_shadow,
        &palette,
        texts,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_tooltip_card_themed(
    surface: &mut Surface<'_>,
    tip_rect: PhysicalRect,
    label: &str,
    keys: &[&str],
    scale: f32,
    with_shadow: bool,
    palette: &UiPalette,
    texts: &mut Vec<TextRun>,
) {
    let t = ToolbarTheme::for_scale(scale);
    let (_, _, label_w, key_widths) = measure_tooltip(label, keys, scale);
    let pad_x = t.tooltip_pad_x;
    let gap = (5.0 * t.scale).round() as i32;
    let key_h = t.tooltip_key_h;
    let tip_radius = t.tooltip_radius;

    if with_shadow {
        surface.draw_soft_shadow(tip_rect, tip_radius, (2.5 * t.scale).round() as i32);
    }
    surface.fill_rounded_rect(tip_rect, tip_radius, palette.toolbar_bg);
    surface.stroke_rounded_rect(tip_rect, tip_radius, t.border_width, palette.border);

    let mut cx = tip_rect.x + pad_x;
    texts.push(TextRun {
        x: cx,
        y: tip_rect.y,
        width: label_w,
        height: tip_rect.height as i32,
        text: label.into(),
        style: TextStyle::UiRegular,
        align: TextAlign::Center,
        color: palette.text_primary,
    });
    cx += label_w;

    let key_y = tip_rect.y + (tip_rect.height as i32 - key_h) / 2;
    for (i, key) in keys.iter().take(3).enumerate() {
        cx += gap;
        let kw = key_widths[i];
        let krc = PhysicalRect::new(cx, key_y, kw as u32, key_h as u32);
        surface.fill_rounded_rect(krc, t.tooltip_key_radius, palette.key_bg);
        texts.push(TextRun {
            x: krc.x,
            y: krc.y,
            width: kw,
            height: key_h,
            text: (*key).into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: palette.text_primary,
        });
        cx += kw;
    }
}

/// 放文字的宽度：中英文都实测按内容定宽（规则 01），不小于设计稿 `base`。
///
/// `labels` 传这个位置可能出现的全部文字，状态切换时宽度就不会跳动；`pad` 为左右内边距之和
/// （逻辑 px；新代码优先用 `button_spacing::text_button_width` 按字号推导留白）。
pub fn fit_width(base: i32, labels: &[&str], style: TextStyle, pad: f32, scale: f32) -> i32 {
    let text_w = labels
        .iter()
        .map(|l| measure_text_width(l, style, scale).ceil() as i32)
        .max()
        .unwrap_or(0);
    base.max(text_w + (pad * scale).round() as i32)
}
