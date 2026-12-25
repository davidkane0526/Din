//! 滚轮：吸附层级、滑块、下拉选项和粗细。

use super::types::{SliderTarget, StylePopover, StyleWidget, ToolbarAction, ToolbarMenu};
use super::{CaptureSession, Keep};
use crate::canvas::{ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, ToolKind};
use crate::size_editor::SizeEditorHit;
use crate::widgets::step_option;

impl CaptureSession {
    /// 统一处理滚轮交互：未框选时切换吸附层级；悬停滑块时调它的值，悬停下拉时换选项；刚描的边换层；其余情况调画笔/边框粗细。
    pub fn handle_wheel(&mut self, delta: i32) -> bool {
        if self.color_picker.is_some() {
            return self.color_picker_wheel(delta);
        }
        if let Some(ed) = self.size_editor.as_mut() {
            let target_field = match ed.hovered {
                Some(SizeEditorHit::Field(field)) => Some(field),
                _ => Some(ed.focus),
            };
            if let Some(field) = target_field {
                ed.focus = field;
                if ed.step_focused(delta) {
                    self.sync_size_editor_preview();
                    return true;
                }
            }
            return false;
        }
        if self.selection.is_none() {
            return self.cycle_snap_level(delta);
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::CornerRadius)
            || self.hovered_style == Some(StyleWidget::CornerRadiusBtn)
        {
            return self.canvas.adjust_corner_radius(delta);
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::WatermarkOpacity)
            || self.hovered_style == Some(StyleWidget::WatermarkOpacityBtn)
        {
            let next = (self.canvas.watermark_opacity as i32 + delta * 5).clamp(5, 100) as u32;
            let changed = next as u8 != self.canvas.watermark_opacity;
            if changed {
                self.canvas.set_watermark_opacity(next);
            }
            return changed;
        }
        if self.style_popover == StylePopover::Slider(SliderTarget::WatermarkSpacing)
            || self.hovered_style == Some(StyleWidget::WatermarkSpacingBtn)
        {
            let next = (self.canvas.watermark_spacing as i32 + delta * 12).clamp(36, 240) as u32;
            let changed = next != self.canvas.watermark_spacing;
            if changed {
                self.canvas.set_watermark_spacing(next);
            }
            return changed;
        }
        let changed = match self.wheel_option(delta) {
            Some(changed) => changed,
            // 停在样式条上仍是调粗细，在画面上才是给描边换层。
            None => {
                let on_bar =
                    self.hovered_style.is_some() || self.style_popover != StylePopover::None;
                let traced = if on_bar {
                    None
                } else {
                    self.trace_wheel(delta)
                };
                traced.unwrap_or_else(|| self.canvas.adjust_thickness(delta))
            }
        };
        self.sync_keep();
        changed
    }

    /// 鼠标停在下拉控件上，或者下拉正展开着：滚一格换一个选项，菜单不收起。都不是时返回 `None`。
    fn wheel_option(&mut self, delta: i32) -> Option<bool> {
        use ToolKind::{Arrow, Polyline, Shape, Text, Trace, Watermark};
        let menu = match (self.toolbar_menu, self.hovered_action) {
            (ToolbarMenu::None, Some(action)) => match action {
                ToolbarAction::ToggleArrowMenu | ToolbarAction::Tool(Arrow | Polyline | Trace) => {
                    ToolbarMenu::ArrowGroup
                }
                ToolbarAction::ToggleTextMenu | ToolbarAction::Tool(Text | Watermark) => {
                    ToolbarMenu::TextGroup
                }
                ToolbarAction::Tool(Shape) => ToolbarMenu::ShapeGroup,
                _ => ToolbarMenu::None,
            },
            (open, _) => open,
        };
        let before = (self.canvas.active_tool, self.canvas.shape_kind);
        let open = self.toolbar_menu;
        match menu {
            ToolbarMenu::ArrowGroup => {
                let tool = step_option(&[Arrow, Polyline, Trace], self.arrow_group_tool, delta);
                self.select_arrow_group_tool(tool);
            }
            ToolbarMenu::TextGroup => {
                let tool = step_option(&[Text, Watermark], self.text_group_tool, delta);
                self.select_text_group_tool(tool);
            }
            ToolbarMenu::ShapeGroup => {
                let kind = step_option(&ShapeKind::ALL, self.canvas.shape_kind, delta);
                self.trigger_toolbar(ToolbarAction::SelectShapeKind(kind));
            }
            ToolbarMenu::None | ToolbarMenu::Qr => return self.wheel_style(delta),
        }
        self.toolbar_menu = open;
        Some(before != (self.canvas.active_tool, self.canvas.shape_kind))
    }

    fn wheel_style(&mut self, delta: i32) -> Option<bool> {
        let widget = match self.style_popover {
            StylePopover::LineStyle => StyleWidget::LineStylePill,
            StylePopover::ArrowStyle => StyleWidget::ArrowStylePill,
            StylePopover::StepFormat => StyleWidget::StepFormatPill,
            StylePopover::MosaicEffect => StyleWidget::MosaicEffectPill,
            StylePopover::Slider(_) => return None,
            StylePopover::None => self.hovered_style?,
        };
        let c = &mut self.canvas;
        let changed = match widget {
            StyleWidget::LineStylePill => {
                let next = step_option(&LineStyle::ALL, c.line_style, delta);
                let changed = next != c.line_style;
                c.set_line_style(next);
                changed
            }
            StyleWidget::ArrowStylePill => {
                let next = step_option(&ArrowStyle::ALL, c.arrow_style, delta);
                let changed = next != c.arrow_style;
                c.set_arrow_style(next);
                changed
            }
            StyleWidget::StepFormatPill => {
                let next = step_option(&StepFormat::ALL, c.step_format, delta);
                let changed = next != c.step_format;
                c.set_step_format(next);
                changed
            }
            StyleWidget::MosaicEffectPill => {
                let next = step_option(&MosaicEffect::ALL, c.mosaic_effect, delta);
                let changed = next != c.mosaic_effect;
                c.set_mosaic_effect(next);
                changed
            }
            StyleWidget::Keep(_) => {
                let next = step_option(&Keep::ALL, self.keep(), delta);
                let changed = next != self.keep();
                self.set_keep(next);
                changed
            }
            _ => return None,
        };
        Some(changed)
    }
}
