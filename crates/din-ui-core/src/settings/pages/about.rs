//! 关于页。

use super::super::controls::PageCtx;
use super::super::{
    update_channel_index, ControlId, DropdownId, HitItem, CURRENT_VERSION, UPDATE_CHANNEL_OPTIONS,
};
use super::TabView;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, draw_progress_button,
    ButtonStyle, ButtonVariant,
};
use crate::icons::draw_app_icon;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::DANGER;
use crate::update::{is_beta_version, UpdateChannel};
use crate::widgets::fit_width;
use din_core::{tr, trf, PhysicalRect};

pub fn render_about_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let ix = ctx.inner_x();
    let right_edge = ctx.content_x + ctx.content_w - pt.card_pad_x;
    let hero_h = pt.card_pad_y * 2 + pt.row_h * 2;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, hero_h as u32),
        pt,
        &ctx.palette,
    );
    let hero_y = cy + pt.card_pad_y;

    // 左侧绘制 Din 应用图标，右侧呈现版本号与更新徽标。
    let icon_sz = (44.0 * s).round() as i32;
    let icon_y = hero_y + (pt.row_h * 2 - icon_sz) / 2;
    draw_app_icon(
        ctx.surface,
        PhysicalRect::new(ix, icon_y, icon_sz as u32, icon_sz as u32),
    );

    let badge_h = (28.0 * s).round() as i32;
    let badge_y = hero_y + (pt.row_h * 2 - badge_h) / 2;
    let mut badge_right = right_edge;
    if let Some(latest) = view.update_available {
        let upd_tag = trf!("可更新至 {latest}", "{latest} available");
        let tw = measure_text_width(&upd_tag, TextStyle::UiCaption, s).ceil() as i32;
        let bw = tw + (20.0 * s).round() as i32;
        let brc = PhysicalRect::new(badge_right - bw, badge_y, bw as u32, badge_h as u32);
        ctx.surface
            .fill_rounded_rect(brc, badge_h as f32 * 0.5, ctx.palette.success_soft);
        ctx.texts.push(TextRun {
            x: brc.x,
            y: brc.y,
            width: bw,
            height: badge_h,
            text: upd_tag,
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: ctx.palette.success_text,
        });
        badge_right = brc.x - (8.0 * s).round() as i32;
    }
    let ver_label = format!("v{CURRENT_VERSION}");
    let ver_tw = measure_text_width(&ver_label, TextStyle::MonoSemibold, s).ceil() as i32;
    let ver_w = ver_tw + (22.0 * s).round() as i32;
    let ver_rc = PhysicalRect::new(badge_right - ver_w, badge_y, ver_w as u32, badge_h as u32);
    ctx.surface
        .fill_rounded_rect(ver_rc, badge_h as f32 * 0.5, ctx.palette.canvas_bg);
    ctx.surface
        .stroke_rounded_rect(ver_rc, badge_h as f32 * 0.5, 1.0, ctx.palette.border);
    ctx.texts.push(TextRun {
        x: ver_rc.x,
        y: ver_rc.y,
        width: ver_w,
        height: badge_h,
        text: ver_label,
        style: TextStyle::MonoSemibold,
        align: TextAlign::Center,
        color: ctx.palette.text_primary,
    });

    let text_x = ix + icon_sz + (14.0 * s).round() as i32;
    let text_w = (ver_rc.x - text_x - (12.0 * s).round() as i32).max(80);
    ctx.texts.push(TextRun {
        x: text_x,
        y: hero_y,
        width: text_w,
        height: pt.row_h,
        text: "Din".into(),
        style: TextStyle::UiTitle,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });
    ctx.texts.push(TextRun {
        x: text_x,
        y: hero_y + pt.row_h,
        width: text_w,
        height: pt.row_h,
        text: tr!(
            "钉住屏幕灵感 · 原生轻量 Windows 截图与贴图工作台",
            "A light, native Windows tool for screenshots and pins"
        )
        .into(),
        style: TextStyle::UiCaption,
        align: TextAlign::LeftEllipsis,
        color: ctx.palette.text_hint,
    });

    let gap = (12.0 * s).round() as i32;
    let card_y = cy + hero_h + gap;
    let card_h = pt.card_pad_y * 2 + pt.row_h * 5;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, card_y, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = card_y + pt.card_pad_y;

    // 2. 自动检查更新开关
    ctx.checkbox_row(
        ry,
        tr!("启动时自动检查更新", "Check for updates at startup"),
        None,
        view.config.auto_check_update,
        ControlId::CheckAutoCheckUpdate,
        true,
    );
    ry += pt.row_h;

    // 更新通道
    let on_beta = is_beta_version(CURRENT_VERSION);
    ctx.segmented_row(
        ry,
        tr!("更新通道", "Update channel"),
        Some(match (view.config.update_channel, on_beta) {
            (UpdateChannel::Stable, true) => tr!(
                "当前是测试版，有版本号更高的正式版时才会更新",
                "You have a beta. It updates once a newer stable version is out."
            ),
            _ => tr!(
                "测试版更早用上新功能，但可能不稳定",
                "Betas get new features earlier but may be less stable"
            ),
        }),
        DropdownId::UpdateChannel,
        &UPDATE_CHANNEL_OPTIONS.map(|(_, l)| l.text()),
        update_channel_index(view.config),
        true,
    );
    ry += pt.row_h;

    // 3. 版本更新（左侧标签 + 中间状态文字 + 右侧按钮，进度在按钮内填充）
    let upd_w = button_width(
        108.0,
        &[tr!("检查更新", "Check now"), tr!("立即更新", "Update now")],
        s,
    );
    let upd_rc = PhysicalRect::new(
        right_edge - upd_w,
        ry + (pt.row_h - pt.btn_h) / 2,
        upd_w as u32,
        pt.btn_h as u32,
    );
    let upd_disabled = view.update_checking || view.update_installing;
    let upd_label = if view.update_installing {
        match view.download_progress {
            Some(p) => match p.fraction() {
                Some(f) => trf!("下载 {}%", "{}% done", (f * 100.0) as u32),
                None => trf!("下载 {} KB", "{} KB", p.received / 1024),
            },
            None => tr!("准备下载", "Preparing").into(),
        }
    } else if view.update_checking {
        tr!("正在检查", "Checking").into()
    } else if view.update_available.is_some() {
        tr!("立即更新", "Update now").into()
    } else {
        tr!("检查更新", "Check now").to_string()
    };
    let lbl_w = fit_width(
        (80.0 * s).round() as i32,
        &[tr!("版本更新", "Updates")],
        TextStyle::UiBody,
        12.0,
        s,
    );
    ctx.texts.push(TextRun {
        x: ix,
        y: ry,
        width: lbl_w,
        height: pt.row_h,
        text: tr!("版本更新", "Updates").into(),
        style: TextStyle::UiBody,
        align: TextAlign::Left,
        color: ctx.palette.text_primary,
    });

    let status_left = ix + lbl_w + (8.0 * s).round() as i32;
    let status_w = (upd_rc.x - status_left - (12.0 * s).round() as i32).max(40);
    if let Some((ok, msg, _)) = view.update_status {
        ctx.texts.push(TextRun {
            x: status_left,
            y: ry,
            width: status_w,
            height: pt.row_h,
            text: msg.clone(),
            style: TextStyle::UiCaption,
            align: TextAlign::LeftEllipsis,
            color: if *ok {
                ctx.palette.success_text
            } else {
                DANGER
            },
        });
    }
    if upd_disabled {
        draw_progress_button(
            ctx.surface,
            upd_rc,
            &upd_label,
            view.update_anim.span(),
            view.update_anim.flowing(),
            pt,
            ctx.texts,
        );
    } else {
        draw_modern_button_themed(
            ctx.surface,
            upd_rc,
            &upd_label,
            ButtonStyle {
                variant: ButtonVariant::Primary,
                hovered: ctx.hovered == Some(ControlId::CheckUpdate),
                disabled: false,
            },
            pt,
            &ctx.palette,
            ctx.texts,
        );
        ctx.hits.push(HitItem {
            id: ControlId::CheckUpdate,
            rect: upd_rc,
        });
    }
    ctx.draw_row_divider(ry, pt.row_h);
    ry += pt.row_h;

    // 项目源码与发布页面
    ctx.action_row(
        ry,
        tr!("项目主页", "Project page"),
        None,
        tr!("访问 GitHub", "Open GitHub"),
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::OpenRepository,
        true,
    );
    ry += pt.row_h;

    // 导出诊断日志（便于反馈与排查问题）
    ctx.action_row(
        ry,
        tr!("诊断与排错", "Diagnostics"),
        Some(tr!(
            "导出诊断日志，便于反馈与排查问题",
            "Export a log to help report and track down problems"
        )),
        tr!("导出日志", "Export log"),
        108.0,
        ButtonVariant::Secondary,
        false,
        ControlId::ExportLog,
        false,
    );

    let footer_y = card_y + card_h + (10.0 * s).round() as i32;
    let footer_h = (22.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ctx.content_x,
        y: footer_y,
        width: ctx.content_w,
        height: footer_h,
        text: tr!(
            "MIT License · 开源维护于 github.com/davidkane0526/Din",
            "MIT License · Open source at github.com/davidkane0526/Din"
        )
        .into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Center,
        color: ctx.palette.text_hint,
    });

    footer_y + footer_h
}
