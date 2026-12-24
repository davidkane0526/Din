//! 工具栏下拉与二维码菜单的布局。

use super::super::{
    CaptureSession, QrMenuLayout, ShapeMenuLayout, StylePopover, ToolbarMenu, ToolbarMenuLayout,
};
use crate::canvas::{ShapeKind, ToolKind};
use crate::text::{measure_text_width, TextStyle};
use crate::widgets::fit_width;
use din_core::{tr, PhysicalPoint, PhysicalRect};

impl CaptureSession {
    /// 箭头/折线 或 文本/水印 组合按钮的 PixPin 风格悬浮下拉切换菜单（默认在工具栏上方弹出，空间不足时下翻）。
    pub fn toolbar_menu_layout(&self) -> Option<ToolbarMenuLayout> {
        if !matches!(
            self.toolbar_menu,
            ToolbarMenu::ArrowGroup | ToolbarMenu::TextGroup
        ) {
            return None;
        }
        let bar = self.toolbar_layout()?;
        let monitor = self.monitor_for(PhysicalPoint::new(bar.bar_rect.x, bar.bar_rect.y))?;
        let mb = monitor.bounds;
        let scale = monitor.scale_factor().clamp(1.0, 3.0);

        let pad = (6.0 * scale).round() as i32;
        let row_h = (30.0 * scale).round() as i32;
        let row_gap = (2.0 * scale).round() as i32;
        // 图标 36 + 快捷键 54 + 右边距 8 之外留给文字。
        let labels = match self.toolbar_menu {
            ToolbarMenu::ArrowGroup => [tr!("箭头", "Arrow"), tr!("折线", "Polyline")],
            _ => [tr!("文本", "Text"), tr!("水印", "Watermark")],
        };
        let item_w = fit_width(
            (158.0 * scale).round() as i32,
            &labels,
            TextStyle::UiRegular,
            102.0,
            scale,
        );
        let menu_w = item_w + pad * 2;
        let menu_h = pad * 2 + row_h * 2 + row_gap;
        let gap_y = (8.0 * scale).round() as i32;

        let anchor_btn = match self.toolbar_menu {
            ToolbarMenu::ArrowGroup => bar.buttons[2].rect,
            ToolbarMenu::TextGroup => bar.buttons[3].rect,
            ToolbarMenu::None | ToolbarMenu::ShapeGroup | ToolbarMenu::Qr => return None,
        };
        let anchor_x = anchor_btn.x - (6.0 * scale).round() as i32;
        let mx = anchor_x.clamp(mb.x + 8, (mb.right() - menu_w - 8).max(mb.x + 8));
        let my = if bar.bar_rect.y - gap_y - menu_h >= mb.y + 8 {
            bar.bar_rect.y - gap_y - menu_h
        } else {
            (bar.bar_rect.bottom() + gap_y).min((mb.bottom() - menu_h - 8).max(mb.y + 8))
        };

        let r0 = PhysicalRect::new(mx + pad, my + pad, item_w as u32, row_h as u32);
        let r1 = PhysicalRect::new(
            mx + pad,
            my + pad + row_h + row_gap,
            item_w as u32,
            row_h as u32,
        );
        let items = match self.toolbar_menu {
            ToolbarMenu::ArrowGroup => [
                (ToolKind::Arrow, tr!("箭头", "Arrow"), "Shift+3", r0),
                (ToolKind::Polyline, tr!("折线", "Polyline"), "Shift+2", r1),
            ],
            ToolbarMenu::TextGroup => [
                (ToolKind::Text, tr!("文本", "Text"), "Shift+8", r0),
                (ToolKind::Watermark, tr!("水印", "Watermark"), "Shift+-", r1),
            ],
            ToolbarMenu::None | ToolbarMenu::ShapeGroup | ToolbarMenu::Qr => return None,
        };
        Some(ToolbarMenuLayout {
            kind: self.toolbar_menu,
            rect: PhysicalRect::new(mx, my, menu_w as u32, menu_h as u32),
            items,
        })
    }

    /// 图形按钮右键弹出的屏幕画笔风格紧凑选择卡片（直线 / 圆形 / 椭圆 / 矩形）。
    pub fn shape_menu_layout(&self) -> Option<ShapeMenuLayout> {
        if self.toolbar_menu != ToolbarMenu::ShapeGroup {
            return None;
        }
        let bar = self.toolbar_layout()?;
        let monitor = self.monitor_for(PhysicalPoint::new(bar.bar_rect.x, bar.bar_rect.y))?;
        let mb = monitor.bounds;
        let scale = monitor.scale_factor().clamp(1.0, 3.0);

        let pad = (6.0 * scale).round() as i32;
        let row_h = (30.0 * scale).round() as i32;
        let row_gap = (2.0 * scale).round() as i32;
        let item_w = fit_width(
            (128.0 * scale).round() as i32,
            &ShapeKind::ALL.map(ShapeKind::label),
            TextStyle::UiRegular,
            62.0,
            scale,
        );
        let menu_w = item_w + pad * 2;
        let menu_h = pad * 2 + row_h * 4 + row_gap * 3;
        let gap_y = (8.0 * scale).round() as i32;

        let anchor_btn = bar.buttons[0].rect;
        let anchor_x = anchor_btn.x - (6.0 * scale).round() as i32;
        let mx = anchor_x.clamp(mb.x + 8, (mb.right() - menu_w - 8).max(mb.x + 8));
        let my = if bar.bar_rect.y - gap_y - menu_h >= mb.y + 8 {
            bar.bar_rect.y - gap_y - menu_h
        } else {
            (bar.bar_rect.bottom() + gap_y).min((mb.bottom() - menu_h - 8).max(mb.y + 8))
        };

        let items = std::array::from_fn(|idx| {
            let kind = ShapeKind::ALL[idx];
            let r = PhysicalRect::new(
                mx + pad,
                my + pad + idx as i32 * (row_h + row_gap),
                item_w as u32,
                row_h as u32,
            );
            (kind, kind.label(), r)
        });
        Some(ShapeMenuLayout {
            rect: PhysicalRect::new(mx, my, menu_w as u32, menu_h as u32),
            items,
        })
    }

    /// 工具栏二维码图标点击后弹出的紧凑悬浮卡片布局（默认在工具栏上方弹出，空间不足时下翻）。
    pub fn qr_menu_layout(&self) -> Option<QrMenuLayout> {
        if self.toolbar_menu != ToolbarMenu::Qr {
            return None;
        }
        let qr = self.current_qr()?;
        let bar = self.toolbar_layout()?;
        let qr_btn = bar.qr_button?;
        let monitor = self.monitor_for(PhysicalPoint::new(bar.bar_rect.x, bar.bar_rect.y))?;
        let mb = monitor.bounds;
        let scale = monitor.scale_factor().clamp(1.0, 3.0);

        let pad = (8.0 * scale).round() as i32;
        let gap = (6.0 * scale).round() as i32;
        let row_h = (28.0 * scale).round() as i32;
        let row_gap = (2.0 * scale).round() as i32;
        let preview_h = (30.0 * scale).round() as i32;
        let preview_pad_x = (8.0 * scale).round() as i32;
        let multi = self.qr_results.len() > 1;
        let hdr_h = if multi {
            (22.0 * scale).round() as i32
        } else {
            0
        };
        let can_open = qr.is_url && din_core::is_safe_http_url(&qr.text);

        let sanitized = qr.text.replace(['\r', '\n', '\t'], " ");
        let raw_text_w =
            measure_text_width(&sanitized, TextStyle::UiCaption, scale).ceil() as i32 + 6;
        let min_w = (208.0 * scale).round() as i32;
        let max_w = ((288.0 * scale).round() as i32).min((mb.width as i32 - 16).max(180));
        let menu_w = (raw_text_w + pad * 2 + preview_pad_x * 2).clamp(min_w.min(max_w), max_w);
        let inner_w = (menu_w - pad * 2).max(120);

        let mut menu_h = pad * 2 + preview_h + gap + row_h;
        if multi {
            menu_h += hdr_h + (4.0 * scale).round() as i32;
        }
        if can_open {
            menu_h += row_gap + row_h;
        }

        let gap_y = (8.0 * scale).round() as i32;
        let anchor_cx = qr_btn.x + qr_btn.width as i32 / 2;
        let mx = (anchor_cx - menu_w / 2).clamp(mb.x + 8, (mb.right() - menu_w - 8).max(mb.x + 8));
        let my = if bar.bar_rect.y - gap_y - menu_h >= mb.y + 8 {
            bar.bar_rect.y - gap_y - menu_h
        } else {
            (bar.bar_rect.bottom() + gap_y).min((mb.bottom() - menu_h - 8).max(mb.y + 8))
        };

        let mut y = my + pad;
        let (header_rect, prev_rect, count_rect, next_rect) = if multi {
            let hr = PhysicalRect::new(mx + pad, y, inner_w as u32, hdr_h as u32);
            let pbtn_w = (20.0 * scale).round() as i32;
            let cnt_txt = format!("{}/{}", self.qr_index + 1, self.qr_results.len());
            let cnt_w = (measure_text_width(&cnt_txt, TextStyle::UiCaption, scale).ceil() as i32
                + (6.0 * scale).round() as i32)
                .max((26.0 * scale).round() as i32);
            let nr = PhysicalRect::new(hr.right() - pbtn_w, y, pbtn_w as u32, hdr_h as u32);
            let cr = PhysicalRect::new(nr.x - cnt_w, y, cnt_w as u32, hdr_h as u32);
            let pr = PhysicalRect::new(cr.x - pbtn_w, y, pbtn_w as u32, hdr_h as u32);
            y += hdr_h + (4.0 * scale).round() as i32;
            (Some(hr), Some(pr), Some(cr), Some(nr))
        } else {
            (None, None, None, None)
        };

        let preview_box = PhysicalRect::new(mx + pad, y, inner_w as u32, preview_h as u32);
        let preview_text = PhysicalRect::new(
            preview_box.x + preview_pad_x,
            preview_box.y,
            (inner_w - preview_pad_x * 2).max(32) as u32,
            preview_h as u32,
        );
        y += preview_h + gap;

        let copy_rect = PhysicalRect::new(mx + pad, y, inner_w as u32, row_h as u32);
        y += row_h + row_gap;
        let open_rect =
            can_open.then(|| PhysicalRect::new(mx + pad, y, inner_w as u32, row_h as u32));

        Some(QrMenuLayout {
            rect: PhysicalRect::new(mx, my, menu_w as u32, menu_h as u32),
            header_rect,
            prev_rect,
            count_rect,
            next_rect,
            preview_box,
            preview_text,
            copy_rect,
            open_rect,
        })
    }

    /// 判断光标是否位于任意已展开的工具栏悬浮菜单内部（用于阻断穿透到画布拖拽）。
    pub fn point_in_toolbar_menu(&self, pt: PhysicalPoint) -> bool {
        self.toolbar_menu_layout()
            .is_some_and(|m| m.rect.contains(pt))
            || self.qr_menu_layout().is_some_and(|m| m.rect.contains(pt))
    }

    /// 切换箭头/折线工具组中的子工具并立即激活（供下拉菜单及 Shift+2 / Shift+3 快捷键调用）。
    pub fn select_arrow_group_tool(&mut self, tool: ToolKind) {
        if !matches!(tool, ToolKind::Arrow | ToolKind::Polyline) {
            return;
        }
        self.arrow_group_tool = tool;
        self.toolbar_menu = ToolbarMenu::None;
        self.style_popover = StylePopover::None;
        self.canvas.select_tool(tool);
    }

    /// 切换文本/水印工具组中的子工具并立即激活（供下拉菜单及 Shift+8 / Shift+- 快捷键调用）。
    pub fn select_text_group_tool(&mut self, tool: ToolKind) {
        if !matches!(tool, ToolKind::Text | ToolKind::Watermark) {
            return;
        }
        self.text_group_tool = tool;
        self.toolbar_menu = ToolbarMenu::None;
        self.style_popover = StylePopover::None;
        self.canvas.select_tool(tool);
    }
}
