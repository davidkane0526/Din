//! 主工具栏与悬停提示。

use super::menu::draw_toolbar_menu_only;
use crate::canvas::{ShapeKind, ToolKind};
use crate::icons::{
    draw_chevron_icon, draw_line_icon, draw_oval_icon, draw_shape_ellipse_icon, draw_toolbar_icon,
    fill_triangle_aa, toolbar_icon_box_px,
};
use crate::session::{CaptureSession, ToolbarAction, ToolbarMenu};
use crate::surface::Surface;
use crate::text::{measure_text_width, TextRun, TextStyle};
use crate::theme::{ov, ToolbarTheme, ACCENT, ACCENT_SOFT};
use crate::widgets::{draw_tooltip_card, measure_tooltip};
use din_core::{tr, PhysicalRect, Rgba};

pub fn draw_toolbar(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let Some((bar_local, hovered_btn)) = draw_toolbar_bar_only(surface, session, mb, scale) else {
        return;
    };
    if draw_toolbar_menu_only(surface, session, mb, scale, texts) {
        return;
    }
    if let Some((action, btn_local)) = hovered_btn {
        draw_toolbar_tooltip_card(
            surface, session, mb, bar_local, action, btn_local, scale, texts,
        );
    }
}

pub fn draw_toolbar_tooltip_only(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    if session.toolbar_menu != ToolbarMenu::None {
        return;
    }
    let Some(action) = session.hovered_action else {
        return;
    };
    let Some(layout) = session.toolbar_layout() else {
        return;
    };
    let bar_global = layout.bar_rect;
    if bar_global.intersect(&mb).is_none() {
        return;
    }
    let bar_local = PhysicalRect::new(
        bar_global.x - mb.x,
        bar_global.y - mb.y,
        bar_global.width,
        bar_global.height,
    );
    let btn_global = layout
        .buttons
        .iter()
        .find(|b| !b.rect.is_empty() && b.action == action)
        .map(|b| b.rect)
        .or_else(|| {
            if action == ToolbarAction::QrCode {
                layout.qr_button
            } else if action == ToolbarAction::ToggleArrowMenu {
                Some(layout.arrow_chevron_rect)
            } else if action == ToolbarAction::ToggleTextMenu {
                Some(layout.text_chevron_rect)
            } else {
                None
            }
        });
    if let Some(bg) = btn_global {
        let btn_local = PhysicalRect::new(bg.x - mb.x, bg.y - mb.y, bg.width, bg.height);
        draw_toolbar_tooltip_card(
            surface, session, mb, bar_local, action, btn_local, scale, texts,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_toolbar_tooltip_card(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    bar_local: PhysicalRect,
    action: ToolbarAction,
    btn_local: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let theme = ToolbarTheme::for_scale(scale);
    let (label, keys) = toolbar_action_tooltip(session, action);
    if !label.is_empty() {
        let (tip_w, tip_h, _, _) = measure_tooltip(label, keys, scale);
        let tip_x = (btn_local.x + btn_local.width as i32 / 2 - tip_w / 2)
            .clamp(8, (mb.width as i32 - tip_w - 8).max(8));
        let tip_gap = theme.tooltip_gap;
        let tip_y = if bar_local.y - tip_gap - tip_h >= 4 {
            bar_local.y - tip_gap - tip_h
        } else {
            (bar_local.bottom() + tip_gap).min((mb.height as i32 - tip_h - 4).max(4))
        };

        let tip_rect = PhysicalRect::new(tip_x, tip_y, tip_w as u32, tip_h as u32);
        draw_tooltip_card(surface, tip_rect, label, keys, scale, true, texts);
    }
}

pub fn draw_toolbar_bar_only(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
) -> Option<(PhysicalRect, Option<(ToolbarAction, PhysicalRect)>)> {
    let layout = session.toolbar_layout()?;
    let bar_global = layout.bar_rect;
    bar_global.intersect(&mb)?;

    let bar_local = PhysicalRect::new(
        bar_global.x - mb.x,
        bar_global.y - mb.y,
        bar_global.width,
        bar_global.height,
    );
    let theme = ToolbarTheme::for_scale(scale);
    let radius = theme.bar_radius;
    let btn_radius = theme.btn_radius;

    surface.draw_material_panel(
        bar_local,
        radius,
        (3.0 * scale).round() as i32,
        ov().bg,
        scale,
    );
    surface.stroke_rounded_rect(bar_local, radius, theme.border_width, ov().border);

    // 左侧 6 点抓手装饰。
    let grip_cx = bar_local.x as f32 + 12.0 * scale;
    let grip_cy = bar_local.y as f32 + bar_local.height as f32 * 0.5;
    draw_toolbar_grip(surface, grip_cx, grip_cy, scale);

    // 工具分组竖向分隔线。
    let div_y = bar_local.y + (9.0 * scale).round() as i32;
    let div_h = (bar_local.height as i32 - (18.0 * scale).round() as i32).max(4);
    for div_gx in layout.dividers {
        surface.fill_rect(div_gx - mb.x, div_y, 1, div_h, ov().border);
    }

    let mut hovered_btn = None;
    for btn in layout
        .buttons
        .into_iter()
        .filter(|btn| !btn.rect.is_empty())
    {
        let local = PhysicalRect::new(
            btn.rect.x - mb.x,
            btn.rect.y - mb.y,
            btn.rect.width,
            btn.rect.height,
        );
        let active = matches!(
            btn.action,
            ToolbarAction::Tool(t) if session.canvas.active_tool == Some(t)
        );
        let disabled = btn.action == ToolbarAction::Undo && !session.canvas.can_undo();
        let hovered = session.hovered_action == Some(btn.action);

        if active {
            surface.fill_rounded_rect(local, btn_radius, ov().active);
        } else if hovered && !disabled {
            surface.fill_rounded_rect(local, btn_radius, ov().hover);
        }
        if hovered {
            hovered_btn = Some((btn.action, local));
        }

        let icon_color = if active {
            ACCENT
        } else if disabled {
            ov().icon_disabled
        } else {
            ov().icon
        };
        let cx = local.x as f32 + local.width as f32 * 0.5;
        let cy = local.y as f32 + local.height as f32 * 0.5;
        if btn.action == ToolbarAction::Tool(ToolKind::Shape) {
            let box_px = toolbar_icon_box_px(theme.icon_scale);
            match session.canvas.shape_kind {
                ShapeKind::Line => draw_line_icon(surface, cx, cy, box_px, icon_color),
                ShapeKind::Circle => {
                    draw_shape_ellipse_icon(surface, cx, cy, theme.icon_scale, icon_color)
                }
                ShapeKind::Ellipse => draw_oval_icon(surface, cx, cy, box_px, icon_color),
                ShapeKind::Rect => {
                    draw_toolbar_icon(surface, btn.action, cx, cy, theme.icon_scale, icon_color)
                }
            }
            let rx = local.right() as f32 - 3.5 * scale;
            let by = local.bottom() as f32 - 3.5 * scale;
            let tri_s = 4.2 * scale;
            let corner_col = if active { ACCENT } else { ov().text_hint };
            fill_triangle_aa(
                surface,
                (rx, by),
                (rx - tri_s, by),
                (rx, by - tri_s),
                0.35 * scale,
                corner_col,
            );
        } else {
            draw_toolbar_icon(surface, btn.action, cx, cy, theme.icon_scale, icon_color);
        }
    }

    // 检测到选区二维码时，在工具栏内动态渲染醒目的二维码图标按钮。
    if let Some(qr_rect) = layout.qr_button {
        let local = PhysicalRect::new(
            qr_rect.x - mb.x,
            qr_rect.y - mb.y,
            qr_rect.width,
            qr_rect.height,
        );
        let is_open = session.toolbar_menu == ToolbarMenu::Qr;
        let hovered = session.hovered_action == Some(ToolbarAction::QrCode);
        let bg = if is_open {
            ov().active
        } else if hovered {
            ACCENT_SOFT
        } else {
            Rgba::new(0x25, 0x89, 0xFF, 0x1A)
        };
        surface.fill_rounded_rect(local, btn_radius, bg);
        if hovered {
            hovered_btn = Some((ToolbarAction::QrCode, local));
        }
        draw_toolbar_icon(
            surface,
            ToolbarAction::QrCode,
            local.x as f32 + local.width as f32 * 0.5,
            local.y as f32 + local.height as f32 * 0.5,
            theme.icon_scale,
            ACCENT,
        );
    }

    // 箭头/折线 与 文本/水印 组合下拉触发小三角按钮（紧贴槽位右侧，风格对齐 PixPin）。
    for (chev_rect, menu_kind, toggle_action) in [
        (
            layout.arrow_chevron_rect,
            ToolbarMenu::ArrowGroup,
            ToolbarAction::ToggleArrowMenu,
        ),
        (
            layout.text_chevron_rect,
            ToolbarMenu::TextGroup,
            ToolbarAction::ToggleTextMenu,
        ),
    ] {
        let chev_local = PhysicalRect::new(
            chev_rect.x - mb.x,
            chev_rect.y - mb.y,
            chev_rect.width,
            chev_rect.height,
        );
        let is_open = session.toolbar_menu == menu_kind;
        let chev_hovered = session.hovered_action == Some(toggle_action);
        if is_open {
            surface.fill_rounded_rect(chev_local, btn_radius, ov().active);
        } else if chev_hovered {
            surface.fill_rounded_rect(chev_local, btn_radius, ov().hover);
            hovered_btn = Some((toggle_action, chev_local));
        }
        draw_chevron_icon(
            surface,
            chev_local.x as f32 + chev_local.width as f32 * 0.5,
            chev_local.y as f32 + chev_local.height as f32 * 0.5,
            scale * 0.92,
            is_open,
            if is_open { ACCENT } else { ov().text_hint },
        );
    }

    Some((bar_local, hovered_btn))
}

pub fn toolbar_action_tooltip(
    session: &CaptureSession,
    action: ToolbarAction,
) -> (&'static str, &'static [&'static str]) {
    if action == ToolbarAction::Tool(ToolKind::Shape) {
        let label = match session.canvas.shape_kind {
            ShapeKind::Line => tr!(
                "图形：直线（再点循环 / 右键选单）",
                "Shape: line (click to cycle / right-click for menu)"
            ),
            ShapeKind::Circle => tr!(
                "图形：圆形（再点循环 / 右键选单）",
                "Shape: circle (click to cycle / right-click for menu)"
            ),
            ShapeKind::Ellipse => tr!(
                "图形：椭圆（再点循环 / 右键选单）",
                "Shape: ellipse (click to cycle / right-click for menu)"
            ),
            ShapeKind::Rect => tr!(
                "图形：矩形（再点循环 / 右键选单）",
                "Shape: rectangle (click to cycle / right-click for menu)"
            ),
        };
        (label, &[])
    } else {
        action.tooltip_parts()
    }
}

pub fn truncate_single_line(text: &str, max_width: f32, style: TextStyle, scale: f32) -> String {
    let single = text.replace(['\r', '\n', '\t'], " ");
    if measure_text_width(&single, style, scale) <= max_width {
        return single;
    }
    let ellipsis = "…";
    let ell_w = measure_text_width(ellipsis, style, scale);
    let budget = (max_width - ell_w).max(0.0);
    let mut out = String::new();
    for ch in single.chars() {
        out.push(ch);
        if measure_text_width(&out, style, scale) > budget {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
}

pub fn draw_toolbar_grip(surface: &mut Surface<'_>, cx: f32, cy: f32, scale: f32) {
    for col in [-1.0f32, 1.0] {
        for row in [-1.0f32, 0.0, 1.0] {
            surface.fill_circle(
                cx + col * 2.2 * scale,
                cy + row * 4.2 * scale,
                1.1 * scale,
                ov().grip,
            );
        }
    }
}
