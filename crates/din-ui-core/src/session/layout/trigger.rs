//! 点击工具栏或样式条后的动作。

use super::super::{
    CaptureOutcome, CaptureSession, DragMode, SliderTarget, StyleAction, StylePopover, StyleWidget,
    ToolbarAction, ToolbarMenu,
};
use crate::canvas::{ShapeKind, StrokeMode, ToolKind};
use din_core::{PhysicalPoint, PhysicalRect};

impl CaptureSession {
    pub fn trigger_style_action(&mut self, action: StyleAction, pt: PhysicalPoint) {
        let toggle_pop = |cur: &mut StylePopover, next: StylePopover| {
            *cur = if *cur == next {
                StylePopover::None
            } else {
                next
            };
        };

        match action {
            StyleAction::SelectLineStyle(st) => {
                self.canvas.set_line_style(st);
                self.style_popover = StylePopover::None;
            }
            StyleAction::SelectArrowStyle(st) => {
                self.canvas.set_arrow_style(st);
                self.style_popover = StylePopover::None;
            }
            StyleAction::SelectStepFormat(fmt) => {
                self.canvas.set_step_format(fmt);
                self.style_popover = StylePopover::None;
            }
            StyleAction::SelectMosaicEffect(ef) => {
                self.canvas.set_mosaic_effect(ef);
                self.style_popover = StylePopover::None;
            }
            StyleAction::SetCornerRadius(v) => {
                self.canvas.set_corner_radius(v);
            }
            StyleAction::SetCornerRadiusFull => {
                self.canvas.set_corner_radius_full();
            }
            StyleAction::DragSlider(target) => {
                self.drag = DragMode::Sliding(target);
                self.update_slider_from_x(target, pt.x);
            }
            StyleAction::Widget(w) => match w {
                StyleWidget::ShapeRect => {
                    self.canvas.set_shape_kind(ShapeKind::Rect);
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::ShapeCircle => {
                    self.canvas.set_shape_kind(ShapeKind::Circle);
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::ShapeEllipse => {
                    self.canvas.set_shape_kind(ShapeKind::Ellipse);
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::ShapeLine => {
                    self.canvas.set_shape_kind(ShapeKind::Line);
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::ShapeFill => self.canvas.toggle_shape_filled(),
                StyleWidget::LineStylePill => {
                    toggle_pop(&mut self.style_popover, StylePopover::LineStyle)
                }
                StyleWidget::ArrowStylePill => {
                    toggle_pop(&mut self.style_popover, StylePopover::ArrowStyle)
                }
                StyleWidget::ThicknessBtn | StyleWidget::FontSizeBtn | StyleWidget::StepSizeBtn => {
                    toggle_pop(
                        &mut self.style_popover,
                        StylePopover::Slider(SliderTarget::MainSize),
                    )
                }
                StyleWidget::CornerRadiusBtn => toggle_pop(
                    &mut self.style_popover,
                    StylePopover::Slider(SliderTarget::CornerRadius),
                ),
                StyleWidget::TextBold => self.canvas.toggle_text_bold(),
                StyleWidget::TextItalic => self.canvas.toggle_text_italic(),
                StyleWidget::TextOutline => self.canvas.toggle_text_outline(),
                StyleWidget::WatermarkTextPill => {
                    self.canvas.ensure_watermark();
                    self.canvas.editing_watermark = !self.canvas.editing_watermark;
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::WatermarkOpacityBtn => toggle_pop(
                    &mut self.style_popover,
                    StylePopover::Slider(SliderTarget::WatermarkOpacity),
                ),
                StyleWidget::WatermarkAnglePill => {
                    self.canvas.cycle_watermark_angle();
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::WatermarkSpacingBtn => toggle_pop(
                    &mut self.style_popover,
                    StylePopover::Slider(SliderTarget::WatermarkSpacing),
                ),
                StyleWidget::StepInc => self.canvas.adjust_next_step(1),
                StyleWidget::StepDec => self.canvas.adjust_next_step(-1),
                StyleWidget::StepFormatPill => {
                    toggle_pop(&mut self.style_popover, StylePopover::StepFormat)
                }
                StyleWidget::ModeRect => {
                    if self.canvas.active_tool == Some(ToolKind::Mosaic) {
                        self.canvas.mosaic_mode = StrokeMode::Rect;
                    } else if self.canvas.active_tool == Some(ToolKind::Eraser) {
                        self.canvas.eraser_mode = StrokeMode::Rect;
                    }
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::ModeBrush => {
                    if self.canvas.active_tool == Some(ToolKind::Mosaic) {
                        self.canvas.mosaic_mode = StrokeMode::Brush;
                    } else if self.canvas.active_tool == Some(ToolKind::Eraser) {
                        self.canvas.eraser_mode = StrokeMode::Brush;
                    }
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::MosaicEffectPill => {
                    toggle_pop(&mut self.style_popover, StylePopover::MosaicEffect)
                }
                StyleWidget::ClearAllBtn => {
                    self.canvas.clear_annotations();
                    self.style_popover = StylePopover::None;
                }
                StyleWidget::Keep(keep) => self.set_keep(keep),
                StyleWidget::ActiveSwatch => {
                    let cur = self.canvas.active_display_color();
                    let matched = self.canvas.palette.iter().position(|&c| c == cur);
                    let anchor = self
                        .style_bar_layout()
                        .and_then(|bar| {
                            bar.items
                                .iter()
                                .find(|it| it.widget == StyleWidget::ActiveSwatch)
                                .map(|it| it.rect)
                        })
                        .unwrap_or_else(|| PhysicalRect::new(pt.x, pt.y, 28, 28));
                    self.open_color_picker(matched, anchor);
                }
                StyleWidget::ColorSwatch(i) => {
                    if let Some(&c) = self.canvas.palette.get(i) {
                        if self.canvas.hidden_colors[i] {
                            self.canvas.hidden_colors[i] = false;
                            self.canvas.set_color(c);
                            self.style_popover = StylePopover::None;
                        } else if self.canvas.active_display_color() == c {
                            self.canvas.toggle_color_layer(i);
                            self.style_popover = StylePopover::None;
                        } else {
                            self.canvas.set_color(c);
                            self.style_popover = StylePopover::None;
                        }
                    }
                }
                StyleWidget::InlineMosaicSlider | StyleWidget::StepPreview => {}
            },
        }
    }

    pub fn trigger_toolbar(&mut self, action: ToolbarAction) -> Option<CaptureOutcome> {
        match action {
            ToolbarAction::ToggleArrowMenu => {
                self.toolbar_menu = if self.toolbar_menu == ToolbarMenu::ArrowGroup {
                    ToolbarMenu::None
                } else {
                    ToolbarMenu::ArrowGroup
                };
                self.style_popover = StylePopover::None;
                None
            }
            ToolbarAction::ToggleTextMenu => {
                self.toolbar_menu = if self.toolbar_menu == ToolbarMenu::TextGroup {
                    ToolbarMenu::None
                } else {
                    ToolbarMenu::TextGroup
                };
                self.style_popover = StylePopover::None;
                None
            }
            ToolbarAction::QrCode => {
                if self.qr_results.is_empty() {
                    self.toolbar_menu = ToolbarMenu::None;
                } else {
                    self.toolbar_menu = if self.toolbar_menu == ToolbarMenu::Qr {
                        ToolbarMenu::None
                    } else {
                        ToolbarMenu::Qr
                    };
                }
                self.style_popover = StylePopover::None;
                None
            }
            ToolbarAction::QrPrev => {
                self.step_qr(-1);
                None
            }
            ToolbarAction::QrNext => {
                self.step_qr(1);
                None
            }
            ToolbarAction::QrCopy | ToolbarAction::QrOpenUrl => None,
            ToolbarAction::SelectShapeKind(kind) => {
                self.toolbar_menu = ToolbarMenu::None;
                self.style_popover = StylePopover::None;
                self.canvas.set_shape_kind(kind);
                self.canvas.select_tool(ToolKind::Shape);
                None
            }
            ToolbarAction::SelectArrowGroupTool(kind) => {
                self.select_arrow_group_tool(kind);
                None
            }
            ToolbarAction::SelectTextGroupTool(kind) => {
                self.select_text_group_tool(kind);
                None
            }
            ToolbarAction::Tool(ToolKind::Shape) => {
                self.toolbar_menu = ToolbarMenu::None;
                self.style_popover = StylePopover::None;
                if self.canvas.active_tool == Some(ToolKind::Shape) {
                    let next = self.canvas.shape_kind.cycle();
                    self.canvas.set_shape_kind(next);
                } else {
                    self.canvas.select_tool(ToolKind::Shape);
                }
                None
            }
            ToolbarAction::Tool(kind) => {
                self.toolbar_menu = ToolbarMenu::None;
                self.canvas.toggle_tool(kind);
                self.style_popover = StylePopover::None;
                None
            }
            ToolbarAction::Undo => {
                self.toolbar_menu = ToolbarMenu::None;
                self.canvas.undo();
                None
            }
            ToolbarAction::LongScreenshot => {
                self.toolbar_menu = ToolbarMenu::None;
                self.selection.map(CaptureOutcome::LongScreenshot)
            }
            ToolbarAction::RecordScreen => {
                self.toolbar_menu = ToolbarMenu::None;
                self.selection.map(CaptureOutcome::RecordScreen)
            }
            ToolbarAction::Translate => {
                self.toolbar_menu = ToolbarMenu::None;
                self.confirm_translate()
            }
            ToolbarAction::Pin => {
                self.toolbar_menu = ToolbarMenu::None;
                self.confirm_pin()
            }
            ToolbarAction::Save => {
                self.toolbar_menu = ToolbarMenu::None;
                self.confirm_save()
            }
            ToolbarAction::Copy => {
                self.toolbar_menu = ToolbarMenu::None;
                self.confirm_copy()
            }
            ToolbarAction::Cancel => Some(CaptureOutcome::Cancelled),
        }
    }
}
