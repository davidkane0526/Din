//! 样式条的布局与命中。

use super::super::{
    CaptureSession, Keep, PopupLayout, SliderTarget, StyleAction, StyleBarLayout, StyleItem,
    StylePopover, StyleWidget,
};
use crate::button_spacing::{text_button_width, PadDensity};
use crate::canvas::{MosaicEffect, ShapeKind, ToolKind};
use crate::text::TextStyle;
use crate::widgets::fit_width;
use din_core::{tr, PhysicalPoint, PhysicalRect};

impl CaptureSession {
    /// 根据当前激活的标注工具动态生成专属二级样式条。
    pub fn style_bar_layout(&self) -> Option<StyleBarLayout> {
        let tool = self.canvas.active_tool?;
        let main = self.toolbar_layout()?;
        let sel = self.selection?;
        let anchor = PhysicalPoint::new(sel.right() - 1, sel.bottom() - 1);
        let monitor = self.monitor_for(anchor)?;
        let mb = monitor.bounds;
        let scale = monitor.scale_factor().clamp(1.0, 3.0);

        let pad_x = (8.0 * scale).round() as i32;
        let pad_y = (5.0 * scale).round() as i32;
        let gap = (4.0 * scale).round() as i32;
        let div_w = (9.0 * scale).round() as i32;
        let h = (28.0 * scale).round() as i32;
        let sq = h;

        let mut specs: Vec<Option<(StyleWidget, i32)>> = Vec::with_capacity(16);
        let push_colors = |specs: &mut Vec<Option<(StyleWidget, i32)>>| {
            specs.push(Some((StyleWidget::ActiveSwatch, sq)));
            specs.push(None);
            for i in 0..6 {
                specs.push(Some((StyleWidget::ColorSwatch(i), sq)));
            }
        };

        match tool {
            ToolKind::Shape => {
                specs.push(Some((StyleWidget::ShapeLine, sq)));
                specs.push(Some((StyleWidget::ShapeCircle, sq)));
                specs.push(Some((StyleWidget::ShapeEllipse, sq)));
                specs.push(Some((StyleWidget::ShapeRect, sq)));
                specs.push(None);
                if self.canvas.shape_kind != ShapeKind::Line {
                    specs.push(Some((
                        StyleWidget::ShapeFill,
                        fit_width(
                            (62.0 * scale).round() as i32,
                            &[tr!("填充", "Fill")],
                            TextStyle::UiCaption,
                            26.0,
                            scale,
                        ),
                    )));
                }
                specs.push(Some((
                    StyleWidget::LineStylePill,
                    (74.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::ThicknessBtn,
                    (64.0 * scale).round() as i32,
                )));
                if self.canvas.shape_kind == ShapeKind::Rect {
                    specs.push(Some((
                        StyleWidget::CornerRadiusBtn,
                        (68.0 * scale).round() as i32,
                    )));
                }
                specs.push(None);
                push_colors(&mut specs);
            }
            ToolKind::Pen | ToolKind::Polyline | ToolKind::Trace => {
                specs.push(Some((
                    StyleWidget::LineStylePill,
                    (74.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::ThicknessBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                push_colors(&mut specs);
                if tool == ToolKind::Trace && self.pin_image_bounds.is_none() {
                    specs.push(None);
                    for keep in Keep::ALL {
                        let base = if keep == Keep::All { 40.0 } else { 62.0 };
                        let base = (base * scale).round() as i32;
                        let label = [keep.label()];
                        // 按内容定宽：左右留白随字号推导（Compact 档 11.5 字号左右各 7）。
                        let width = text_button_width(
                            &label,
                            TextStyle::UiCaption,
                            PadDensity::Compact,
                            scale,
                            base,
                        );
                        specs.push(Some((StyleWidget::Keep(keep), width)));
                    }
                }
            }
            ToolKind::Arrow => {
                specs.push(Some((
                    StyleWidget::ArrowStylePill,
                    (82.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::ThicknessBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                push_colors(&mut specs);
            }
            ToolKind::Text => {
                specs.push(Some((StyleWidget::TextBold, sq)));
                specs.push(Some((StyleWidget::TextItalic, sq)));
                specs.push(Some((StyleWidget::TextOutline, sq)));
                specs.push(None);
                specs.push(Some((
                    StyleWidget::FontSizeBtn,
                    (72.0 * scale).round() as i32,
                )));
                specs.push(None);
                push_colors(&mut specs);
            }
            ToolKind::Watermark => {
                specs.push(Some((
                    StyleWidget::WatermarkTextPill,
                    (126.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::FontSizeBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::WatermarkOpacityBtn,
                    (70.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::WatermarkAnglePill,
                    (52.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::WatermarkSpacingBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                push_colors(&mut specs);
            }
            ToolKind::Step => {
                specs.push(Some((StyleWidget::StepPreview, sq)));
                specs.push(Some((StyleWidget::StepInc, (18.0 * scale).round() as i32)));
                specs.push(Some((StyleWidget::StepDec, (18.0 * scale).round() as i32)));
                specs.push(None);
                specs.push(Some((
                    StyleWidget::StepFormatPill,
                    (88.0 * scale).round() as i32,
                )));
                specs.push(Some((
                    StyleWidget::StepSizeBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                push_colors(&mut specs);
            }
            ToolKind::Mosaic => {
                specs.push(Some((StyleWidget::ModeRect, sq)));
                specs.push(Some((StyleWidget::ModeBrush, sq)));
                specs.push(Some((
                    StyleWidget::ThicknessBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                specs.push(Some((
                    StyleWidget::MosaicEffectPill,
                    fit_width(
                        (92.0 * scale).round() as i32,
                        &MosaicEffect::ALL.map(MosaicEffect::label),
                        TextStyle::UiCaption,
                        28.0,
                        scale,
                    ),
                )));
                specs.push(Some((
                    StyleWidget::InlineMosaicSlider,
                    (116.0 * scale).round() as i32,
                )));
            }
            ToolKind::Eraser => {
                specs.push(Some((StyleWidget::ModeRect, sq)));
                specs.push(Some((StyleWidget::ModeBrush, sq)));
                specs.push(Some((
                    StyleWidget::ThicknessBtn,
                    (64.0 * scale).round() as i32,
                )));
                specs.push(None);
                specs.push(Some((
                    StyleWidget::ClearAllBtn,
                    text_button_width(
                        &[tr!("全部清除", "Clear all")],
                        TextStyle::UiCaption,
                        PadDensity::Compact,
                        scale,
                        (88.0 * scale).round() as i32,
                    ),
                )));
            }
        }

        let mut content_w = 0i32;
        for (idx, entry) in specs.iter().enumerate() {
            match entry {
                Some((_, w)) => {
                    content_w += *w;
                    if idx + 1 < specs.len() && specs[idx + 1].is_some() {
                        content_w += gap;
                    }
                }
                None => content_w += div_w,
            }
        }

        let bar_w = pad_x * 2 + content_w;
        let bar_h = pad_y * 2 + h;
        let gap_y = (6.0 * scale).round() as i32;
        let bar_x = main
            .bar_rect
            .x
            .clamp(mb.x + 8, (mb.right() - bar_w - 8).max(mb.x + 8));
        let bar_y = if main.bar_rect.bottom() + gap_y + bar_h + 8 <= mb.bottom() {
            main.bar_rect.bottom() + gap_y
        } else {
            (main.bar_rect.y - gap_y - bar_h).max(mb.y + 8)
        };

        let mut items = Vec::with_capacity(specs.len());
        let mut dividers = Vec::new();
        let mut cx = bar_x + pad_x;
        let by = bar_y + pad_y;

        for (idx, entry) in specs.iter().enumerate() {
            match entry {
                Some((widget, w)) => {
                    items.push(StyleItem {
                        widget: *widget,
                        rect: PhysicalRect::new(cx, by, *w as u32, h as u32),
                    });
                    cx += *w;
                    if idx + 1 < specs.len() && specs[idx + 1].is_some() {
                        cx += gap;
                    }
                }
                None => {
                    dividers.push(cx + div_w / 2);
                    cx += div_w;
                }
            }
        }

        Some(StyleBarLayout {
            bar_rect: PhysicalRect::new(bar_x, bar_y, bar_w as u32, bar_h as u32),
            items,
            dividers,
        })
    }

    pub fn hit_style_bar(&self, pt: PhysicalPoint) -> Option<StyleAction> {
        if let Some(pop) = self.popup_layout() {
            match pop {
                PopupLayout::LineStyles { items, .. } => {
                    if let Some((st, _)) = items.iter().find(|(_, r)| r.contains(pt)) {
                        return Some(StyleAction::SelectLineStyle(*st));
                    }
                }
                PopupLayout::ArrowStyles { items, .. } => {
                    if let Some((st, _)) = items.iter().find(|(_, r)| r.contains(pt)) {
                        return Some(StyleAction::SelectArrowStyle(*st));
                    }
                }
                PopupLayout::StepFormats { items, .. } => {
                    if let Some((fmt, _)) = items.iter().find(|(_, r)| r.contains(pt)) {
                        return Some(StyleAction::SelectStepFormat(*fmt));
                    }
                }
                PopupLayout::MosaicEffects { items, .. } => {
                    if let Some((ef, _)) = items.iter().find(|(_, r)| r.contains(pt)) {
                        return Some(StyleAction::SelectMosaicEffect(*ef));
                    }
                }
                PopupLayout::Slider {
                    target,
                    track_rect,
                    presets,
                    ..
                } => {
                    for &(_, val, pr) in &presets {
                        if pr.contains(pt) {
                            return Some(match val {
                                Some(v) => StyleAction::SetCornerRadius(v),
                                None => StyleAction::SetCornerRadiusFull,
                            });
                        }
                    }
                    let expanded_track = PhysicalRect::new(
                        track_rect.x - 4,
                        track_rect.y - 4,
                        track_rect.width + 8,
                        track_rect.height + 8,
                    );
                    if expanded_track.contains(pt) {
                        return Some(StyleAction::DragSlider(target));
                    }
                }
            }
        }

        let bar = self.style_bar_layout()?;
        let hit = bar.items.iter().find(|it| it.rect.contains(pt))?;
        if hit.widget == StyleWidget::InlineMosaicSlider {
            return Some(StyleAction::DragSlider(SliderTarget::MosaicStrength));
        }
        if hit.widget == StyleWidget::StepPreview {
            return None;
        }
        Some(StyleAction::Widget(hit.widget))
    }

    /// 更新二级样式条悬浮状态，并在悬浮到粗细/圆角/字号/大小按钮时自动弹出滑块，离开安全区后自动收起。
    pub fn update_style_hover(&mut self, pt: PhysicalPoint) {
        let Some(bar) = self.style_bar_layout() else {
            self.hovered_style = None;
            return;
        };
        let hovered = bar
            .items
            .iter()
            .find(|it| it.rect.contains(pt))
            .map(|it| it.widget);
        self.hovered_style = hovered;

        match hovered {
            Some(
                StyleWidget::ThicknessBtn | StyleWidget::FontSizeBtn | StyleWidget::StepSizeBtn,
            ) => {
                self.style_popover = StylePopover::Slider(SliderTarget::MainSize);
                return;
            }
            Some(StyleWidget::CornerRadiusBtn) => {
                self.style_popover = StylePopover::Slider(SliderTarget::CornerRadius);
                return;
            }
            Some(StyleWidget::WatermarkOpacityBtn) => {
                self.style_popover = StylePopover::Slider(SliderTarget::WatermarkOpacity);
                return;
            }
            Some(StyleWidget::WatermarkSpacingBtn) => {
                self.style_popover = StylePopover::Slider(SliderTarget::WatermarkSpacing);
                return;
            }
            _ => {}
        }

        if let StylePopover::Slider(target) = self.style_popover {
            let trigger_rect = bar.items.iter().find_map(|it| {
                let matched = match target {
                    SliderTarget::CornerRadius => it.widget == StyleWidget::CornerRadiusBtn,
                    SliderTarget::MainSize => matches!(
                        it.widget,
                        StyleWidget::ThicknessBtn
                            | StyleWidget::FontSizeBtn
                            | StyleWidget::StepSizeBtn
                    ),
                    SliderTarget::MosaicStrength => it.widget == StyleWidget::InlineMosaicSlider,
                    SliderTarget::WatermarkOpacity => it.widget == StyleWidget::WatermarkOpacityBtn,
                    SliderTarget::WatermarkSpacing => it.widget == StyleWidget::WatermarkSpacingBtn,
                };
                matched.then_some(it.rect)
            });

            let keep_open =
                if let Some(PopupLayout::Slider { rect: pop_rect, .. }) = self.popup_layout() {
                    if pop_rect.contains(pt) {
                        true
                    } else if let Some(trig) = trigger_rect {
                        // 连接按钮与弹层的垂直过渡区，避免鼠标从按钮移向滑块途中误关闭
                        let bx0 = trig.x.min(pop_rect.x);
                        let bx1 = trig.right().max(pop_rect.right());
                        let by0 = trig.y.min(pop_rect.y);
                        let by1 = trig.bottom().max(pop_rect.bottom());
                        pt.x >= bx0 && pt.x < bx1 && pt.y >= by0 && pt.y < by1
                    } else {
                        false
                    }
                } else {
                    false
                };

            if !keep_open {
                self.style_popover = StylePopover::None;
            }
        }
    }
}
