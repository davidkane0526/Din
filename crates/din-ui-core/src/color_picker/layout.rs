//! 面板布局与命中。

use super::{ColorPickerLayout, ColorPickerState, PickerColorFormat, PickerHit};
use din_core::{PhysicalPoint, PhysicalRect};

pub fn panel_dimensions(scale: f32) -> (i32, i32) {
    let s = scale.clamp(1.0, 3.0);
    let w = (292.0 * s).round() as i32;
    let h = (38.0 + 8.0 + 234.0 + 16.0 + 36.0 + 14.0 + 32.0 + 12.0 + 11.0 + 32.0 + 13.0) * s;
    (w, h.round() as i32)
}

impl ColorPickerState {
    /// 拖动标题栏移动面板，并夹紧在虚拟桌面边界内。
    pub fn move_to(&mut self, next_origin: PhysicalPoint, desktop_bounds: PhysicalRect) {
        let (pw, ph) = panel_dimensions(self.scale);
        let nx = next_origin.x.clamp(
            desktop_bounds.x,
            (desktop_bounds.right() - pw).max(desktop_bounds.x),
        );
        let ny = next_origin.y.clamp(
            desktop_bounds.y,
            (desktop_bounds.bottom() - ph).max(desktop_bounds.y),
        );
        self.origin = PhysicalPoint::new(nx, ny);
    }

    /// 计算当前 DPI 缩放下调色板面板及全部子控件的物理像素布局。
    pub fn layout(&self) -> ColorPickerLayout {
        let s = self.scale;
        let (pw, ph) = panel_dimensions(s);
        let px = self.origin.x;
        let py = self.origin.y;
        let pad_x = (12.0 * s).round() as i32;
        let header_h = (38.0 * s).round() as i32;

        let panel_rect = PhysicalRect::new(px, py, pw as u32, ph as u32);
        let header_rect = PhysicalRect::new(px, py, pw as u32, header_h as u32);

        let icon_sz = (20.0 * s).round() as i32;
        let icon_rect = PhysicalRect::new(
            px + pad_x,
            py + (header_h - icon_sz) / 2,
            icon_sz as u32,
            icon_sz as u32,
        );
        let close_sz = (26.0 * s).round() as i32;
        let close_rect = PhysicalRect::new(
            px + pw - pad_x / 2 - close_sz,
            py + (header_h - close_sz) / 2,
            close_sz as u32,
            close_sz as u32,
        );
        let title_x = icon_rect.right() + (8.0 * s).round() as i32;
        let title_rect = PhysicalRect::new(
            title_x,
            py,
            (close_rect.x - title_x - (6.0 * s).round() as i32).max(40) as u32,
            header_h as u32,
        );

        let sv_y = header_rect.bottom() + (8.0 * s).round() as i32;
        let sv_w = pw - pad_x * 2;
        let sv_h = (234.0 * s).round() as i32;
        let sv_rect = PhysicalRect::new(px + pad_x, sv_y, sv_w as u32, sv_h as u32);

        let slider_row_y = sv_rect.bottom() + (16.0 * s).round() as i32;
        let eye_sz = (36.0 * s).round() as i32;
        let eyedropper_rect =
            PhysicalRect::new(px + pad_x, slider_row_y, eye_sz as u32, eye_sz as u32);

        let track_x = eyedropper_rect.right() + (16.0 * s).round() as i32;
        let track_w = (px + pw - pad_x - track_x - (4.0 * s).round() as i32).max(60);
        let track_h = (10.0 * s).round().max(8.0) as i32;
        let hue_track_rect = PhysicalRect::new(
            track_x,
            slider_row_y + (3.0 * s).round() as i32,
            track_w as u32,
            track_h as u32,
        );
        let alpha_track_rect = PhysicalRect::new(
            track_x,
            slider_row_y + eye_sz - track_h - (3.0 * s).round() as i32,
            track_w as u32,
            track_h as u32,
        );

        let input_row_y = eyedropper_rect.bottom() + (14.0 * s).round() as i32;
        let input_h = (32.0 * s).round() as i32;
        let fmt_w = (76.0 * s).round() as i32;
        let format_btn_rect =
            PhysicalRect::new(px + pad_x, input_row_y, fmt_w as u32, input_h as u32);

        let group_x = format_btn_rect.right() + (12.0 * s).round() as i32;
        let group_w = (px + pw - pad_x - group_x).max(110);
        let input_group_rect =
            PhysicalRect::new(group_x, input_row_y, group_w as u32, input_h as u32);
        let alpha_w = (group_w as f32 * 0.36).round().max(52.0 * s) as i32;
        let color_w = (group_w - alpha_w).max(56);
        let input_divider_x = group_x + color_w;
        let color_input_rect =
            PhysicalRect::new(group_x, input_row_y, color_w as u32, input_h as u32);
        let alpha_input_rect = PhysicalRect::new(
            input_divider_x,
            input_row_y,
            (group_x + group_w - input_divider_x).max(32) as u32,
            input_h as u32,
        );

        let menu_item_h = (28.0 * s).round() as i32;
        let menu_pad = (4.0 * s).round() as i32;
        let menu_h = menu_item_h * 3 + menu_pad * 2;
        let menu_y = format_btn_rect.y - menu_h - (4.0 * s).round() as i32;
        let menu_rect = PhysicalRect::new(
            format_btn_rect.x,
            menu_y,
            format_btn_rect.width,
            menu_h as u32,
        );
        let mut format_menu_items = [(PickerColorFormat::Hex, PhysicalRect::default()); 3];
        for (i, &fmt) in PickerColorFormat::ALL.iter().enumerate() {
            format_menu_items[i] = (
                fmt,
                PhysicalRect::new(
                    menu_rect.x + menu_pad,
                    menu_rect.y + menu_pad + i as i32 * menu_item_h,
                    (menu_rect.width as i32 - menu_pad * 2).max(20) as u32,
                    menu_item_h as u32,
                ),
            );
        }

        let bottom_divider_y = input_group_rect.bottom() + (12.0 * s).round() as i32;
        let btn_y = bottom_divider_y + (11.0 * s).round() as i32;
        let btn_h = (32.0 * s).round() as i32;
        let btn_w = (72.0 * s).round() as i32;
        let btn_gap = (8.0 * s).round() as i32;
        let cancel_rect =
            PhysicalRect::new(px + pw - pad_x - btn_w, btn_y, btn_w as u32, btn_h as u32);
        let confirm_rect = PhysicalRect::new(
            cancel_rect.x - btn_gap - btn_w,
            btn_y,
            btn_w as u32,
            btn_h as u32,
        );

        ColorPickerLayout {
            panel_rect,
            header_rect,
            icon_rect,
            title_rect,
            close_rect,
            sv_rect,
            eyedropper_rect,
            hue_track_rect,
            alpha_track_rect,
            format_btn_rect,
            format_menu_rect: self.format_menu_open.then_some(menu_rect),
            format_menu_items,
            input_group_rect,
            color_input_rect,
            alpha_input_rect,
            input_divider_x,
            bottom_divider_y,
            confirm_rect,
            cancel_rect,
        }
    }

    /// 命中检测当前鼠标在调色板上的交互区域。
    pub fn hit_test(&self, pt: PhysicalPoint) -> Option<PickerHit> {
        let l = self.layout();
        if self.format_menu_open {
            for (fmt, r) in l.format_menu_items {
                if r.contains(pt) {
                    return Some(PickerHit::FormatMenuItem(fmt));
                }
            }
            if l.format_menu_rect.is_some_and(|r| r.contains(pt)) {
                return Some(PickerHit::FormatBtn);
            }
        }
        if !l.panel_rect.contains(pt) {
            return None;
        }
        if l.close_rect.contains(pt) {
            return Some(PickerHit::CloseBtn);
        }
        if l.header_rect.contains(pt) {
            return Some(PickerHit::TitleBar);
        }
        if l.sv_rect.contains(pt) {
            return Some(PickerHit::SvBox);
        }
        if l.eyedropper_rect.contains(pt) {
            return Some(PickerHit::EyedropperBtn);
        }
        let pad = (6.0 * self.scale).round() as i32;
        let hue_hit = PhysicalRect::new(
            l.hue_track_rect.x - pad,
            l.hue_track_rect.y - pad,
            l.hue_track_rect.width + (pad * 2) as u32,
            l.hue_track_rect.height + (pad * 2) as u32,
        );
        if hue_hit.contains(pt) {
            return Some(PickerHit::HueTrack);
        }
        let alpha_hit = PhysicalRect::new(
            l.alpha_track_rect.x - pad,
            l.alpha_track_rect.y - pad,
            l.alpha_track_rect.width + (pad * 2) as u32,
            l.alpha_track_rect.height + (pad * 2) as u32,
        );
        if alpha_hit.contains(pt) {
            return Some(PickerHit::AlphaTrack);
        }
        if l.format_btn_rect.contains(pt) {
            return Some(PickerHit::FormatBtn);
        }
        if l.color_input_rect.contains(pt) {
            return Some(PickerHit::ColorInput);
        }
        if l.alpha_input_rect.contains(pt) {
            return Some(PickerHit::AlphaInput);
        }
        if l.confirm_rect.contains(pt) {
            return Some(PickerHit::ConfirmBtn);
        }
        if l.cancel_rect.contains(pt) {
            return Some(PickerHit::CancelBtn);
        }
        Some(PickerHit::PanelBody)
    }
}
