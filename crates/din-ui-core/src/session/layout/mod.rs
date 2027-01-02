//! 截图工具栏、二级样式条与悬浮弹层的动态布局与命中交互引擎。
//!
//! 根据当前选区所在显示器的 DPI 缩放系数与桌面边界，自动计算：
//! - 主图标工具栏及其「箭头/折线」「文本/水印」组合下拉菜单位置（触底/触顶自动翻转）；
//! - 各标注工具专属的二级样式条与滑块/下拉弹层布局；
//! - 悬浮自动展开滑块、过渡安全区判定与滑块拖拽数值同步。

mod menus;
mod popup;
mod style_bar;
mod trigger;

use super::{CaptureSession, DragMode, ToolbarAction, ToolbarButton, ToolbarLayout, ToolbarMenu};
use crate::button_spacing::{button_height, text_button_width, PadDensity};
use crate::text::TextStyle;
use crate::theme::ToolbarTheme;
use din_core::{PhysicalPoint, PhysicalRect};

/// 计算选区左上角「宽 × 高」胶囊在单块显示器局部坐标系下的精确位置，供渲染与点击命中检测共享。
pub fn compute_region_pill_local_rect(
    sel: PhysicalRect,
    mb: PhysicalRect,
    scale: f32,
    label: &str,
) -> Option<PhysicalRect> {
    let lx = sel.x - mb.x;
    let ly = sel.y - mb.y;
    let lw = sel.width as i32;
    let lh = sel.height as i32;
    if lx + lw <= 0 || lx >= mb.width as i32 || ly + lh <= 0 || ly >= mb.height as i32 {
        return None;
    }
    // 尺寸胶囊按内容定宽、高由固有空白推导（Regular/Compact 档）。
    let pill_w = text_button_width(
        &[label],
        TextStyle::UiSemibold,
        PadDensity::Regular,
        scale,
        0,
    );
    let pill_h = button_height(TextStyle::UiSemibold, PadDensity::Compact, scale);
    let gap = (10.0 * scale).round() as i32;
    let pill_x = lx.clamp(8, (mb.width as i32 - pill_w - 8).max(8));
    let pill_y = if ly - pill_h - gap >= 8 {
        ly - pill_h - gap
    } else {
        ly + gap
    };
    Some(PhysicalRect::new(
        pill_x,
        pill_y,
        pill_w as u32,
        pill_h as u32,
    ))
}

impl CaptureSession {
    /// 选区完成后在选区下方生成主白色图标工具栏，触底时自动上翻；箭头/文本槽位附带 PixPin 风格下拉切换。
    pub fn toolbar_layout(&self) -> Option<ToolbarLayout> {
        if self.quick_copy_mode {
            return None;
        }
        if !matches!(
            self.drag,
            DragMode::Idle
                | DragMode::Drawing { .. }
                | DragMode::MovingShape { .. }
                | DragMode::ResizingShape { .. }
                | DragMode::MovingMosaicRect { .. }
                | DragMode::ResizingMosaicRect { .. }
                | DragMode::MovingArrow { .. }
                | DragMode::MovingArrowEndpoint { .. }
                | DragMode::BendingArrow
                | DragMode::MovingPolylineVertex { .. }
                | DragMode::BendingPolylineSegment { .. }
                | DragMode::MovingPolyline { .. }
                | DragMode::MovingWatermark { .. }
                | DragMode::AdjustingCornerRadius
                | DragMode::Sliding(_)
                | DragMode::MovingColorPicker { .. }
                | DragMode::ColorPickerSv
                | DragMode::ColorPickerHue
                | DragMode::ColorPickerAlpha
        ) {
            return None;
        }
        // 只留物体时选区缩小了，工具栏还在原处，免得按一下就跑开。
        let sel = self.kept_area().or(self.selection)?;
        let anchor = PhysicalPoint::new(sel.right() - 1, sel.bottom() - 1);
        let monitor = self.monitor_for(anchor)?;
        let mb = monitor.bounds;
        let m = ToolbarTheme::for_scale(monitor.scale_factor());
        let div_w = m.divider_w;
        let chevron_w = (16.0 * m.scale).round() as i32;
        let editing_pin = self.pin_image_bounds.is_some();
        let has_qr = !self.qr_results.is_empty();
        let base_count = if editing_pin {
            13
        } else {
            ToolbarAction::ALL.len() as i32
        };
        let count = base_count + i32::from(has_qr);
        let bar_w = m.pad_x * 2
            + m.grip_w
            + m.btn_size * count
            + chevron_w * 2
            + m.gap * (count - 1)
            + div_w * 2;
        let bar_h = m.bar_h;
        let margin = m.margin;

        let bar_x = (sel.right() - bar_w).clamp(mb.x + 8, (mb.right() - bar_w - 8).max(mb.x + 8));
        let bar_y = if sel.bottom() + margin + bar_h + 8 <= mb.bottom() {
            sel.bottom() + margin
        } else if sel.y - margin - bar_h >= mb.y + 8 {
            sel.y - margin - bar_h
        } else {
            (sel.bottom() - margin - bar_h).max(mb.y + 8)
        };

        let bar_rect = PhysicalRect::new(bar_x, bar_y, bar_w as u32, bar_h as u32);
        let mut buttons = [ToolbarButton {
            action: ToolbarAction::Pin,
            rect: PhysicalRect::default(),
        }; 15];
        let mut qr_button = None;
        let mut dividers = [0i32; 2];
        let mut arrow_chevron_rect = PhysicalRect::default();
        let mut text_chevron_rect = PhysicalRect::default();

        let mut cx = bar_x + m.pad_x + m.grip_w;
        let by = bar_y + m.pad_y;
        for (i, &raw_action) in ToolbarAction::ALL.iter().enumerate() {
            if i == 7 {
                dividers[0] = cx + div_w / 2;
                cx += div_w;
            } else if i == 8 {
                dividers[1] = cx + div_w / 2;
                cx += div_w;
            }
            if editing_pin
                && matches!(
                    raw_action,
                    ToolbarAction::LongScreenshot | ToolbarAction::RecordScreen
                )
            {
                continue;
            }
            let action = if i == 2 {
                ToolbarAction::Tool(self.arrow_group_tool)
            } else if i == 3 {
                ToolbarAction::Tool(self.text_group_tool)
            } else {
                raw_action
            };
            buttons[i] = ToolbarButton {
                action,
                rect: PhysicalRect::new(cx, by, m.btn_size as u32, m.btn_size as u32),
            };
            cx += m.btn_size;
            if i == 2 {
                arrow_chevron_rect = PhysicalRect::new(cx, by, chevron_w as u32, m.btn_size as u32);
                cx += chevron_w;
            } else if i == 3 {
                text_chevron_rect = PhysicalRect::new(cx, by, chevron_w as u32, m.btn_size as u32);
                cx += chevron_w;
            }
            cx += m.gap;
            if raw_action == ToolbarAction::Translate && has_qr {
                qr_button = Some(PhysicalRect::new(
                    cx,
                    by,
                    m.btn_size as u32,
                    m.btn_size as u32,
                ));
                cx += m.btn_size + m.gap;
            }
        }

        Some(ToolbarLayout {
            bar_rect,
            buttons,
            qr_button,
            arrow_chevron_rect,
            text_chevron_rect,
            dividers,
        })
    }

    pub fn hit_toolbar(&self, pt: PhysicalPoint) -> Option<ToolbarAction> {
        if let Some(menu) = self.shape_menu_layout() {
            if let Some(&(kind, _, _)) = menu.items.iter().find(|(_, _, r)| r.contains(pt)) {
                return Some(ToolbarAction::SelectShapeKind(kind));
            }
        }
        if let Some(menu) = self.toolbar_menu_layout() {
            if let Some(&(kind, _, _, _)) = menu.items.iter().find(|(_, _, _, r)| r.contains(pt)) {
                return Some(match menu.kind {
                    ToolbarMenu::ArrowGroup => ToolbarAction::SelectArrowGroupTool(kind),
                    ToolbarMenu::TextGroup => ToolbarAction::SelectTextGroupTool(kind),
                    ToolbarMenu::None | ToolbarMenu::ShapeGroup | ToolbarMenu::Qr => return None,
                });
            }
        }
        if let Some(qr_menu) = self.qr_menu_layout() {
            if qr_menu.open_rect.is_some_and(|r| r.contains(pt)) {
                return Some(ToolbarAction::QrOpenUrl);
            }
            if qr_menu.copy_rect.contains(pt) {
                return Some(ToolbarAction::QrCopy);
            }
            if qr_menu.prev_rect.is_some_and(|r| r.contains(pt)) {
                return Some(ToolbarAction::QrPrev);
            }
            if qr_menu.next_rect.is_some_and(|r| r.contains(pt)) {
                return Some(ToolbarAction::QrNext);
            }
        }
        let layout = self.toolbar_layout()?;
        if layout.arrow_chevron_rect.contains(pt) {
            return Some(ToolbarAction::ToggleArrowMenu);
        }
        if layout.text_chevron_rect.contains(pt) {
            return Some(ToolbarAction::ToggleTextMenu);
        }
        if layout.qr_button.is_some_and(|r| r.contains(pt)) {
            return Some(ToolbarAction::QrCode);
        }
        layout
            .buttons
            .iter()
            .find(|b| b.rect.contains(pt))
            .map(|b| b.action)
    }

    /// 判断光标是否命中选区左上角「宽 × 高」尺寸徽标，命中时返回该徽标的全局矩形（用于点击展开内联编辑条）。
    pub fn hit_size_badge(&self, pt: PhysicalPoint) -> Option<PhysicalRect> {
        if self.quick_copy_mode
            || self.pin_image_bounds.is_some()
            || self.drag != DragMode::Idle
            || self.color_picker.is_some()
        {
            return None;
        }
        let sel = self.selection?;
        let mon = self.monitor_for(pt)?;
        let mb = mon.bounds;
        let scale = mon.scale_factor().clamp(1.0, 3.0);
        let label = self.region_label(sel);
        let local = compute_region_pill_local_rect(sel, mb, scale, &label)?;
        let global = PhysicalRect::new(mb.x + local.x, mb.y + local.y, local.width, local.height);
        global.contains(pt).then_some(global)
    }
}
