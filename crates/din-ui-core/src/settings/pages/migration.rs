//! 配置迁移页。

use super::super::controls::PageCtx;
use super::super::ControlId;
use super::TabView;
use crate::controls::{draw_panel_card_themed, ButtonVariant};
use din_core::{tr, PhysicalRect};

pub fn render_config_migration_tab(
    ctx: &mut PageCtx<'_, '_>,
    view: &TabView<'_>,
    mut cy: i32,
) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    ctx.draw_section_title(cy, tr!("备份", "Backup"));
    cy += (48.0 * s).round() as i32;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 3;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;

    ctx.action_row(
        ry,
        tr!("导出当前配置", "Export current config"),
        None,
        tr!("导出配置", "Export"),
        108.0,
        ButtonVariant::Primary,
        false,
        ControlId::ExportConfig,
        true,
    );
    ry += pt.row_h;

    ctx.checkbox_row(
        ry,
        tr!("导出时包含 AI Key", "Include the AI key when exporting"),
        Some(tr!(
            "Key 会以明文写进文件，不要分享给别人",
            "The key is saved as plain text. Don't share the file."
        )),
        view.export_api_key,
        ControlId::CheckExportApiKey,
        true,
    );
    ry += pt.row_h;

    ctx.action_row(
        ry,
        tr!("导入配置文件", "Import a config file"),
        None,
        tr!("导入配置", "Import"),
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ImportConfig,
        false,
    );
    cy += card_h + (28.0 * s).round() as i32;

    ctx.draw_section_title(cy, tr!("重置", "Reset"));
    cy += (48.0 * s).round() as i32;
    let card2_h = pt.card_pad_y * 2 + pt.row_h;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card2_h as u32),
        pt,
        &ctx.palette,
    );
    ctx.action_row(
        cy + pt.card_pad_y,
        tr!("恢复全部默认设置", "Restore all default settings"),
        Some(if view.confirm_reset {
            tr!(
                "所有设置都会恢复为默认值，再点一次确认",
                "Every setting goes back to its default. Click again to confirm."
            )
        } else {
            tr!(
                "不影响截图历史与已保存图片",
                "Keeps your screenshot history and saved images"
            )
        }),
        if view.confirm_reset {
            tr!("确认恢复", "Confirm")
        } else {
            tr!("恢复默认", "Reset")
        },
        108.0,
        ButtonVariant::Danger,
        false,
        ControlId::ResetDefaults,
        false,
    );
    cy + card2_h
}
