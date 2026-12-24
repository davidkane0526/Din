//! 保存页。

use super::super::controls::{PageCtx, PathAction, PathKind};
use super::super::{ControlId, DropdownId, HitItem, InputId, PathField, SAVE_NAME_FORMAT_OPTIONS};
use super::TabView;
use crate::controls::{draw_modern_input_themed, draw_panel_card_themed, ButtonVariant};
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::widgets::fit_width;
use din_core::{tr, trf, PhysicalRect};

pub fn render_save_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();
    let path_h = ctx.path_row_height();

    let card1_h = pt.card_pad_y * 2 + pt.row_h * 3 + path_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card1_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.checkbox_row(
        ry,
        tr!("自动保存", "Auto-save"),
        Some(tr!(
            "截图复制或贴图时自动保存 PNG 到下方目录",
            "Saves a PNG to the folder below whenever you copy or pin a screenshot"
        )),
        cfg.auto_save,
        ControlId::CheckAutoSave,
        true,
    );
    ry += pt.row_h;

    let save_actions = [
        PathAction {
            label: tr!("更改...", "Change..."),
            id: ControlId::BrowseFolder(PathField::SaveDir),
            variant: ButtonVariant::Secondary,
            disabled: false,
            width_dp: 68.0,
        },
        PathAction {
            label: tr!("打开", "Open"),
            id: ControlId::OpenSaveDir,
            variant: ButtonVariant::Primary,
            disabled: false,
            width_dp: 58.0,
        },
    ];
    ry += ctx.path_preview_row(
        ry,
        tr!("默认保存目录", "Default save folder"),
        None,
        PathKind::Folder,
        &cfg.save_dir,
        tr!("未设置", "Not set"),
        &save_actions,
        true,
    );

    let fmt_idx = SAVE_NAME_FORMAT_OPTIONS
        .iter()
        .position(|(k, _)| *k == cfg.save_name_format)
        .unwrap_or(0);
    ctx.segmented_row(
        ry,
        tr!("文件命名格式", "File name format"),
        None,
        DropdownId::SaveNameFormat,
        &SAVE_NAME_FORMAT_OPTIONS.map(|(_, l)| l.text()),
        fmt_idx,
        true,
    );
    ry += pt.row_h;

    let lbl_w = fit_width(
        (128.0 * s).round() as i32,
        &[tr!("文件名前缀", "File name prefix")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    let gap = (8.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: tr!("文件名前缀", "File name prefix").into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    let prefix_w = (180.0 * s).round() as i32;
    let prefix_rect = PhysicalRect::new(
        ix + lbl_w,
        ry + (pt.row_h - pt.dropdown_h) / 2,
        prefix_w as u32,
        pt.dropdown_h as u32,
    );
    draw_modern_input_themed(
        ctx.surface,
        prefix_rect,
        &cfg.file_prefix,
        ctx.focused_input == Some(InputId::FilePrefix),
        ctx.hovered == Some(ControlId::Input(InputId::FilePrefix)),
        pt,
        &ctx.palette,
        ctx.texts,
    );
    ctx.hits.push(HitItem {
        id: ControlId::Input(InputId::FilePrefix),
        rect: prefix_rect,
    });
    let sample_name = if cfg.save_name_format == "timestamp" {
        format!("{}_1733900000.png", cfg.file_prefix)
    } else {
        format!("{}_2026-12-12_01-32-00.png", cfg.file_prefix)
    };
    ctx.texts.push(TextRun {
        x: prefix_rect.right() + gap,
        y: ry,
        width: (ctx.content_x + ctx.content_w - pt.card_pad_x - prefix_rect.right() - gap).max(80),
        height: pt.row_h,
        text: trf!("示例：{sample_name}", "Example: {sample_name}"),
        style: TextStyle::UiCaption,
        align: TextAlign::LeftEllipsis,
        color: ctx.palette.text_hint,
    });
    cy + card1_h
}
