//! 快捷键页。

use super::super::controls::PageCtx;
use super::super::{ControlId, HitItem, HotkeyTarget};
use super::TabView;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_panel_card_themed, ButtonStyle, ButtonVariant,
};
use crate::text::{TextAlign, TextRun, TextStyle};
use din_core::MAX_EXTRA_CAPTURE_HOTKEYS;
use din_core::{tr, trf, PhysicalRect};

pub fn render_shortcuts_tab(ctx: &mut PageCtx<'_, '_>, view: &TabView<'_>, mut cy: i32) -> i32 {
    let pt = ctx.pt;
    let s = ctx.scale();
    let cfg = view.config;
    let ix = ctx.inner_x();

    // 1. 全局快捷键自定义录制卡片
    ctx.draw_section_title(cy, tr!("全局快捷键", "Global shortcuts"));
    cy += (48.0 * s).round() as i32;

    enum ShortcutRowKind {
        Hotkey {
            target: HotkeyTarget,
            label: String,
            display: String,
            action_id: ControlId,
            action_label: &'static str,
            action_enabled: bool,
        },
        AddExtra,
    }

    let mut hk_rows = Vec::with_capacity(4 + cfg.hotkey_capture_extra.len());
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::Capture,
        label: tr!("全局唤起截图", "Start a capture").into(),
        display: if cfg.hotkey_capture.is_empty() {
            trf!("默认 ({})", "Default ({})", view.active_hotkeys.capture)
        } else {
            view.active_hotkeys.capture.clone()
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Capture),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_capture.is_empty(),
    });
    for (i, spec) in cfg.hotkey_capture_extra.iter().enumerate() {
        let display = match view.active_hotkeys.capture_extra.get(i) {
            Some(Some(bound)) => bound.clone(),
            _ => trf!("{spec} (被占用)", "{spec} (in use)"),
        };
        hk_rows.push(ShortcutRowKind::Hotkey {
            target: HotkeyTarget::CaptureExtra(i),
            label: trf!("附加截图快捷键 {}", "Extra capture shortcut {}", i + 1),
            display,
            action_id: ControlId::RemoveCaptureHotkey(i),
            action_label: tr!("删除", "Delete"),
            action_enabled: true,
        });
    }
    if cfg.hotkey_capture_extra.len() < MAX_EXTRA_CAPTURE_HOTKEYS
        || view.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra)
    {
        hk_rows.push(ShortcutRowKind::AddExtra);
    }
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::QuickCopy,
        label: tr!("一键框选复制到剪贴板", "Select and copy to clipboard").into(),
        display: if cfg.hotkey_quick_copy.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .quick_copy
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .quick_copy
                .clone()
                .unwrap_or_else(|| trf!("{} (被占用)", "{} (in use)", cfg.hotkey_quick_copy))
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::QuickCopy),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_quick_copy.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::Pin,
        label: tr!("剪贴板一键贴图", "Pin the clipboard").into(),
        display: if cfg.hotkey_pin.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .pin
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .pin
                .clone()
                .unwrap_or_else(|| cfg.hotkey_pin.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::Pin),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_pin.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::TogglePins,
        label: tr!("隐藏 / 显示全部贴图", "Hide / show all pins").into(),
        display: if cfg.hotkey_toggle_pins.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .toggle_pins
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .toggle_pins
                .clone()
                .unwrap_or_else(|| cfg.hotkey_toggle_pins.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::TogglePins),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_toggle_pins.is_empty(),
    });
    hk_rows.push(ShortcutRowKind::Hotkey {
        target: HotkeyTarget::ScreenDraw,
        label: tr!("屏幕画笔", "Screen pen").into(),
        display: if cfg.hotkey_screen_draw.is_empty() {
            trf!(
                "默认 ({})",
                "Default ({})",
                view.active_hotkeys
                    .screen_draw
                    .as_deref()
                    .unwrap_or(tr!("未绑定", "Not set"))
            )
        } else {
            view.active_hotkeys
                .screen_draw
                .clone()
                .unwrap_or_else(|| cfg.hotkey_screen_draw.clone())
        },
        action_id: ControlId::ResetHotkey(HotkeyTarget::ScreenDraw),
        action_label: tr!("默认", "Default"),
        action_enabled: !cfg.hotkey_screen_draw.is_empty(),
    });

    let hk_card_h = pt.card_pad_y * 2 + pt.row_h * hk_rows.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, hk_card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut hky = cy + pt.card_pad_y;
    let reset_w = button_width(68.0, &[tr!("默认", "Default"), tr!("删除", "Delete")], s);
    let rec_w = (210.0 * s).round() as i32;
    let gap = (10.0 * s).round() as i32;

    for (idx, row) in hk_rows.iter().enumerate() {
        let reset_rc = PhysicalRect::new(
            ctx.content_x + ctx.content_w - pt.card_pad_x - reset_w,
            hky + (pt.row_h - pt.btn_h) / 2,
            reset_w as u32,
            pt.btn_h as u32,
        );
        let rec_rc = PhysicalRect::new(
            reset_rc.x - gap - rec_w,
            reset_rc.y,
            rec_w as u32,
            pt.btn_h as u32,
        );
        match row {
            ShortcutRowKind::Hotkey {
                target,
                label,
                display,
                action_id,
                action_label,
                action_enabled,
            } => {
                ctx.texts.push(TextRun {
                    x: ix,
                    y: hky,
                    width: (rec_rc.x - ix - gap).max(100),
                    height: pt.row_h,
                    text: label.clone(),
                    style: TextStyle::UiBody,
                    align: TextAlign::Left,
                    color: ctx.palette.text_primary,
                });

                let is_recording = view.recording_hotkey == Some(*target);
                let rec_text = if is_recording {
                    tr!(
                        "请按下新快捷键 (Esc 取消)",
                        "Press a shortcut (Esc to cancel)"
                    )
                } else {
                    display.as_str()
                };
                draw_modern_button_themed(
                    ctx.surface,
                    rec_rc,
                    rec_text,
                    ButtonStyle {
                        variant: if is_recording {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        hovered: ctx.hovered == Some(ControlId::RecordHotkey(*target)),
                        disabled: false,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                ctx.hits.push(HitItem {
                    id: ControlId::RecordHotkey(*target),
                    rect: rec_rc,
                });

                draw_modern_button_themed(
                    ctx.surface,
                    reset_rc,
                    action_label,
                    ButtonStyle {
                        variant: ButtonVariant::Secondary,
                        hovered: ctx.hovered == Some(*action_id),
                        disabled: !*action_enabled,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                if *action_enabled {
                    ctx.hits.push(HitItem {
                        id: *action_id,
                        rect: reset_rc,
                    });
                }
            }
            ShortcutRowKind::AddExtra => {
                ctx.texts.push(TextRun {
                    x: ix,
                    y: hky,
                    width: (rec_rc.x - ix - gap).max(100),
                    height: pt.row_h,
                    text: trf!(
                        "添加自定义截图快捷键（最多 {} 个附加）",
                        "Add your own capture shortcuts (up to {})",
                        MAX_EXTRA_CAPTURE_HOTKEYS
                    ),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Left,
                    color: ctx.palette.text_hint,
                });
                let is_recording = view.recording_hotkey == Some(HotkeyTarget::NewCaptureExtra);
                let add_label = if is_recording {
                    tr!(
                        "请按下新快捷键 (Esc 取消)",
                        "Press a shortcut (Esc to cancel)"
                    )
                } else {
                    tr!("+ 添加截图快捷键", "+ Add capture shortcut")
                };
                let add_rc = PhysicalRect::new(
                    rec_rc.x,
                    rec_rc.y,
                    (reset_rc.right() - rec_rc.x) as u32,
                    pt.btn_h as u32,
                );
                draw_modern_button_themed(
                    ctx.surface,
                    add_rc,
                    add_label,
                    ButtonStyle {
                        variant: if is_recording {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        hovered: ctx.hovered == Some(ControlId::AddCaptureHotkey),
                        disabled: false,
                    },
                    pt,
                    &ctx.palette,
                    ctx.texts,
                );
                ctx.hits.push(HitItem {
                    id: ControlId::AddCaptureHotkey,
                    rect: add_rc,
                });
            }
        }

        if idx + 1 < hk_rows.len() {
            ctx.draw_row_divider(hky, pt.row_h);
        }
        hky += pt.row_h;
    }
    cy += hk_card_h + (6.0 * s).round() as i32;
    ctx.texts.push(TextRun {
        x: ctx.content_x + (4.0 * s).round() as i32,
        y: cy,
        width: ctx.content_w,
        height: (22.0 * s).round() as i32,
        text: tr!("点击按键框录制，支持 F1~F24、PrintScreen、小键盘，可搭配 Ctrl / Alt / Shift", "Click a shortcut to record it. F1–F24, PrintScreen and numpad keys work, with or without Ctrl / Alt / Shift.").into(),
        style: TextStyle::UiCaption,
        align: TextAlign::Left,
        color: ctx.palette.text_muted,
    });
    cy += (22.0 * s).round() as i32 + (12.0 * s).round() as i32;

    // 2. 内置快捷键参考表
    ctx.draw_section_title(
        cy,
        tr!(
            "截图、标注与贴图内置快捷键",
            "Built-in shortcuts for capture, annotation and pins"
        ),
    );
    cy += (48.0 * s).round() as i32;

    let items: [(&str, &str); 14] = [
        (
            "W / A / S / D",
            tr!(
                "逐像素（1px）微调鼠标光标位置，精准对齐与取色",
                "Move the pointer 1 px at a time to align or pick a color"
            ),
        ),
        (
            tr!("鼠标滚轮", "Mouse wheel"),
            tr!(
                "未框选时切换父/子 UI 吸附；标注时调粗细/圆角/不透明度",
                "Before selecting: snap level. Annotating: width, radius or opacity"
            ),
        ),
        (
            "Tab",
            tr!(
                "切换「窗口内 UI 元素」与「仅顶层窗口」吸附模式",
                "Snap to elements inside windows, or to windows only"
            ),
        ),
        (
            tr!("方向键", "Arrow keys"),
            tr!(
                "1px 移动选区（Shift 调大小 / Ctrl 10px 快速步进）",
                "Move the selection 1 px (Shift: resize, Ctrl: 10 px steps)"
            ),
        ),
        (
            "M",
            tr!(
                "开关屏幕像素标尺与全屏十字测距参考线",
                "Show or hide the pixel ruler and crosshair guides"
            ),
        ),
        (
            "Shift+2 / 3",
            tr!(
                "快速切换「折线」（支持连续点选与 45° 吸附）/「箭头」",
                "Polyline (click points, snaps to 45°) / arrow"
            ),
        ),
        (
            "Shift+8 / -",
            tr!(
                "快速切换「文本标注」/「斜铺防截屏水印」工具",
                "Text annotation / tiled watermark"
            ),
        ),
        (
            "Ctrl+Z / Y",
            tr!(
                "撤销或重做矢量标注（点击已选色块可弹出自定义调色板）",
                "Undo or redo (click the selected color to open the palette)"
            ),
        ),
        (
            "R / Shift+R",
            tr!(
                "恢复上次截图选区 / 立即重复复制上次选区",
                "Restore the last selection / copy it again right away"
            ),
        ),
        (
            ", / .",
            tr!(
                "打开截图历史中心查看并复用历史截图",
                "Open screenshot history to view and reuse captures"
            ),
        ),
        (
            "Shift / C",
            tr!(
                "切换 HEX / RGB 色值格式 / 复制色值（记录最近 10 个）",
                "Switch HEX / RGB / copy the color (keeps the last 10)"
            ),
        ),
        (
            "L / G",
            tr!(
                "对选区或悬停区域启动长截图 / 区域 MP4·GIF 录屏",
                "Scrolling capture / MP4 or GIF recording of the area"
            ),
        ),
        (
            "T / E / F2",
            tr!(
                "OCR 识别翻译 / 贴图二次标注 / 将选区贴图到桌面",
                "OCR and translate / annotate a pin / pin the selection"
            ),
        ),
        (
            "Ctrl+S / Enter",
            tr!(
                "保存为 PNG / 复制到剪贴板（Esc 或右键退出）",
                "Save as PNG / copy to clipboard (Esc or right-click exits)"
            ),
        ),
    ];
    let row_h = (42.0 * s).round() as i32;
    let card_h = pt.card_pad_y * 2 + row_h * items.len() as i32;
    draw_panel_card_themed(
        ctx.surface,
        PhysicalRect::new(ctx.content_x, cy, ctx.content_w as u32, card_h as u32),
        pt,
        &ctx.palette,
    );
    let mut ry = cy + pt.card_pad_y;
    let key_w = (146.0 * s).round() as i32;
    let pill_h = (28.0 * s).round() as i32;
    for (idx, &(k, d)) in items.iter().enumerate() {
        let pill = PhysicalRect::new(ix, ry + (row_h - pill_h) / 2, key_w as u32, pill_h as u32);
        ctx.surface
            .fill_rounded_rect(pill, 6.0 * s, ctx.palette.key_bg);
        ctx.texts.push(TextRun {
            x: pill.x,
            y: pill.y,
            width: key_w,
            height: pill_h,
            text: k.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: ctx.palette.text_primary,
        });
        ctx.texts.push(TextRun {
            x: pill.right() + (16.0 * s).round() as i32,
            y: ry,
            width: (ctx.inner_w() - key_w - (16.0 * s).round() as i32).max(100),
            height: row_h,
            text: d.into(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: ctx.palette.text_primary,
        });
        if idx + 1 < items.len() {
            ctx.surface
                .fill_rect(ix, ry + row_h - 1, ctx.inner_w(), 1, ctx.palette.divider);
        }
        ry += row_h;
    }
    cy + card_h
}
