//! 工具栏下拉菜单。

use super::bar::truncate_single_line;
use crate::button_spacing::{
    cached_ink_bounds, icon_text_offsets, InkBounds, PadDensity, INK_PROBE_COLOR,
};
use crate::canvas::{ShapeKind, ToolKind};
use crate::icons::{
    draw_checkmark_icon, draw_external_link_icon, draw_line_icon, draw_oval_icon,
    draw_shape_ellipse_icon, draw_toolbar_icon, toolbar_icon_box_px,
};
use crate::session::{CaptureSession, ToolbarAction, ToolbarMenu};
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ToolbarTheme, ACCENT, SUCCESS_GREEN, SUCCESS_SOFT};
use din_core::{tr, PhysicalRect};

/// 菜单图文偏移（相对行左边缘）：图标墨迹左边缘落在左右留白处，
/// 文字落在墨迹右边缘 + 图文间距处（Regular 档，13 字号留白 11/间距 8）。
fn menu_icon_offsets(ink: InkBounds, scale: f32) -> (f32, i32) {
    icon_text_offsets(
        ink,
        toolbar_icon_box_px(scale * 1.05),
        TextStyle::UiRegular,
        PadDensity::Regular,
        scale,
    )
}

pub fn draw_toolbar_menu_only(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) -> bool {
    let theme = ToolbarTheme::for_scale(scale);
    // 右键图形按钮打开屏幕画笔风格图形选择卡（不再重叠按钮提示气泡）。
    if let Some(menu) = session.shape_menu_layout() {
        let menu_local = PhysicalRect::new(
            menu.rect.x - mb.x,
            menu.rect.y - mb.y,
            menu.rect.width,
            menu.rect.height,
        );
        let menu_radius = 12.0 * scale;
        surface.draw_material_panel(
            menu_local,
            menu_radius,
            (3.5 * scale).round() as i32,
            ov().bg,
            scale,
        );
        surface.stroke_rounded_rect(menu_local, menu_radius, theme.border_width, ov().border);

        let box_px = toolbar_icon_box_px(scale * 1.05);
        for (kind, label, gr) in menu.items {
            let lr = PhysicalRect::new(gr.x - mb.x, gr.y - mb.y, gr.width, gr.height);
            let is_active = session.canvas.shape_kind == kind;
            let is_hov = session.hovered_action == Some(ToolbarAction::SelectShapeKind(kind));
            if is_active {
                surface.fill_rounded_rect(lr, 8.0 * scale, ov().active);
            } else if is_hov {
                surface.fill_rounded_rect(lr, 8.0 * scale, ov().hover);
            }

            let icon_color = if is_active { ACCENT } else { ov().icon };
            let ink =
                cached_ink_bounds(
                    &format!("shape-menu:{kind:?}"),
                    |sf, cx, cy, box_px| match kind {
                        ShapeKind::Line => draw_line_icon(sf, cx, cy, box_px, INK_PROBE_COLOR),
                        ShapeKind::Circle => draw_shape_ellipse_icon(
                            sf,
                            cx,
                            cy,
                            box_px / toolbar_icon_box_px(1.05) * 1.05,
                            INK_PROBE_COLOR,
                        ),
                        ShapeKind::Ellipse => draw_oval_icon(sf, cx, cy, box_px, INK_PROBE_COLOR),
                        ShapeKind::Rect => draw_toolbar_icon(
                            sf,
                            ToolbarAction::Tool(ToolKind::Shape),
                            cx,
                            cy,
                            box_px / 18.0,
                            INK_PROBE_COLOR,
                        ),
                    },
                );
            let (icon_cx_off, label_off) = menu_icon_offsets(ink, scale);
            let icon_cx = lr.x as f32 + icon_cx_off;
            let icon_cy = lr.y as f32 + lr.height as f32 * 0.5;
            match kind {
                ShapeKind::Line => draw_line_icon(surface, icon_cx, icon_cy, box_px, icon_color),
                ShapeKind::Circle => {
                    draw_shape_ellipse_icon(surface, icon_cx, icon_cy, scale * 1.05, icon_color)
                }
                ShapeKind::Ellipse => draw_oval_icon(surface, icon_cx, icon_cy, box_px, icon_color),
                ShapeKind::Rect => draw_toolbar_icon(
                    surface,
                    ToolbarAction::Tool(ToolKind::Shape),
                    icon_cx,
                    icon_cy,
                    scale * 1.05,
                    icon_color,
                ),
            }

            let label_x = lr.x + label_off;
            let check_w = (22.0 * scale).round() as i32;
            let label_w = (lr.width as i32 - label_off - check_w).max(32);
            texts.push(TextRun {
                x: label_x,
                y: lr.y,
                width: label_w,
                height: lr.height as i32,
                text: label.into(),
                style: TextStyle::UiRegular,
                align: TextAlign::Left,
                color: icon_color,
            });
            if is_active {
                draw_checkmark_icon(
                    surface,
                    lr.right() as f32 - 13.0 * scale,
                    icon_cy,
                    12.0 * scale,
                    ACCENT,
                );
            }
        }
        return true;
    }

    // 打开下拉切换菜单时绘制 PixPin 风格白底圆角选项卡片（不再重叠按钮提示气泡）。
    if let Some(menu) = session.toolbar_menu_layout() {
        let menu_local = PhysicalRect::new(
            menu.rect.x - mb.x,
            menu.rect.y - mb.y,
            menu.rect.width,
            menu.rect.height,
        );
        let menu_radius = 12.0 * scale;
        surface.draw_material_panel(
            menu_local,
            menu_radius,
            (3.5 * scale).round() as i32,
            ov().bg,
            scale,
        );
        surface.stroke_rounded_rect(menu_local, menu_radius, theme.border_width, ov().border);

        let group_tool = match menu.kind {
            ToolbarMenu::ArrowGroup => session.arrow_group_tool,
            ToolbarMenu::TextGroup => session.text_group_tool,
            ToolbarMenu::None | ToolbarMenu::ShapeGroup | ToolbarMenu::Qr => {
                session.arrow_group_tool
            }
        };
        for (kind, label, shortcut, gr) in menu.items {
            let lr = PhysicalRect::new(gr.x - mb.x, gr.y - mb.y, gr.width, gr.height);
            let is_active = session.canvas.active_tool == Some(kind)
                || (session.canvas.active_tool.is_none() && group_tool == kind);
            let is_hov = matches!(
                session.hovered_action,
                Some(ToolbarAction::SelectArrowGroupTool(k) | ToolbarAction::SelectTextGroupTool(k)) if k == kind
            );
            if is_active {
                surface.fill_rounded_rect(lr, 8.0 * scale, ov().active);
            } else if is_hov {
                surface.fill_rounded_rect(lr, 8.0 * scale, ov().hover);
            }

            let icon_color = if is_active { ACCENT } else { ov().icon };
            let ink = cached_ink_bounds(&format!("toolbar-menu:{kind:?}"), |sf, cx, cy, box_px| {
                draw_toolbar_icon(
                    sf,
                    ToolbarAction::Tool(kind),
                    cx,
                    cy,
                    box_px / 18.0,
                    INK_PROBE_COLOR,
                )
            });
            let (icon_cx_off, label_off) = menu_icon_offsets(ink, scale);
            let icon_cx = lr.x as f32 + icon_cx_off;
            let icon_cy = lr.y as f32 + lr.height as f32 * 0.5;
            draw_toolbar_icon(
                surface,
                ToolbarAction::Tool(kind),
                icon_cx,
                icon_cy,
                scale * 1.05,
                icon_color,
            );

            let label_x = lr.x + label_off;
            let shortcut_w = (54.0 * scale).round() as i32;
            let label_w =
                (lr.width as i32 - label_off - shortcut_w - (8.0 * scale).round() as i32).max(32);
            texts.push(TextRun {
                x: label_x,
                y: lr.y,
                width: label_w,
                height: lr.height as i32,
                text: label.into(),
                style: TextStyle::UiRegular,
                align: TextAlign::Left,
                color: icon_color,
            });
            texts.push(TextRun {
                x: lr.right() - shortcut_w - (8.0 * scale).round() as i32,
                y: lr.y,
                width: shortcut_w,
                height: lr.height as i32,
                text: shortcut.into(),
                style: TextStyle::UiCaption,
                align: TextAlign::Center,
                color: ov().text_hint,
            });
        }
        return true;
    }

    // 点击工具栏二维码图标后弹出紧凑白底卡片菜单（内容预览 + 复制链接/内容 + 打开链接）。
    if let Some(qr_menu) = session.qr_menu_layout() {
        if let Some(qr) = session.current_qr() {
            let to_local =
                |r: PhysicalRect| PhysicalRect::new(r.x - mb.x, r.y - mb.y, r.width, r.height);
            let menu_local = to_local(qr_menu.rect);
            let menu_radius = 11.0 * scale;
            surface.draw_material_panel(
                menu_local,
                menu_radius,
                (3.5 * scale).round() as i32,
                ov().bg,
                scale,
            );
            surface.stroke_rounded_rect(menu_local, menu_radius, theme.border_width, ov().border);

            if let (Some(hr), Some(pr), Some(cr), Some(nr)) = (
                qr_menu.header_rect,
                qr_menu.prev_rect,
                qr_menu.count_rect,
                qr_menu.next_rect,
            ) {
                let hl = to_local(hr);
                let pl = to_local(pr);
                let cl = to_local(cr);
                let nl = to_local(nr);
                texts.push(TextRun {
                    x: hl.x + (2.0 * scale).round() as i32,
                    y: hl.y,
                    width: (pl.x - hl.x - 4).max(32),
                    height: hl.height as i32,
                    text: tr!("识别到二维码", "QR code found").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Left,
                    color: ov().text_hint,
                });
                let pager_r = 5.0 * scale;
                if session.hovered_action == Some(ToolbarAction::QrPrev) {
                    surface.fill_rounded_rect(pl, pager_r, ov().hover);
                }
                if session.hovered_action == Some(ToolbarAction::QrNext) {
                    surface.fill_rounded_rect(nl, pager_r, ov().hover);
                }
                texts.push(TextRun {
                    x: pl.x,
                    y: pl.y,
                    width: pl.width as i32,
                    height: pl.height as i32,
                    text: "‹".into(),
                    style: TextStyle::UiSemibold,
                    align: TextAlign::Center,
                    color: ov().icon,
                });
                texts.push(TextRun {
                    x: cl.x,
                    y: cl.y,
                    width: cl.width as i32,
                    height: cl.height as i32,
                    text: format!("{}/{}", session.qr_index + 1, session.qr_results.len()),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: ov().text_secondary,
                });
                texts.push(TextRun {
                    x: nl.x,
                    y: nl.y,
                    width: nl.width as i32,
                    height: nl.height as i32,
                    text: "›".into(),
                    style: TextStyle::UiSemibold,
                    align: TextAlign::Center,
                    color: ov().icon,
                });
            }

            let box_l = to_local(qr_menu.preview_box);
            let txt_l = to_local(qr_menu.preview_text);
            surface.fill_rounded_rect(box_l, 7.0 * scale, ov().surface);
            surface.stroke_rounded_rect(box_l, 7.0 * scale, 1.0, ov().surface_border);
            let preview = truncate_single_line(
                &qr.text,
                (txt_l.width as f32 - 2.0).max(24.0),
                TextStyle::UiCaption,
                scale,
            );
            texts.push(TextRun {
                x: txt_l.x,
                y: txt_l.y,
                width: txt_l.width as i32,
                height: txt_l.height as i32,
                text: preview,
                style: TextStyle::UiCaption,
                align: TextAlign::Left,
                color: ov().text_primary,
            });

            let row_r = 7.0 * scale;
            let icon_off_x = 17.0 * scale;
            let label_off_x = (33.0 * scale).round() as i32;

            // 操作行 1：复制链接 / 复制内容
            let copy_l = to_local(qr_menu.copy_rect);
            let copy_hov = session.hovered_action == Some(ToolbarAction::QrCopy);
            if session.qr_copied {
                surface.fill_rounded_rect(copy_l, row_r, SUCCESS_SOFT);
            } else if copy_hov {
                surface.fill_rounded_rect(copy_l, row_r, ov().hover);
            }
            let copy_icx = copy_l.x as f32 + icon_off_x;
            let copy_icy = copy_l.y as f32 + copy_l.height as f32 * 0.5;
            if session.qr_copied {
                draw_checkmark_icon(surface, copy_icx, copy_icy, 14.0 * scale, SUCCESS_GREEN);
            } else {
                draw_toolbar_icon(
                    surface,
                    ToolbarAction::Copy,
                    copy_icx,
                    copy_icy,
                    scale * 0.96,
                    ov().icon,
                );
            }
            let (copy_text, copy_fg, copy_style) = if session.qr_copied {
                (
                    tr!("已复制", "Copied"),
                    SUCCESS_GREEN,
                    TextStyle::UiSemibold,
                )
            } else if qr.is_url {
                (
                    tr!("复制链接", "Copy link"),
                    ov().icon,
                    TextStyle::UiRegular,
                )
            } else {
                (
                    tr!("复制内容", "Copy content"),
                    ov().icon,
                    TextStyle::UiRegular,
                )
            };
            texts.push(TextRun {
                x: copy_l.x + label_off_x,
                y: copy_l.y,
                width: (copy_l.width as i32 - label_off_x - (8.0 * scale).round() as i32).max(40),
                height: copy_l.height as i32,
                text: copy_text.into(),
                style: copy_style,
                align: TextAlign::Left,
                color: copy_fg,
            });

            // 操作行 2：打开链接（仅安全 http/https 链接显示）
            if let Some(open_r) = qr_menu.open_rect {
                let open_l = to_local(open_r);
                let open_hov = session.hovered_action == Some(ToolbarAction::QrOpenUrl);
                if open_hov {
                    surface.fill_rounded_rect(open_l, row_r, ov().active);
                }
                draw_external_link_icon(
                    surface,
                    open_l.x as f32 + icon_off_x,
                    open_l.y as f32 + open_l.height as f32 * 0.5,
                    16.0 * scale,
                    ACCENT,
                );
                texts.push(TextRun {
                    x: open_l.x + label_off_x,
                    y: open_l.y,
                    width: (open_l.width as i32 - label_off_x - (8.0 * scale).round() as i32)
                        .max(40),
                    height: open_l.height as i32,
                    text: tr!("打开链接", "Open link").into(),
                    style: TextStyle::UiRegular,
                    align: TextAlign::Left,
                    color: ACCENT,
                });
            }
        }
        return true;
    }

    false
}
