//! 需要输入的设置行：路径、文本、分段、滑杆与色块。

use super::super::{ControlId, DropdownId, HitItem, InputId};
use super::{InputAccessory, PageCtx, PathAction, PathKind};
use crate::button_spacing::{text_button_width, PadDensity};
use crate::controls::{
    button_width, draw_modern_button_themed, draw_modern_input_themed, ButtonStyle,
};
use crate::icons::{draw_eye_icon, draw_file_icon, draw_folder_icon};
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ACCENT, WHITE};
use din_core::{PhysicalRect, Rgba};

pub fn draw_mini_checkerboard(surface: &mut Surface<'_>, rect: PhysicalRect, scale: f32) {
    let cell = (4.0 * scale).round().max(3.0) as i32;
    let dark = Rgba::new(0xD4, 0xD8, 0xE2, 0xFF);
    let mut y = rect.y;
    let mut row = 0;
    while y < rect.bottom() {
        let ch = (rect.bottom() - y).min(cell);
        let mut x = rect.x;
        let mut col = 0;
        while x < rect.right() {
            let cw = (rect.right() - x).min(cell);
            let c = if (row + col) % 2 == 0 { WHITE } else { dark };
            surface.fill_rect(x, y, cw, ch, c);
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

impl PageCtx<'_, '_> {
    /// 两行式只读路径预览控件：上排为标签与右侧操作按钮，下排为全宽灰底带图标的只读路径预览槽。
    #[allow(clippy::too_many_arguments)]
    pub fn path_preview_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        kind: PathKind,
        value: &str,
        placeholder: &str,
        actions: &[PathAction],
        divider_below: bool,
    ) -> i32 {
        let s = self.scale();
        let ix = self.inner_x();
        let iw = self.inner_w();
        let top_pad = (8.0 * s).round() as i32;
        let header_h = (32.0 * s).round() as i32;
        let mid_gap = (8.0 * s).round() as i32;
        let well_h = (34.0 * s).round() as i32;
        let total_h = self.path_row_height();

        let btn_gap = (8.0 * s).round() as i32;
        let mut total_btns_w = 0i32;
        for (i, act) in actions.iter().enumerate() {
            if i > 0 {
                total_btns_w += btn_gap;
            }
            total_btns_w += button_width(act.width_dp, &[act.label], s);
        }
        let header_y = row_y + top_pad;
        let btns_start_x = ix + iw - total_btns_w;

        // 路径行高度固定：说明以灰色小字接在标题后，不额外占高。
        let label_text = match desc {
            Some(desc) => format!("{label} · {desc}"),
            None => label.to_string(),
        };
        self.texts.push(TextRun {
            x: ix,
            y: header_y,
            width: (btns_start_x - ix - (12.0 * s).round() as i32).max(80),
            height: header_h,
            text: label_text,
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: self.palette.text_primary,
        });

        let mut bx = btns_start_x;
        for act in actions {
            let bw = button_width(act.width_dp, &[act.label], s);
            let brc = PhysicalRect::new(bx, header_y, bw as u32, header_h as u32);
            draw_modern_button_themed(
                self.surface,
                brc,
                act.label,
                ButtonStyle {
                    variant: act.variant,
                    hovered: self.hovered == Some(act.id),
                    disabled: act.disabled,
                },
                self.pt,
                &self.palette,
                self.texts,
            );
            if !act.disabled {
                self.hits.push(HitItem {
                    id: act.id,
                    rect: brc,
                });
            }
            bx += bw + btn_gap;
        }

        // 下排：不可编辑的柔和浅底路径预览槽 + 左侧文件夹/文档图标
        let well_y = header_y + header_h + mid_gap;
        let well_rc = PhysicalRect::new(ix, well_y, iw as u32, well_h as u32);
        self.surface
            .fill_rounded_rect(well_rc, self.pt.ctrl_radius, self.palette.canvas_bg);
        self.surface
            .stroke_rounded_rect(well_rc, self.pt.ctrl_radius, 1.0, self.palette.border);

        let trimmed = value.trim();
        let is_empty = trimmed.is_empty();
        let icon_color = if is_empty {
            self.palette.icon_disabled
        } else {
            self.palette.text_hint
        };
        let icon_cx = ix as f32 + 18.0 * s;
        let icon_cy = well_y as f32 + well_h as f32 * 0.5;
        match kind {
            PathKind::Folder => draw_folder_icon(self.surface, icon_cx, icon_cy, s, icon_color),
            PathKind::File => draw_file_icon(self.surface, icon_cx, icon_cy, s, icon_color),
        }

        let text_x = ix + (34.0 * s).round() as i32;
        self.texts.push(TextRun {
            x: text_x,
            y: well_y,
            width: (ix + iw - text_x - (12.0 * s).round() as i32).max(60),
            height: well_h,
            text: if is_empty {
                placeholder.to_string()
            } else {
                trimmed.to_string()
            },
            style: if is_empty {
                TextStyle::UiCaption
            } else {
                TextStyle::UiRegular
            },
            align: TextAlign::LeftEllipsis,
            color: if is_empty {
                self.palette.text_hint
            } else {
                self.palette.text_muted
            },
        });

        if divider_below {
            self.draw_row_divider(row_y, total_h);
        }
        total_h
    }

    #[allow(clippy::too_many_arguments)]
    pub fn input_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        value: &str,
        placeholder: &str,
        masked: bool,
        inp_id: InputId,
        accessory: InputAccessory,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let lbl_w = (140.0 * s).round() as i32;
        let (acc_w, gap) = match accessory {
            InputAccessory::None => (0, 0),
            InputAccessory::EyeToggle { .. } => (self.pt.dropdown_h, (8.0 * s).round() as i32),
        };
        let inp_w = (self.inner_w() - lbl_w - acc_w - gap).max(140);
        self.row_label(row_y, lbl_w, label, desc);
        let inp_rc = PhysicalRect::new(
            ix + lbl_w,
            row_y + (self.pt.row_h - self.pt.dropdown_h) / 2,
            inp_w as u32,
            self.pt.dropdown_h as u32,
        );
        let is_foc = self.focused_input == Some(inp_id);
        let is_hov = self.hovered == Some(ControlId::Input(inp_id));
        let display = if value.is_empty() && !is_foc {
            placeholder.to_string()
        } else if masked && !is_foc && !value.is_empty() {
            "•".repeat(value.chars().count().min(20))
        } else {
            value.to_string()
        };
        draw_modern_input_themed(
            self.surface,
            inp_rc,
            &display,
            is_foc,
            is_hov,
            self.pt,
            &self.palette,
            self.texts,
        );
        if value.is_empty() && !is_foc {
            if let Some(last) = self.texts.last_mut() {
                last.color = self.palette.text_hint;
            }
        }
        self.hits.push(HitItem {
            id: ControlId::Input(inp_id),
            rect: inp_rc,
        });

        match accessory {
            InputAccessory::None => {}
            InputAccessory::EyeToggle { visible, id } => {
                let erc = PhysicalRect::new(
                    inp_rc.right() + gap,
                    inp_rc.y,
                    acc_w as u32,
                    self.pt.dropdown_h as u32,
                );
                let is_hov = self.hovered == Some(id);
                let bg = if is_hov {
                    self.palette.hover
                } else {
                    self.palette.input_bg
                };
                let border = if is_hov || visible {
                    ACCENT
                } else {
                    self.palette.control_border
                };
                self.surface.fill_rounded_rect(erc, self.pt.ctrl_radius, bg);
                self.surface
                    .stroke_rounded_rect(erc, self.pt.ctrl_radius, 1.0, border);
                draw_eye_icon(
                    self.surface,
                    erc.x as f32 + erc.width as f32 * 0.5,
                    erc.y as f32 + erc.height as f32 * 0.5,
                    s,
                    visible,
                    if visible || is_hov {
                        ACCENT
                    } else {
                        self.palette.text_primary
                    },
                );
                self.hits.push(HitItem { id, rect: erc });
            }
        }

        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 分段控件行：二选一/三选一直接点选，不再开下拉（设计稿）。
    #[allow(clippy::too_many_arguments)]
    pub fn segmented_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        options: &[&str],
        selected: usize,
        divider_below: bool,
    ) {
        let s = self.scale();
        let pad = (3.0 * s).round() as i32;
        let seg_h = (32.0 * s).round() as i32;
        let gap = (2.0 * s).round() as i32;
        // 按内容定宽：左右留白随字号推导（Comfortable 档 14 字号左右各 14，与改造前一致）。
        let widths: Vec<i32> = options
            .iter()
            .map(|o| text_button_width(&[o], TextStyle::UiBody, PadDensity::Comfortable, s, 0))
            .collect();
        let total_w =
            pad * 2 + widths.iter().sum::<i32>() + gap * (options.len() as i32 - 1).max(0);
        let track_x = self.content_x + self.content_w - self.pt.card_pad_x - total_w;
        let track = PhysicalRect::new(
            track_x,
            row_y + (self.pt.row_h - seg_h) / 2,
            total_w as u32,
            seg_h as u32,
        );
        self.row_label(
            row_y,
            (track_x - self.inner_x() - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        self.surface
            .fill_rounded_rect(track, 10.0 * s, self.palette.input_bg);
        self.surface
            .stroke_rounded_rect(track, 10.0 * s, 1.0, self.palette.control_border);
        let mut x = track_x + pad;
        for (i, (opt, w)) in options.iter().zip(&widths).enumerate() {
            let rc = PhysicalRect::new(x, track.y + pad, *w as u32, (seg_h - pad * 2) as u32);
            let id = ControlId::Segment(dd_id, i);
            if i == selected {
                self.surface
                    .fill_rounded_rect(rc, 7.0 * s, self.palette.card_elevated_bg);
                self.surface
                    .stroke_rounded_rect(rc, 7.0 * s, 1.0, self.palette.border);
            } else if self.hovered == Some(id) {
                self.surface
                    .fill_rounded_rect(rc, 7.0 * s, self.palette.hover);
            }
            self.texts.push(TextRun {
                x: rc.x,
                y: rc.y,
                width: *w,
                height: rc.height as i32,
                text: (*opt).into(),
                style: if i == selected {
                    TextStyle::UiBodySemibold
                } else {
                    TextStyle::UiBody
                },
                align: TextAlign::Center,
                color: if i == selected {
                    self.palette.text_primary
                } else {
                    self.palette.text_muted
                },
            });
            self.hits.push(HitItem { id, rect: rc });
            x += w + gap;
        }
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 滑杆行：数值型设置拖动/点击吸附到离散档位，右侧实时显示当前值。
    #[allow(clippy::too_many_arguments)]
    pub fn slider_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        count: usize,
        selected: usize,
        value_label: &str,
        divider_below: bool,
    ) {
        let s = self.scale();
        // 数值列固定宽度，换档时滑轨不会左右跳；英文的方位名更长，留宽一些。
        let val_w = (if din_core::is_english() { 90.0 } else { 56.0 } * s).round() as i32;
        let track_w = (190.0 * s).round() as i32;
        let right = self.content_x + self.content_w - self.pt.card_pad_x;
        let track_x = right - val_w - track_w;
        let hit_h = (28.0 * s).round() as i32;
        let hit = PhysicalRect::new(
            track_x,
            row_y + (self.pt.row_h - hit_h) / 2,
            track_w as u32,
            hit_h as u32,
        );
        self.row_label(
            row_y,
            (track_x - self.inner_x() - (16.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        let cy = hit.y as f32 + hit_h as f32 * 0.5;
        let frac = if count > 1 {
            selected as f32 / (count - 1) as f32
        } else {
            0.0
        };
        let thumb_x = track_x as f32 + frac * track_w as f32;
        let track_h = (4.0 * s).round().max(3.0) as i32;
        let track_y = (cy - track_h as f32 * 0.5).round() as i32;
        self.surface.fill_rounded_rect(
            PhysicalRect::new(track_x, track_y, track_w as u32, track_h as u32),
            track_h as f32 * 0.5,
            self.palette.input_bg,
        );
        let fill_w = (thumb_x - track_x as f32).round().max(0.0) as i32;
        if fill_w > 0 {
            self.surface.fill_rounded_rect(
                PhysicalRect::new(track_x, track_y, fill_w as u32, track_h as u32),
                track_h as f32 * 0.5,
                ACCENT,
            );
        }
        // 档位刻度点，帮助看出吸附位置。
        if count > 1 && count <= 9 {
            for i in 0..count {
                let tx = track_x as f32 + i as f32 / (count - 1) as f32 * track_w as f32;
                self.surface
                    .fill_circle(tx, cy, 1.6 * s, self.palette.control_border);
            }
        }
        let hovered = self.hovered == Some(ControlId::Slider(dd_id));
        let thumb_r = if hovered { 9.0 * s } else { 8.0 * s };
        self.surface
            .fill_circle(thumb_x, cy, thumb_r + 1.0, self.palette.border);
        self.surface.fill_circle(thumb_x, cy, thumb_r, WHITE);
        self.texts.push(TextRun {
            x: right - val_w,
            y: row_y,
            width: val_w,
            height: self.pt.row_h,
            text: value_label.into(),
            style: TextStyle::UiBody,
            align: TextAlign::Center,
            color: self.palette.text_muted,
        });
        self.hits.push(HitItem {
            id: ControlId::Slider(dd_id),
            rect: hit,
        });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 色板圆点行（光晕颜色）：直接点颜色，选中项白圈描边。
    #[allow(clippy::too_many_arguments)]
    pub fn swatch_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        dd_id: DropdownId,
        colors: &[Rgba],
        selected: usize,
        divider_below: bool,
    ) {
        let s = self.scale();
        let d = (26.0 * s).round() as i32;
        let gap = (9.0 * s).round() as i32;
        let total_w = d * colors.len() as i32 + gap * (colors.len() as i32 - 1).max(0);
        let start_x = self.content_x + self.content_w - self.pt.card_pad_x - total_w;
        self.row_label(
            row_y,
            (start_x - self.inner_x() - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        let cy = row_y as f32 + self.pt.row_h as f32 * 0.5;
        for (i, color) in colors.iter().enumerate() {
            let cx = start_x as f32 + d as f32 * 0.5 + i as f32 * (d + gap) as f32;
            let id = ControlId::Segment(dd_id, i);
            if i == selected {
                self.surface
                    .fill_circle(cx, cy, d as f32 * 0.5 + 2.5 * s, WHITE);
            } else if self.hovered == Some(id) {
                self.surface.fill_circle(
                    cx,
                    cy,
                    d as f32 * 0.5 + 2.0 * s,
                    self.palette.control_border,
                );
            }
            self.surface.fill_circle(cx, cy, d as f32 * 0.5, *color);
            let rc = PhysicalRect::new(
                (cx - d as f32 * 0.5) as i32,
                (cy - d as f32 * 0.5) as i32,
                d as u32,
                d as u32,
            );
            self.hits.push(HitItem { id, rect: rc });
        }
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }
}
