//! 选区尺寸输入框。

use super::super::{push_clamped, shadow_bounds};
use super::region::expand_rect;
use crate::icons::draw_checkmark_icon;
use crate::size_editor::{SizeEditorHit, SizeEditorState};
use crate::surface::Surface;
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ACCENT, ACCENT_SOFT, WHITE};
use din_core::{PhysicalRect, Rgba};

pub fn collect_size_editor_bounds(
    editor: &SizeEditorState,
    mb: PhysicalRect,
    mon_local: PhysicalRect,
    out: &mut Vec<PhysicalRect>,
) {
    let pr = editor.layout().panel_rect;
    let local = PhysicalRect::new(pr.x - mb.x, pr.y - mb.y, pr.width, pr.height);
    push_clamped(
        out,
        shadow_bounds(local, (4.0 * editor.scale).round() as i32),
        mon_local,
    );
}

pub fn draw_size_editor(
    surface: &mut Surface<'_>,
    editor: &SizeEditorState,
    mb: PhysicalRect,
    texts: &mut Vec<TextRun>,
) {
    let layout = editor.layout();
    if layout.panel_rect.intersect(&mb).is_none() {
        return;
    }
    let s = editor.scale;
    let to_local = |r: PhysicalRect| PhysicalRect::new(r.x - mb.x, r.y - mb.y, r.width, r.height);
    let panel = to_local(layout.panel_rect);
    let radius = 9.0 * s;

    surface.draw_material_panel(panel, radius, (4.0 * s).round() as i32, ov().bg, s);
    surface.stroke_rounded_rect(panel, radius, 1.0, ov().border);

    // W × H 中间的乘号
    let times_l = to_local(layout.times_rect);
    texts.push(TextRun {
        x: times_l.x,
        y: times_l.y,
        width: times_l.width as i32,
        height: times_l.height as i32,
        text: "×".into(),
        style: TextStyle::UiRegular,
        align: TextAlign::Center,
        color: Rgba::new(0x94, 0xA3, 0xB8, 0xFF),
    });

    // 宽高组与坐标组之间的细竖分割线
    let div_pad_y = (8.0 * s).round() as i32;
    surface.fill_rect(
        layout.divider_x - mb.x,
        panel.y + div_pad_y,
        1,
        (panel.height as i32 - div_pad_y * 2).max(4),
        ov().border,
    );

    let input_r = 5.5 * s;
    let sel_pad_y = (4.0 * s).round() as i32;
    let caret_pad_y = (5.0 * s).round() as i32;
    let caret_w = (1.5 * s).round().max(1.0) as i32;

    for fl in layout.fields {
        let field = fl.field;
        let box_l = to_local(fl.box_rect);
        let pref_l = to_local(fl.prefix_rect);
        let text_l = to_local(fl.text_rect);
        let focused = editor.focus == field;
        let hovered = editor.hovered == Some(SizeEditorHit::Field(field));

        if focused {
            surface.stroke_rounded_rect(
                expand_rect(box_l, 1),
                input_r + 1.0,
                2.0,
                Rgba::new(0x25, 0x89, 0xFF, 0x36),
            );
            surface.fill_rounded_rect(box_l, input_r, WHITE);
            surface.stroke_rounded_rect(box_l, input_r, 1.5, ACCENT);
        } else {
            let bg = if hovered {
                Rgba::new(0xE8, 0xEE, 0xF5, 0xFF)
            } else {
                Rgba::new(0xF1, 0xF5, 0xF9, 0xFF)
            };
            let border = if hovered {
                Rgba::new(0xCB, 0xD5, 0xE1, 0xFF)
            } else {
                Rgba::new(0xE2, 0xE8, 0xF0, 0xFF)
            };
            surface.fill_rounded_rect(box_l, input_r, bg);
            surface.stroke_rounded_rect(box_l, input_r, 1.0, border);
        }

        // 左侧内嵌字母标签（W / H / X / Y）
        texts.push(TextRun {
            x: pref_l.x,
            y: pref_l.y,
            width: pref_l.width as i32,
            height: pref_l.height as i32,
            text: field.prefix().into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: if focused {
                ACCENT
            } else {
                Rgba::new(0x64, 0x74, 0x8B, 0xFF)
            },
        });

        let raw = editor.field_text(field);
        let tx = text_l.x;
        let ty = text_l.y;
        let tw = text_l.width as i32;
        let th = text_l.height as i32;

        if focused {
            let (sel_start, sel_end) = editor.selection_range();
            if sel_start < sel_end {
                let x0 = tx
                    + measure_text_width(&raw[..sel_start], TextStyle::MonoRegular, s).round()
                        as i32;
                let x1 = tx
                    + measure_text_width(&raw[..sel_end], TextStyle::MonoRegular, s).round() as i32;
                let hl_x0 = (x0 - 1).max(tx - 1);
                let hl_x1 = (x1 + 1).min(text_l.right() + 1);
                let hl_rect = PhysicalRect::new(
                    hl_x0,
                    box_l.y + sel_pad_y,
                    (hl_x1 - hl_x0).max(2) as u32,
                    (box_l.height as i32 - sel_pad_y * 2).max(4) as u32,
                );
                surface.fill_rounded_rect(hl_rect, 3.0 * s, ACCENT);

                if sel_start > 0 {
                    texts.push(TextRun {
                        x: tx,
                        y: ty,
                        width: (x0 - tx + 4).max(4),
                        height: th,
                        text: raw[..sel_start].to_owned(),
                        style: TextStyle::MonoRegular,
                        align: TextAlign::Left,
                        color: ov().icon,
                    });
                }
                texts.push(TextRun {
                    x: x0,
                    y: ty,
                    width: (text_l.right() - x0 + 4).max(4),
                    height: th,
                    text: raw[sel_start..sel_end].to_owned(),
                    style: TextStyle::MonoRegular,
                    align: TextAlign::Left,
                    color: WHITE,
                });
                if sel_end < raw.len() {
                    texts.push(TextRun {
                        x: x1,
                        y: ty,
                        width: (text_l.right() - x1 + 4).max(4),
                        height: th,
                        text: raw[sel_end..].to_owned(),
                        style: TextStyle::MonoRegular,
                        align: TextAlign::Left,
                        color: ov().icon,
                    });
                }
            } else {
                if !raw.is_empty() {
                    texts.push(TextRun {
                        x: tx,
                        y: ty,
                        width: tw,
                        height: th,
                        text: raw.to_owned(),
                        style: TextStyle::MonoRegular,
                        align: TextAlign::Left,
                        color: ov().icon,
                    });
                }
                let caret_x = (tx
                    + measure_text_width(&raw[..sel_start], TextStyle::MonoRegular, s).round()
                        as i32)
                    .min(text_l.right());
                surface.fill_rect(
                    caret_x,
                    box_l.y + caret_pad_y,
                    caret_w,
                    (box_l.height as i32 - caret_pad_y * 2).max(6),
                    ACCENT,
                );
            }
        } else if !raw.is_empty() {
            texts.push(TextRun {
                x: tx,
                y: ty,
                width: tw,
                height: th,
                text: raw.to_owned(),
                style: TextStyle::MonoRegular,
                align: TextAlign::Left,
                color: ov().icon,
            });
        }
    }

    // 右侧紧凑确认 ✓ 按钮
    let confirm_l = to_local(layout.confirm_rect);
    let confirm_hov = editor.hovered == Some(SizeEditorHit::ConfirmBtn);
    let (confirm_bg, confirm_fg) = if confirm_hov {
        (ACCENT, WHITE)
    } else {
        (ACCENT_SOFT, ACCENT)
    };
    surface.fill_rounded_rect(confirm_l, input_r, confirm_bg);
    draw_checkmark_icon(
        surface,
        confirm_l.x as f32 + confirm_l.width as f32 * 0.5,
        confirm_l.y as f32 + confirm_l.height as f32 * 0.5,
        14.0 * s,
        confirm_fg,
    );
}
