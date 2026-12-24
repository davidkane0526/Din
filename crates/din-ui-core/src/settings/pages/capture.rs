//! 截图页。

use super::super::controls::PageCtx;
use super::super::{
    ControlId, DropdownId, PIN_CARD_STYLE_OPTIONS, PIN_DBLCLK_OPTIONS, PIN_GLOW_BRIGHTNESS_OPTIONS,
    PIN_GLOW_COLOR_OPTIONS, PIN_GLOW_DISPLAY_OPTIONS, PIN_GLOW_THICKNESS_OPTIONS,
    SNAP_MODE_OPTIONS,
};
use super::material::GLOW_SWATCH_COLORS;
use super::TabView;
use crate::controls::draw_panel_card_themed;
use din_core::{tr, PhysicalRect};

pub fn render_capture_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;

    // 卡片 1：截图检测与引导
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.checkbox_row(
        ry,
        tr!("显示快捷键提示卡", "Show the shortcut card"),
        Some(tr!(
            "唤起截图时在屏幕角落显示，自动避让选区",
            "Appears in a screen corner while capturing and stays clear of your selection"
        )),
        cfg.show_shortcut_guide,
        ControlId::CheckShowGuide,
        true,
    );
    ry += pt.row_h;

    ctx.segmented_row(
        ry,
        tr!("默认元素吸附模式", "Snap to by default"),
        None,
        DropdownId::SnapMode,
        &SNAP_MODE_OPTIONS.map(|(_, l)| l.text()),
        usize::from(cfg.default_window_snap),
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：桌面贴图行为与光晕边框外观
    ctx.draw_section_title(cy, tr!("贴图边框与光晕", "Pin border and glow"));
    cy += (48.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 8;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;

    let pin_style_idx = PIN_CARD_STYLE_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_card_style)
        .unwrap_or(0);
    ctx.segmented_row(
        ry2,
        tr!("边框样式", "Border style"),
        None,
        DropdownId::PinCardStyle,
        &PIN_CARD_STYLE_OPTIONS.map(|(_, l)| l.text()),
        pin_style_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_color_idx = PIN_GLOW_COLOR_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_glow_color)
        .unwrap_or(0);
    ctx.swatch_row(
        ry2,
        tr!("光晕颜色", "Glow color"),
        None,
        DropdownId::PinGlowColor,
        &GLOW_SWATCH_COLORS,
        glow_color_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_thickness_idx = PIN_GLOW_THICKNESS_OPTIONS
        .iter()
        .position(|(v, _)| *v == cfg.pin_glow_thickness)
        .unwrap_or(1);
    ctx.segmented_row(
        ry2,
        tr!("光晕粗细", "Glow width"),
        None,
        DropdownId::PinGlowThickness,
        &PIN_GLOW_THICKNESS_OPTIONS.map(|(_, l)| l.text()),
        glow_thickness_idx,
        true,
    );
    ry2 += pt.row_h;

    let glow_brightness_idx = PIN_GLOW_BRIGHTNESS_OPTIONS
        .iter()
        .position(|(v, _)| *v == cfg.pin_glow_brightness)
        .unwrap_or(2);
    ctx.slider_row(
        ry2,
        tr!("光晕亮度", "Glow brightness"),
        None,
        DropdownId::PinGlowBrightness,
        PIN_GLOW_BRIGHTNESS_OPTIONS.len(),
        glow_brightness_idx,
        &format!("{}%", cfg.pin_glow_brightness),
        true,
    );
    ry2 += pt.row_h;

    let glow_display_idx = PIN_GLOW_DISPLAY_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.pin_glow_display)
        .unwrap_or(0);
    ctx.segmented_row(
        ry2,
        tr!("光晕显示", "Show glow"),
        Some(tr!(
            "悬停时显示：未悬停只留中性灰影",
            "On hover: otherwise only a neutral gray shadow"
        )),
        DropdownId::PinGlowDisplay,
        &PIN_GLOW_DISPLAY_OPTIONS.map(|(_, l)| l.text()),
        glow_display_idx,
        true,
    );
    ry2 += pt.row_h;

    let pin_dbl_label = PIN_DBLCLK_OPTIONS
        .iter()
        .find(|(k, _)| *k == cfg.pin_double_click)
        .map(|(_, l)| l.text())
        .unwrap_or(tr!("关闭贴图", "Close the pin"));
    ctx.dropdown_row(
        ry2,
        tr!("双击贴图操作", "Double-click a pin to"),
        None,
        pin_dbl_label,
        DropdownId::PinDoubleClick,
        true,
    );
    ry2 += pt.row_h;

    ctx.checkbox_row(
        ry2,
        tr!("新建贴图时默认窗口置顶", "Keep new pins on top"),
        None,
        cfg.pin_default_topmost,
        ControlId::CheckPinTopmost,
        true,
    );
    ry2 += pt.row_h;

    ctx.checkbox_row(
        ry2,
        tr!("重启后恢复贴图", "Restore pins after a restart"),
        Some(tr!(
            "退出时还开着的贴图，下次启动时摆回原处",
            "Pins still open when Din exits come back where they were"
        )),
        cfg.restore_pins,
        ControlId::CheckRestorePins,
        false,
    );
    cy + card2_h
}
