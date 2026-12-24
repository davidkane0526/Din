//! 标注页。

use super::super::controls::{draw_mini_checkerboard, InputAccessory, PageCtx};
use super::super::{
    ControlId, DropdownId, HitItem, InputId, ANNO_CORNER_RADIUS_OPTIONS, ANNO_TEXT_SIZE_OPTIONS,
    ANNO_THICKNESS_OPTIONS, WATERMARK_ANGLE_OPTIONS, WATERMARK_OPACITY_OPTIONS,
};
use super::TabView;
use crate::canvas::COLOR_PALETTE;
use crate::config::AnnotationPrefs;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::widgets::fit_width;
use din_core::{tr, PhysicalRect};

pub fn render_annotation_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let anno = &view.config.annotation;
    let ix = ctx.inner_x();

    // 卡片 1：自定义 6 格色板与默认描边参数
    let card1_h = pt.card_pad_y * 2 + pt.row_h * 5;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    let left_w = fit_width(
        (150.0 * s).round() as i32,
        &[tr!("自定义快捷色板", "Quick colors")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: left_w,
        height: pt.row_h,
        text: tr!("自定义快捷色板", "Quick colors").into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    let sw_sz = (24.0 * s).round() as i32;
    let sw_gap = (8.0 * s).round() as i32;
    let sw_y = ry + (pt.row_h - sw_sz) / 2;
    for (i, &col) in anno.palette.iter().enumerate() {
        let sx = ix + left_w + i as i32 * (sw_sz + sw_gap);
        let sw_rc = PhysicalRect::new(sx, sw_y, sw_sz as u32, sw_sz as u32);
        if col.a < 255 {
            draw_mini_checkerboard(ctx.surface, sw_rc, s);
        }
        ctx.surface.fill_rounded_rect(sw_rc, 5.0 * s, col);
        ctx.surface
            .stroke_rounded_rect(sw_rc, 5.0 * s, 1.0, ctx.palette.border);
    }
    let rp_w = button_width(112.0, &[tr!("恢复默认色板", "Reset colors")], s);
    let rp_rc = PhysicalRect::new(
        ctx.content_x + ctx.content_w - pt.card_pad_x - rp_w,
        ry + (pt.row_h - pt.btn_h) / 2,
        rp_w as u32,
        pt.btn_h as u32,
    );
    let palette_is_default = anno.palette == COLOR_PALETTE;
    draw_modern_button_themed(
        ctx.surface,
        rp_rc,
        tr!("恢复默认色板", "Reset colors"),
        ButtonStyle {
            variant: ButtonVariant::Secondary,
            hovered: ctx.hovered == Some(ControlId::ResetPalette),
            disabled: palette_is_default,
        },
        pt,
        &ctx.palette,
        ctx.texts,
    );
    if !palette_is_default {
        ctx.hits.push(HitItem {
            id: ControlId::ResetPalette,
            rect: rp_rc,
        });
    }
    ctx.draw_row_divider(ry, pt.row_h);
    ry += pt.row_h;

    ctx.slider_row(
        ry,
        tr!("线条粗细", "Line width"),
        Some(tr!("默认画笔与图形线宽", "Default for pen and shapes")),
        DropdownId::AnnoThickness,
        ANNO_THICKNESS_OPTIONS.len(),
        ANNO_THICKNESS_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.thickness)
            .unwrap_or(2),
        &format!("{} px", anno.thickness),
        true,
    );
    ry += pt.row_h;

    ctx.slider_row(
        ry,
        tr!("默认文本标注字号", "Default text size"),
        None,
        DropdownId::AnnoTextSize,
        ANNO_TEXT_SIZE_OPTIONS.len(),
        ANNO_TEXT_SIZE_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.text_size)
            .unwrap_or(1),
        &format!("{} px", anno.text_size),
        true,
    );
    ry += pt.row_h;

    ctx.slider_row(
        ry,
        tr!("矩形默认圆角半径", "Default rectangle corner radius"),
        None,
        DropdownId::AnnoCornerRadius,
        ANNO_CORNER_RADIUS_OPTIONS.len(),
        ANNO_CORNER_RADIUS_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.shape_corner_radius)
            .unwrap_or(0),
        &format!("{} px", anno.shape_corner_radius),
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        tr!("文字描边", "Text outline"),
        Some(tr!(
            "新文字默认带描边，提高可读性",
            "New text gets an outline, so it's easier to read"
        )),
        anno.text_outline,
        ControlId::CheckTextOutline,
        false,
    );
    cy += card1_h + (28.0 * s).round() as i32;

    // 卡片 2：斜铺水印默认设置
    ctx.draw_section_title(cy, tr!("平铺水印默认样式", "Tiled watermark defaults"));
    cy += (48.0 * s).round() as i32;

    let card2_h = pt.card_pad_y * 2 + pt.row_h * 4;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry2 = cy + pt.card_pad_y;

    ctx.input_row(
        ry2,
        tr!("默认水印文案", "Watermark text"),
        None,
        &anno.watermark_text,
        tr!(
            "输入默认水印文字（如：仅供内部使用）",
            "Enter default watermark text (e.g. Internal use only)"
        ),
        false,
        InputId::WatermarkText,
        InputAccessory::None,
        true,
    );
    ry2 += pt.row_h;

    ctx.slider_row(
        ry2,
        tr!("水印倾斜角度", "Watermark angle"),
        None,
        DropdownId::WatermarkAngle,
        WATERMARK_ANGLE_OPTIONS.len(),
        WATERMARK_ANGLE_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.watermark_angle)
            .unwrap_or(0),
        &format!("{}°", anno.watermark_angle),
        true,
    );
    ry2 += pt.row_h;

    ctx.slider_row(
        ry2,
        tr!("水印不透明度", "Watermark opacity"),
        None,
        DropdownId::WatermarkOpacity,
        WATERMARK_OPACITY_OPTIONS.len(),
        WATERMARK_OPACITY_OPTIONS
            .iter()
            .position(|(v, _)| *v == anno.watermark_opacity)
            .unwrap_or(1),
        &format!("{}%", anno.watermark_opacity),
        true,
    );
    ry2 += pt.row_h;

    ctx.action_row(
        ry2,
        tr!("恢复标注默认参数", "Reset annotation defaults"),
        None,
        tr!("重置标注偏好", "Reset annotation"),
        124.0,
        ButtonVariant::Secondary,
        *anno == AnnotationPrefs::default(),
        ControlId::ResetAnnotationPrefs,
        false,
    );
    cy + card2_h
}
