//! 各工具栏与面板共用的小组件：提示气泡，以及按文字加宽的控件宽度。

use din_core::PhysicalRect;

use crate::button_spacing::{
    button_height, height_with_visual_pad, icon_gap, ink_center_dy, pad_x, text_button_width,
    PadDensity,
};
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{ToolbarTheme, UiPalette};

/// 滚轮在一组选项里挪一格：往上滚选上一个，往下滚选下一个，到头就停。
pub fn step_option<T: Copy + PartialEq>(all: &[T], current: T, delta: i32) -> T {
    let at = all.iter().position(|&v| v == current).unwrap_or(0) as i32;
    let next = (at - delta.signum()).clamp(0, all.len() as i32 - 1);
    all[next as usize]
}

/// tooltip 文案字号与密度档：条高、左右留白、图文间距都由它推导（规则 02/03）。
const TOOLTIP_STYLE: TextStyle = TextStyle::UiRegular;
const TOOLTIP_DENSITY: PadDensity = PadDensity::Compact;
/// 快捷键徽标字号；徽标高目标视觉留白 0.30em，由改造前写死 17（11.5 字号）反推。
const TOOLTIP_KEY_STYLE: TextStyle = TextStyle::UiCaption;
const TOOLTIP_KEY_PAD_Y_EM: f32 = 0.30;

/// 快捷键徽标高度（物理 px）：按目标视觉留白扣固有空白推导，不再写死。
pub fn tooltip_key_height(scale: f32) -> i32 {
    height_with_visual_pad(TOOLTIP_KEY_STYLE, TOOLTIP_KEY_PAD_Y_EM, scale)
}

/// 使用 DirectWrite 精确测量提示气泡的物理像素尺寸。
/// 条高 = 字号 + 固有空白反推的上下留白（Compact 档，13 字号时约 28，
/// 改造前写死 26）；左右留白与文案-徽标间距是字号的 em 函数；
/// 文案与徽标宽中英文都实测按内容定宽（规则 01）。
pub fn measure_tooltip(label: &str, keys: &[&str], scale: f32) -> (i32, i32, i32, [i32; 3]) {
    let t = ToolbarTheme::for_scale(scale);
    let pad_x = pad_x(TOOLTIP_STYLE, TOOLTIP_DENSITY, t.scale);
    let gap = icon_gap(TOOLTIP_STYLE, TOOLTIP_DENSITY, t.scale);
    let tip_h = button_height(TOOLTIP_STYLE, TOOLTIP_DENSITY, t.scale);
    let label_w = measure_text_width(label, TOOLTIP_STYLE, t.scale).ceil() as i32;

    let mut key_widths = [0i32; 3];
    let mut keys_total_w = 0i32;
    for (i, key) in keys.iter().take(3).enumerate() {
        // 徽标宽 = 实测字宽 + 左右留白（Compact 档），不小于设计稿最小宽 20。
        let kw = text_button_width(
            &[key],
            TOOLTIP_KEY_STYLE,
            PadDensity::Compact,
            t.scale,
            (20.0 * t.scale).round() as i32,
        );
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
    let pad_x = pad_x(TOOLTIP_STYLE, TOOLTIP_DENSITY, t.scale);
    let gap = icon_gap(TOOLTIP_STYLE, TOOLTIP_DENSITY, t.scale);
    let key_h = tooltip_key_height(t.scale);
    let tip_radius = t.tooltip_radius;

    if with_shadow {
        surface.draw_soft_shadow(tip_rect, tip_radius, (2.5 * t.scale).round() as i32);
    }
    surface.fill_rounded_rect(tip_rect, tip_radius, palette.toolbar_bg);
    surface.stroke_rounded_rect(tip_rect, tip_radius, t.border_width, palette.border);

    let mut cx = tip_rect.x + pad_x;
    // 行盒居中不等于墨迹居中：按文案实测墨迹上下界平移，墨迹中心对齐
    // 条中心（规则 02）。代表字形模型在 scale=1 时校正量仅 +0.26px、
    // 取整为 0 且方向与实测相反（墨迹实际偏下约 1px），不能只靠模型。
    let label_dy = ink_center_dy(label, TOOLTIP_STYLE, t.scale, tip_rect.height as i32);
    texts.push(TextRun {
        x: cx,
        y: tip_rect.y + label_dy,
        width: label_w,
        height: tip_rect.height as i32,
        text: label.into(),
        style: TOOLTIP_STYLE,
        align: TextAlign::Center,
        color: palette.text_primary,
    });
    cx += label_w;

    // 徽标矩形本身与条浮点居中（旧整数居中 (26-17)/2 本身就偏下 0.5px）；
    // 徽标文字再按自身实测墨迹校正，与文案墨迹中心一致。
    // 矩形不再叠加文字校正量，避免与文字平移双重计数。
    let key_y = tip_rect.y + ((tip_rect.height as i32 - key_h) as f32 * 0.5).round() as i32;
    for (i, key) in keys.iter().take(3).enumerate() {
        cx += gap;
        let kw = key_widths[i];
        let krc = PhysicalRect::new(cx, key_y, kw as u32, key_h as u32);
        surface.fill_rounded_rect(krc, t.tooltip_key_radius, palette.key_bg);
        texts.push(TextRun {
            x: krc.x,
            y: krc.y + ink_center_dy(key, TOOLTIP_KEY_STYLE, t.scale, key_h),
            width: kw,
            height: key_h,
            text: (*key).into(),
            style: TOOLTIP_KEY_STYLE,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_size_derived_from_spacing_rules() {
        // 条高由字号+固有空白推导（Compact 档约 28，改造前写死 26）。
        let (tip_w, tip_h, label_w, key_widths) =
            measure_tooltip("描边：点一下或按住滑过几块，滚轮换层", &["7"], 1.0);
        assert!((27..=29).contains(&tip_h), "tip_h={tip_h}");
        // 按内容定宽：文案宽即实测字宽，不再额外加写死量。
        let text_w = measure_text_width(
            "描边：点一下或按住滑过几块，滚轮换层",
            TextStyle::UiRegular,
            1.0,
        )
        .ceil() as i32;
        assert_eq!(label_w, text_w);
        // 总宽 = 左右留白（em 推导）+ 文案 + 图文间距（em 推导）+ 徽标。
        let expect = pad_x(TextStyle::UiRegular, PadDensity::Compact, 1.0) * 2
            + label_w
            + icon_gap(TextStyle::UiRegular, PadDensity::Compact, 1.0)
            + key_widths[0];
        assert_eq!(tip_w, expect);
        assert!(key_widths[0] >= 20);
        // 徽标高推导值与改造前 17 偏差 ≤1。
        assert!((tooltip_key_height(1.0) - 17).abs() <= 1);
        // 无徽标时总宽只剩留白+文案；DPI 放大时条高随字号同比例。
        let (w0, _, _, _) = measure_tooltip("复制", &[], 1.0);
        assert_eq!(
            w0,
            pad_x(TextStyle::UiRegular, PadDensity::Compact, 1.0) * 2
                + measure_text_width("复制", TextStyle::UiRegular, 1.0).ceil() as i32
        );
        let (_, h2, _, _) = measure_tooltip("复制", &[], 2.0);
        assert!((h2 - tip_h * 2).abs() <= 2, "h2={h2} tip_h={tip_h}");
    }

    #[test]
    fn tooltip_ink_centers_align() {
        // 文案与徽标文字都按实测墨迹校正（雅黑 scale=1 时非零、向上，
        // 不再被模型小量取整成 0），徽标矩形中心与条中心偏差 ≤0.5px。
        let label = "描边：点一下或按住滑过几块，滚轮换层";
        let (tip_w, tip_h, _, _) = measure_tooltip(label, &["7"], 1.0);
        let mut buf = vec![0u8; (tip_w * tip_h * 4) as usize];
        let mut texts = Vec::new();
        {
            let mut surface = Surface::new(tip_w as usize, tip_h as usize, &mut buf);
            draw_tooltip_card(
                &mut surface,
                PhysicalRect::new(0, 0, tip_w as u32, tip_h as u32),
                label,
                &["7"],
                1.0,
                false,
                &mut texts,
            );
        }
        assert_eq!(texts.len(), 2);
        let label_dy = ink_center_dy(label, TOOLTIP_STYLE, 1.0, tip_h);
        assert_eq!(texts[0].y, label_dy);
        // 雅黑下墨迹偏下，校正应向上且非零；其他字体方向随实测。
        #[cfg(windows)]
        assert!(label_dy < 0, "label_dy={label_dy} 应向上校正");
        let key_h = tooltip_key_height(1.0);
        let key_dy = ink_center_dy("7", TOOLTIP_KEY_STYLE, 1.0, key_h);
        let key_y = texts[1].y - key_dy;
        assert!(
            (key_y * 2 + key_h - tip_h).abs() <= 1,
            "key_y={key_y} key_h={key_h} tip_h={tip_h}"
        );
        #[cfg(windows)]
        assert!(key_dy <= 0, "key_dy={key_dy} 不应向下校正");
    }
}
