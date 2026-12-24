//! 基础设置行：标签、开关、状态、下拉与操作按钮。

use super::super::{ControlId, DropdownId, HitItem};
use super::sidebar::draw_toggle_switch;
use super::PageCtx;
use crate::controls::{
    button_width, draw_modern_button_themed, draw_modern_dropdown_themed, ButtonStyle,
    ButtonVariant,
};
use crate::text::{measure_text_width, TextAlign, TextRun, TextStyle};
use din_core::{PhysicalRect, Rgba};

impl PageCtx<'_, '_> {
    pub fn draw_row_divider(&mut self, row_y: i32, row_h: i32) {
        self.surface.fill_rect(
            self.inner_x(),
            row_y + row_h - 1,
            self.inner_w(),
            1,
            self.palette.divider,
        );
    }

    /// 分组标题：组上方一行小号次要色文字；标题槽高 48 DIP，
    /// 文字与下方卡片轮廓之间留约 12 DIP 间距（David 反馈原间距太近）。
    pub fn draw_section_title(&mut self, y: i32, title: &str) {
        let s = self.scale();
        self.texts.push(TextRun {
            x: self.content_x + (4.0 * s).round() as i32,
            y: y + (12.0 * s).round() as i32,
            width: self.content_w,
            height: (24.0 * s).round() as i32,
            text: title.into(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Left,
            color: self.palette.text_muted,
        });
    }

    /// 行左侧「标题 + 灰色说明行」：有说明时标题上移、说明小字在下；无说明时标题垂直居中。
    pub fn row_label(&mut self, row_y: i32, width: i32, label: &str, desc: Option<&str>) {
        let s = self.scale();
        let ix = self.inner_x();
        match desc {
            Some(desc) => {
                let title_h = (30.0 * s).round() as i32;
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y + (6.0 * s).round() as i32,
                    width,
                    height: title_h,
                    text: label.into(),
                    style: TextStyle::UiBody,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_primary,
                });
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y + title_h,
                    width,
                    height: self.pt.row_h - title_h,
                    text: desc.into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_muted,
                });
            }
            None => {
                self.texts.push(TextRun {
                    x: ix,
                    y: row_y,
                    width,
                    height: self.pt.row_h,
                    text: label.into(),
                    style: TextStyle::UiBody,
                    align: TextAlign::LeftEllipsis,
                    color: self.palette.text_primary,
                });
            }
        }
    }

    /// 开关行：左侧标题+说明，右侧拨动开关；整行可点。
    #[allow(clippy::too_many_arguments)]
    pub fn checkbox_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        checked: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let iw = self.inner_w();
        let row_rect = PhysicalRect::new(ix, row_y, iw as u32, self.pt.row_h as u32);
        let is_hov = self.hovered == Some(id);
        let sw_w = (42.0 * s).round() as i32;
        let sw_h = (24.0 * s).round() as i32;
        let sw = PhysicalRect::new(
            ix + iw - sw_w,
            row_y + (self.pt.row_h - sw_h) / 2,
            sw_w as u32,
            sw_h as u32,
        );
        draw_toggle_switch(self.surface, sw, checked, is_hov, s, &self.palette);
        self.row_label(
            row_y,
            (iw - sw_w - (16.0 * s).round() as i32).max(80),
            label,
            desc,
        );
        self.hits.push(HitItem { id, rect: row_rect });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 只读状态行：左侧标签，右侧状态点 + 状态文字（与其它行的值右对齐、同字号）。
    pub fn status_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        value: &str,
        ok: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let right = ix + self.inner_w();
        let max_val_w = (self.inner_w() as f32 * 0.62) as i32;
        let tw = (measure_text_width(value, TextStyle::UiBody, s).ceil() as i32).min(max_val_w);
        let tx = right - tw;
        let dot_r = 3.5 * s;
        let dot_cx = tx as f32 - 8.0 * s - dot_r;
        let cy = row_y as f32 + self.pt.row_h as f32 * 0.5;
        let dot_col = if ok {
            Rgba::new(0x22, 0xC5, 0x5E, 0xFF)
        } else {
            Rgba::new(0xF5, 0x9E, 0x0B, 0xFF)
        };
        self.surface.fill_circle(dot_cx, cy, dot_r, dot_col);
        self.row_label(
            row_y,
            (dot_cx as i32 - ix - (12.0 * s).round() as i32).max(60),
            label,
            desc,
        );
        self.texts.push(TextRun {
            x: tx,
            y: row_y,
            width: tw + 2,
            height: self.pt.row_h,
            text: value.into(),
            style: TextStyle::UiBody,
            align: TextAlign::LeftEllipsis,
            color: self.palette.text_muted,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dropdown_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        val_label: &str,
        dd_id: DropdownId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let dd_w = self.pt.dropdown_w.min(self.inner_w() / 2);
        let dd_x = self.content_x + self.content_w - self.pt.card_pad_x - dd_w;
        let dd_rect = PhysicalRect::new(
            dd_x,
            row_y + (self.pt.row_h - self.pt.dropdown_h) / 2,
            dd_w as u32,
            self.pt.dropdown_h as u32,
        );
        self.row_label(
            row_y,
            (dd_x - ix - (12.0 * s).round() as i32).max(80),
            label,
            desc,
        );
        let is_open = self.open_dropdown.is_some_and(|(id, _)| id == dd_id);
        let is_hov = self.hovered == Some(ControlId::Dropdown(dd_id));
        draw_modern_dropdown_themed(
            self.surface,
            dd_rect,
            val_label,
            is_open,
            is_hov,
            self.pt,
            &self.palette,
            self.texts,
        );
        self.hits.push(HitItem {
            id: ControlId::Dropdown(dd_id),
            rect: dd_rect,
        });
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }

    /// 左侧标签 + 右侧单个操作按钮的标准行。
    #[allow(clippy::too_many_arguments)]
    pub fn action_row(
        &mut self,
        row_y: i32,
        label: &str,
        desc: Option<&str>,
        btn_label: &str,
        btn_width_dp: f32,
        variant: ButtonVariant,
        disabled: bool,
        id: ControlId,
        divider_below: bool,
    ) {
        let s = self.scale();
        let ix = self.inner_x();
        let btn_w = button_width(btn_width_dp, &[btn_label], s);
        let btn_x = self.content_x + self.content_w - self.pt.card_pad_x - btn_w;
        let btn_rc = PhysicalRect::new(
            btn_x,
            row_y + (self.pt.row_h - self.pt.btn_h) / 2,
            btn_w as u32,
            self.pt.btn_h as u32,
        );
        self.row_label(
            row_y,
            (btn_x - ix - (12.0 * s).round() as i32).max(80),
            label,
            desc,
        );
        draw_modern_button_themed(
            self.surface,
            btn_rc,
            btn_label,
            ButtonStyle {
                variant,
                hovered: self.hovered == Some(id),
                disabled,
            },
            self.pt,
            &self.palette,
            self.texts,
        );
        if !disabled {
            self.hits.push(HitItem { id, rect: btn_rc });
        }
        if divider_below {
            self.draw_row_divider(row_y, self.pt.row_h);
        }
    }
}
