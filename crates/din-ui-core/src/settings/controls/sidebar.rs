//! 侧边栏与开关控件。

use super::super::{draw_tab_icon, ControlId, HitItem, SettingsTab};
use super::overlay::OverlaySnapshot;
use crate::button_spacing::{icon_gap, PadDensity};
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{UiPalette, ACCENT, ACCENT_HOVER, WHITE};
use din_core::{tr, trf, PhysicalRect, Rgba};

/// 在圆角小色块底部绘制轻量棋盘格（用于展示半透明自定义色板颜色）。
/// 拨动开关：开为强调色轨道 + 右侧白色圆钮，关为描边轨道 + 左侧灰色圆钮。
pub fn draw_toggle_switch(
    surface: &mut Surface<'_>,
    r: PhysicalRect,
    on: bool,
    hovered: bool,
    s: f32,
    p: &UiPalette,
) {
    let h = r.height as f32;
    let radius = h * 0.5;
    let cy = r.y as f32 + radius;
    if on {
        surface.fill_rounded_rect(r, radius, if hovered { ACCENT_HOVER } else { ACCENT });
        let kr = radius - 4.0 * s;
        surface.fill_circle(r.right() as f32 - radius, cy, kr, WHITE);
    } else {
        surface.fill_rounded_rect(r, radius, p.input_bg);
        surface.stroke_rounded_rect(
            r,
            radius,
            (1.2 * s).max(1.0),
            if hovered {
                p.text_muted
            } else {
                p.control_border
            },
        );
        let kr = radius - 5.0 * s;
        surface.fill_circle(r.x as f32 + radius, cy, kr, p.text_muted);
    }
}

/// 左侧边栏：搜索框 + 8 个分页导航（条目间距按 David 要求加大）+ 底部版本/更新状态。
pub fn draw_sidebar(
    snap: &OverlaySnapshot<'_>,
    surface: &mut Surface<'_>,
    texts: &mut Vec<TextRun>,
    hits: &mut Vec<HitItem>,
) {
    let s = snap.scale;
    let p = &snap.palette;
    let sw = snap.sidebar_w;
    // 侧栏底色比内容区略深一层，右侧一条分隔线。
    surface.replace_rect(0, 0, sw, snap.height.max(0), p.sidebar_bg);
    surface.fill_rect(sw - 1, 0, 1, snap.height.max(0), p.border);

    let pad_x = (12.0 * s).round() as i32;
    let mut y = (18.0 * s).round() as i32;

    // 搜索框
    let search_h = (34.0 * s).round() as i32;
    let search_rc = PhysicalRect::new(pad_x, y, (sw - pad_x * 2).max(40) as u32, search_h as u32);
    surface.fill_rounded_rect(search_rc, 9.0 * s, p.input_bg);
    surface.stroke_rounded_rect(
        search_rc,
        9.0 * s,
        1.0,
        if snap.search_focused {
            ACCENT
        } else {
            p.control_border
        },
    );
    // 放大镜图标：圆 + 斜柄。
    let icon_cx = search_rc.x as f32 + 16.0 * s;
    let icon_cy = search_rc.y as f32 + search_h as f32 * 0.5;
    let ring = 5.0 * s;
    surface.fill_circle(icon_cx, icon_cy, ring + 1.4 * s, p.text_hint);
    surface.fill_circle(icon_cx, icon_cy, ring - 0.6 * s, p.input_bg);
    for i in 0..5 {
        let t = i as f32 / 4.0;
        surface.fill_circle(
            icon_cx + (ring + 1.0 * s) * 0.75 + t * 4.0 * s,
            icon_cy + (ring + 1.0 * s) * 0.75 + t * 4.0 * s,
            1.3 * s,
            p.text_hint,
        );
    }
    let searching = !snap.search_query.is_empty();
    let search_text = if searching {
        format!(
            "{}{}",
            snap.search_query,
            if snap.search_focused { "▏" } else { "" }
        )
    } else if snap.search_focused {
        "▏".to_string()
    } else {
        tr!("搜索设置", "Search settings").to_string()
    };
    texts.push(TextRun {
        x: search_rc.x + (30.0 * s).round() as i32,
        y: search_rc.y,
        width: (search_rc.width as i32 - (40.0 * s).round() as i32).max(30),
        height: search_h,
        text: search_text,
        style: TextStyle::UiRegular,
        align: TextAlign::LeftEllipsis,
        color: if searching {
            p.text_primary
        } else {
            p.text_hint
        },
    });
    hits.push(HitItem {
        id: ControlId::SearchBox,
        rect: search_rc,
    });
    y += search_h + (20.0 * s).round() as i32;

    // 分页导航：内边距约 11 DIP、条目间隔约 7 DIP（David 明确要求间距大一点）。
    let item_h = (42.0 * s).round() as i32;
    let item_gap = (7.0 * s).round() as i32;
    let idle = if p.is_dark {
        let (a, b) = (p.text_muted, p.text_primary);
        let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * 0.65).round() as u8;
        Rgba::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), 0xFF)
    } else {
        p.text_muted
    };
    for tab in SettingsTab::ALL {
        let rect = PhysicalRect::new(pad_x, y, (sw - pad_x * 2).max(40) as u32, item_h as u32);
        let active = snap.tab == tab && !searching;
        let hovered = snap.hovered == Some(ControlId::Tab(tab));
        if active {
            let bg = Rgba::new(ACCENT.r, ACCENT.g, ACCENT.b, 0x2E);
            surface.fill_rounded_rect(rect, 9.0 * s, bg);
        } else if hovered {
            surface.fill_rounded_rect(rect, 9.0 * s, p.hover);
        }
        let fg = if active { p.text_primary } else { idle };
        let icon = 16.0 * s;
        let icon_cx = rect.x as f32 + (12.0 * s) + icon * 0.5;
        draw_tab_icon(
            surface,
            tab,
            icon_cx,
            rect.y as f32 + item_h as f32 * 0.5,
            s * 0.92,
            if active { ACCENT } else { idle },
        );
        // 图文间距随字号推导（Comfortable 档 14 字号时 11，与改造前一致）。
        let tx = rect.x
            + (12.0 * s).round() as i32
            + icon.round() as i32
            + icon_gap(TextStyle::UiBody, PadDensity::Comfortable, s);
        texts.push(TextRun {
            x: tx,
            y: rect.y,
            width: (rect.right() - tx - (8.0 * s).round() as i32).max(30),
            height: item_h,
            text: tab.label().into(),
            style: if active {
                TextStyle::UiBodySemibold
            } else {
                TextStyle::UiBody
            },
            align: TextAlign::Left,
            color: fg,
        });
        if tab == SettingsTab::About && snap.has_update_badge {
            let label_w = measure_text_width(tab.label(), TextStyle::UiBody, s).ceil() as i32;
            surface.fill_circle(
                (tx + label_w) as f32 + 9.0 * s,
                rect.y as f32 + item_h as f32 * 0.5,
                3.5 * s,
                Rgba::new(0xEF, 0x44, 0x44, 0xFF),
            );
        }
        hits.push(HitItem {
            id: ControlId::Tab(tab),
            rect,
        });
        y += item_h + item_gap;
    }

    // 底部常驻版本与更新状态，行距大（约 2 倍行高，David 要求）。
    let line_h = (25.0 * s).round() as i32;
    let foot_y = snap.height - line_h * 2 - (14.0 * s).round() as i32;
    surface.fill_rect(
        pad_x,
        foot_y - (12.0 * s).round() as i32,
        (sw - pad_x * 2).max(0),
        1,
        p.divider,
    );
    texts.push(TextRun {
        x: pad_x + (2.0 * s).round() as i32,
        y: foot_y,
        width: (sw - pad_x * 2).max(40),
        height: line_h,
        text: format!("Din v{}", super::super::CURRENT_VERSION),
        style: TextStyle::UiRegular,
        align: TextAlign::Left,
        color: p.text_muted,
    });
    let status = match &snap.update_available {
        Some(latest) => trf!("可更新至 {latest}", "{latest} available"),
        None => tr!("已是最新版本", "Up to date").to_string(),
    };
    texts.push(TextRun {
        x: pad_x + (2.0 * s).round() as i32,
        y: foot_y + line_h,
        width: (sw - pad_x * 2).max(40),
        height: line_h,
        text: status,
        style: TextStyle::UiRegular,
        align: TextAlign::LeftEllipsis,
        color: if snap.update_available.is_some() {
            p.success_text
        } else {
            p.text_hint
        },
    });
}
