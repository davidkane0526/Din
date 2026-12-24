//! 快捷键提示卡。

use super::region::expand_rect;
use crate::session::CaptureSession;
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ToolbarTheme};
use din_core::{tr, PhysicalPoint, PhysicalRect};

/// 计算全局快捷键提示卡的避让位置：默认贴左下角，光标或选区靠近时自动移至左上角（再到右侧）。
pub fn compute_shortcut_guide_rect(
    mon_w: i32,
    mon_h: i32,
    cursor_local: PhysicalPoint,
    avoid_rects: &[PhysicalRect],
    panel_w: i32,
    panel_h: i32,
    scale: f32,
) -> Option<PhysicalRect> {
    let margin = (18.0 * scale).round() as i32;
    if panel_w + margin * 2 > mon_w || panel_h + margin * 2 > mon_h {
        return None;
    }

    let cursor_pad = (28.0 * scale).round() as i32;
    let rect_pad = (10.0 * scale).round() as i32;
    let pw = panel_w as u32;
    let ph = panel_h as u32;

    let candidates = [
        // 1. 默认左下角
        PhysicalRect::new(margin, mon_h - margin - panel_h, pw, ph),
        // 2. 光标/选区靠近左下角时自动上移至左上角
        PhysicalRect::new(margin, margin, pw, ph),
        // 3. 左侧均被遮挡时依次回退至右下角、右上角
        PhysicalRect::new(mon_w - margin - panel_w, mon_h - margin - panel_h, pw, ph),
        PhysicalRect::new(mon_w - margin - panel_w, margin, pw, ph),
    ];

    candidates.into_iter().find(|&cand| {
        let cursor_zone = expand_rect(cand, cursor_pad);
        if cursor_zone.contains(cursor_local) {
            return false;
        }
        let rect_zone = expand_rect(cand, rect_pad);
        avoid_rects.iter().all(|r| rect_zone.intersect(r).is_none())
    })
}

pub struct ShortcutGuideLayout {
    pub panel_rect: PhysicalRect,
    pub rows: [(&'static str, &'static str); 14],
    pub pill_widths: [i32; 14],
    pub pad_x: i32,
    pub pad_y: i32,
    pub row_h: i32,
    pub row_gap: i32,
    pub pill_h: i32,
    pub pill_radius: f32,
    pub col_gap: i32,
    pub key_col_w: i32,
    pub desc_col_w: i32,
    pub header_h: i32,
}

pub fn compute_shortcut_guide_layout(
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    magnifier_rect: Option<PhysicalRect>,
) -> Option<ShortcutGuideLayout> {
    let tab_desc = if session.snap_window_only {
        tr!(
            "切换检测窗口或元素（仅窗口）",
            "Snap to windows or elements (windows only)"
        )
    } else {
        tr!("切换检测窗口或元素", "Snap to windows or elements")
    };
    let rows: [(&'static str, &'static str); 14] = [
        ("W / A / S / D", tr!("移动鼠标光标", "Move the pointer")),
        (
            tr!("鼠标滚轮", "Mouse wheel"),
            tr!(
                "换大小，滚到最小再往里找物体",
                "Larger or smaller, then objects inside"
            ),
        ),
        ("Tab", tab_desc),
        (
            "Q",
            tr!("物体按形状截 / 截成矩形", "Object: its shape / a rectangle"),
        ),
        (", / .", tr!("查看截图历史记录", "View screenshot history")),
        (
            "R / Shift+R",
            tr!("恢复 / 重复上次选区", "Restore / repeat last selection"),
        ),
        ("M", tr!("开关屏幕像素标尺", "Show or hide the pixel ruler")),
        (
            "Shift / C",
            tr!(
                "切换色值格式 / 复制色值",
                "Change color format / copy color"
            ),
        ),
        (
            tr!("方向键", "Arrow keys"),
            tr!(
                "微调选区（Shift 调大小）",
                "Nudge selection (Shift to resize)"
            ),
        ),
        ("Ctrl+A", tr!("全屏选中", "Select the whole screen")),
        (
            "L / G",
            tr!("长截图 / 录制视频", "Scrolling capture / record video"),
        ),
        ("T", tr!("识别翻译区域文字", "Recognize and translate text")),
        ("F2", tr!("贴图", "Pin")),
        (
            tr!("Esc / 右键", "Esc / right-click"),
            tr!("取消选区或退出", "Clear selection or exit"),
        ),
    ];

    // v0.6.3：卡片与工具栏同一套色板与圆角，字号降一级、行距收紧，整体更轻。
    let pad_x = (12.0 * scale).round() as i32;
    let pad_y = (10.0 * scale).round() as i32;
    let row_h = (22.0 * scale).round() as i32;
    let row_gap = (3.0 * scale).round() as i32;
    let pill_h = (19.0 * scale).round() as i32;
    let pill_pad_x = (7.0 * scale).round() as i32;
    let pill_min_w = (22.0 * scale).round() as i32;
    let pill_radius = 5.0 * scale;
    let col_gap = (10.0 * scale).round() as i32;
    let header_h = (26.0 * scale).round() as i32;

    let mut pill_widths = [0i32; 14];
    let mut key_col_w = 0i32;
    let mut desc_col_w = 0i32;
    for (i, &(key, desc)) in rows.iter().enumerate() {
        let kw = (measure_text_width(key, TextStyle::UiCaption, scale).ceil() as i32
            + pill_pad_x * 2)
            .max(pill_min_w);
        let dw = measure_text_width(desc, TextStyle::UiRegular, scale).ceil() as i32
            + (6.0 * scale).round() as i32;
        pill_widths[i] = kw;
        key_col_w = key_col_w.max(kw);
        desc_col_w = desc_col_w.max(dw);
    }

    let panel_w = pad_x * 2 + key_col_w + col_gap + desc_col_w;
    let panel_h =
        pad_y * 2 + header_h + rows.len() as i32 * row_h + (rows.len() as i32 - 1) * row_gap;

    let mut avoid = Vec::with_capacity(3);
    if let Some(sel) = session.selection.and_then(|s| s.intersect(&mb)) {
        avoid.push(PhysicalRect::new(
            sel.x - mb.x,
            sel.y - mb.y,
            sel.width,
            sel.height,
        ));
    }
    if let Some(bar) = session
        .toolbar_layout()
        .and_then(|l| l.bar_rect.intersect(&mb))
    {
        avoid.push(PhysicalRect::new(
            bar.x - mb.x,
            bar.y - mb.y,
            bar.width,
            bar.height,
        ));
    }
    if let Some(mag) = magnifier_rect {
        avoid.push(mag);
    }

    let cursor_local = PhysicalPoint::new(session.cursor.x - mb.x, session.cursor.y - mb.y);
    let panel_rect = compute_shortcut_guide_rect(
        mb.width as i32,
        mb.height as i32,
        cursor_local,
        &avoid,
        panel_w,
        panel_h,
        scale,
    )?;

    Some(ShortcutGuideLayout {
        panel_rect,
        rows,
        pill_widths,
        pad_x,
        pad_y,
        row_h,
        row_gap,
        pill_h,
        pill_radius,
        col_gap,
        key_col_w,
        desc_col_w,
        header_h,
    })
}

pub fn draw_shortcut_guide(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    magnifier_rect: Option<PhysicalRect>,
    texts: &mut Vec<TextRun>,
) {
    if let Some(gl) = compute_shortcut_guide_layout(session, mb, scale, magnifier_rect) {
        draw_shortcut_guide_with_layout(surface, &gl, scale, texts);
    }
}

pub fn draw_shortcut_guide_with_layout(
    surface: &mut Surface<'_>,
    gl: &ShortcutGuideLayout,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let panel_rect = gl.panel_rect;
    let pal = ov();
    let radius = ToolbarTheme::for_scale(scale).bar_radius;

    surface.draw_material_panel(
        panel_rect,
        radius,
        (4.0 * scale).round() as i32,
        pal.bg,
        scale,
    );
    surface.stroke_rounded_rect(panel_rect, radius, 1.0, pal.border);

    // 标题行 + 细分隔线
    let header_y = panel_rect.y + gl.pad_y - (2.0 * scale).round() as i32;
    texts.push(TextRun {
        x: panel_rect.x + gl.pad_x,
        y: header_y,
        width: panel_rect.width as i32 - gl.pad_x * 2,
        height: gl.header_h - (6.0 * scale).round() as i32,
        text: tr!("快捷键", "Shortcuts").into(),
        style: TextStyle::UiSemibold,
        align: TextAlign::Left,
        color: pal.text_primary,
    });
    surface.fill_rect(
        panel_rect.x + gl.pad_x,
        panel_rect.y + gl.pad_y + gl.header_h - (5.0 * scale).round() as i32,
        panel_rect.width as i32 - gl.pad_x * 2,
        1,
        pal.divider,
    );

    let key_col_x = panel_rect.x + gl.pad_x;
    let desc_x = key_col_x + gl.key_col_w + gl.col_gap;
    let mut y = panel_rect.y + gl.pad_y + gl.header_h;

    for (i, &(key, desc)) in gl.rows.iter().enumerate() {
        let kw = gl.pill_widths[i];
        let pill_rect = PhysicalRect::new(
            key_col_x,
            y + (gl.row_h - gl.pill_h) / 2,
            kw as u32,
            gl.pill_h as u32,
        );
        surface.fill_rounded_rect(pill_rect, gl.pill_radius, pal.key_bg);
        surface.stroke_rounded_rect(pill_rect, gl.pill_radius, 1.0, pal.surface_border);

        texts.push(TextRun {
            x: pill_rect.x,
            y: pill_rect.y,
            width: kw,
            height: gl.pill_h,
            text: key.into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: pal.key_text,
        });
        texts.push(TextRun {
            x: desc_x,
            y,
            width: gl.desc_col_w,
            height: gl.row_h,
            text: desc.into(),
            style: TextStyle::UiRegular,
            align: TextAlign::Left,
            color: pal.text_primary,
        });
        y += gl.row_h + gl.row_gap;
    }
}
