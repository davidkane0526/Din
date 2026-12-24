//! 样式弹层的布局与滑杆。

use super::super::{CaptureSession, PopupLayout, SliderTarget, StylePopover, StyleWidget};
use crate::canvas::{ArrowStyle, LineStyle, MosaicEffect, StepFormat, ToolKind};
use crate::text::TextStyle;
use crate::widgets::fit_width;
use din_core::{tr, PhysicalPoint, PhysicalRect};

impl CaptureSession {
    pub fn popup_layout(&self) -> Option<PopupLayout> {
        if self.style_popover == StylePopover::None {
            return None;
        }
        let bar = self.style_bar_layout()?;
        let mon = self.monitor_for(PhysicalPoint::new(bar.bar_rect.x, bar.bar_rect.y))?;
        let mb = mon.bounds;
        let scale = mon.scale_factor().clamp(1.0, 3.0);
        let gap_y = (6.0 * scale).round() as i32;

        let anchor_x = |w: StyleWidget| {
            bar.items
                .iter()
                .find(|it| it.widget == w)
                .map(|it| it.rect.x)
                .unwrap_or(bar.bar_rect.x)
        };
        let place = |ax: i32, pw: i32, ph: i32| -> (i32, i32) {
            let px = ax.clamp(mb.x + 8, (mb.right() - pw - 8).max(mb.x + 8));
            let py = if bar.bar_rect.bottom() + gap_y + ph + 8 <= mb.bottom() {
                bar.bar_rect.bottom() + gap_y
            } else {
                (bar.bar_rect.y - gap_y - ph).max(mb.y + 8)
            };
            (px, py)
        };

        match self.style_popover {
            StylePopover::None => None,
            StylePopover::LineStyle => {
                let pad = (6.0 * scale).round() as i32;
                let iw = (132.0 * scale).round() as i32;
                let ih = (28.0 * scale).round() as i32;
                let pw = iw + pad * 2;
                let ph = ih * 5 + pad * 2;
                let (px, py) = place(anchor_x(StyleWidget::LineStylePill), pw, ph);
                let mut items = [(LineStyle::Solid, PhysicalRect::default()); 5];
                for (i, &st) in LineStyle::ALL.iter().enumerate() {
                    items[i] = (
                        st,
                        PhysicalRect::new(px + pad, py + pad + i as i32 * ih, iw as u32, ih as u32),
                    );
                }
                Some(PopupLayout::LineStyles {
                    rect: PhysicalRect::new(px, py, pw as u32, ph as u32),
                    items,
                })
            }
            StylePopover::ArrowStyle => {
                let pad = (6.0 * scale).round() as i32;
                let iw = (138.0 * scale).round() as i32;
                let ih = (28.0 * scale).round() as i32;
                let pw = iw + pad * 2;
                let ph = ih * 7 + pad * 2;
                let (px, py) = place(anchor_x(StyleWidget::ArrowStylePill), pw, ph);
                let mut items = [(ArrowStyle::OpenSingle, PhysicalRect::default()); 7];
                for (i, &st) in ArrowStyle::ALL.iter().enumerate() {
                    items[i] = (
                        st,
                        PhysicalRect::new(px + pad, py + pad + i as i32 * ih, iw as u32, ih as u32),
                    );
                }
                Some(PopupLayout::ArrowStyles {
                    rect: PhysicalRect::new(px, py, pw as u32, ph as u32),
                    items,
                })
            }
            StylePopover::StepFormat => {
                let pad = (6.0 * scale).round() as i32;
                let iw = (96.0 * scale).round() as i32;
                let ih = (28.0 * scale).round() as i32;
                let pw = iw + pad * 2;
                let ph = ih * 5 + pad * 2;
                let (px, py) = place(anchor_x(StyleWidget::StepFormatPill), pw, ph);
                let mut items = [(StepFormat::Arabic, PhysicalRect::default()); 5];
                for (i, &fmt) in StepFormat::ALL.iter().enumerate() {
                    items[i] = (
                        fmt,
                        PhysicalRect::new(px + pad, py + pad + i as i32 * ih, iw as u32, ih as u32),
                    );
                }
                Some(PopupLayout::StepFormats {
                    rect: PhysicalRect::new(px, py, pw as u32, ph as u32),
                    items,
                })
            }
            StylePopover::MosaicEffect => {
                let pad = (6.0 * scale).round() as i32;
                let iw = fit_width(
                    (108.0 * scale).round() as i32,
                    &MosaicEffect::ALL.map(MosaicEffect::label),
                    TextStyle::UiCaption,
                    20.0,
                    scale,
                );
                let ih = (28.0 * scale).round() as i32;
                let pw = iw + pad * 2;
                let ph = ih * 2 + pad * 2;
                let (px, py) = place(anchor_x(StyleWidget::MosaicEffectPill), pw, ph);
                let mut items = [(MosaicEffect::Pixelate, PhysicalRect::default()); 2];
                for (i, &ef) in MosaicEffect::ALL.iter().enumerate() {
                    items[i] = (
                        ef,
                        PhysicalRect::new(px + pad, py + pad + i as i32 * ih, iw as u32, ih as u32),
                    );
                }
                Some(PopupLayout::MosaicEffects {
                    rect: PhysicalRect::new(px, py, pw as u32, ph as u32),
                    items,
                })
            }
            StylePopover::Slider(target) => {
                let (title, min, max, value, anchor_widget) = match target {
                    SliderTarget::CornerRadius => (
                        tr!("圆角", "Radius"),
                        0,
                        100,
                        self.canvas.shape_corner_radius.min(100),
                        StyleWidget::CornerRadiusBtn,
                    ),
                    SliderTarget::MosaicStrength => (
                        tr!("强度", "Strength"),
                        4,
                        48,
                        self.canvas.mosaic_strength,
                        StyleWidget::InlineMosaicSlider,
                    ),
                    SliderTarget::WatermarkOpacity => (
                        tr!("透明", "Opacity"),
                        5,
                        100,
                        self.canvas.watermark_opacity as u32,
                        StyleWidget::WatermarkOpacityBtn,
                    ),
                    SliderTarget::WatermarkSpacing => (
                        tr!("间距", "Spacing"),
                        36,
                        240,
                        self.canvas.watermark_spacing,
                        StyleWidget::WatermarkSpacingBtn,
                    ),
                    SliderTarget::MainSize => match self.canvas.active_tool {
                        Some(ToolKind::Text) => (
                            tr!("字号", "Size"),
                            12,
                            80,
                            self.canvas.text_size,
                            StyleWidget::FontSizeBtn,
                        ),
                        Some(ToolKind::Watermark) => (
                            tr!("字号", "Size"),
                            12,
                            64,
                            self.canvas.watermark_size,
                            StyleWidget::FontSizeBtn,
                        ),
                        Some(ToolKind::Step) => (
                            tr!("大小", "Size"),
                            18,
                            90,
                            self.canvas.step_size,
                            StyleWidget::StepSizeBtn,
                        ),
                        Some(ToolKind::Mosaic) => (
                            tr!("画笔", "Brush"),
                            6,
                            100,
                            self.canvas.mosaic_brush_size,
                            StyleWidget::ThicknessBtn,
                        ),
                        Some(ToolKind::Eraser) => (
                            tr!("橡皮", "Eraser"),
                            6,
                            100,
                            self.canvas.eraser_size,
                            StyleWidget::ThicknessBtn,
                        ),
                        Some(ToolKind::Shape) => (
                            tr!("边框", "Border"),
                            1,
                            100,
                            self.canvas.thickness.round() as u32,
                            StyleWidget::ThicknessBtn,
                        ),
                        Some(ToolKind::Arrow) => (
                            tr!("箭头", "Arrow"),
                            1,
                            100,
                            self.canvas.thickness.round() as u32,
                            StyleWidget::ThicknessBtn,
                        ),
                        Some(ToolKind::Trace) => (
                            tr!("描边", "Outline"),
                            1,
                            100,
                            self.canvas.thickness.round() as u32,
                            StyleWidget::ThicknessBtn,
                        ),
                        Some(ToolKind::Polyline) => (
                            tr!("折线", "Polyline"),
                            1,
                            100,
                            self.canvas.thickness.round() as u32,
                            StyleWidget::ThicknessBtn,
                        ),
                        _ => (
                            tr!("画笔", "Pen"),
                            1,
                            100,
                            self.canvas.thickness.round() as u32,
                            StyleWidget::ThicknessBtn,
                        ),
                    },
                };

                let pad_x = (14.0 * scale).round() as i32;
                let pad_y = (10.0 * scale).round() as i32;
                let row_h = (24.0 * scale).round() as i32;
                let preset_h = (24.0 * scale).round() as i32;
                let has_presets = target == SliderTarget::CornerRadius;
                let preset_block_h = if has_presets {
                    (8.0 * scale).round() as i32 + preset_h
                } else {
                    0
                };
                let hint_h = (20.0 * scale).round() as i32;
                let label_w = fit_width(
                    (42.0 * scale).round() as i32,
                    &[title],
                    TextStyle::UiCaption,
                    4.0,
                    scale,
                );
                let track_w = (126.0 * scale).round() as i32;
                let val_w = (36.0 * scale).round() as i32;
                let pw = pad_x * 2 + label_w + track_w + val_w + (16.0 * scale).round() as i32;
                let ph = pad_y * 2 + row_h + preset_block_h + (6.0 * scale).round() as i32 + hint_h;
                let trig_cx = bar
                    .items
                    .iter()
                    .find(|it| it.widget == anchor_widget)
                    .map(|it| it.rect.x + it.rect.width as i32 / 2)
                    .unwrap_or(bar.bar_rect.x + bar.bar_rect.width as i32 / 2);
                let (px, py) = place(trig_cx - pw / 2, pw, ph);
                let anchor_above = py >= bar.bar_rect.bottom();

                let row_y = py + pad_y;
                let label_rect = PhysicalRect::new(px + pad_x, row_y, label_w as u32, row_h as u32);
                let track_rect = PhysicalRect::new(
                    label_rect.right() + (8.0 * scale).round() as i32,
                    row_y,
                    track_w as u32,
                    row_h as u32,
                );
                let value_rect = PhysicalRect::new(
                    track_rect.right() + (8.0 * scale).round() as i32,
                    row_y,
                    val_w as u32,
                    row_h as u32,
                );

                let mut presets = Vec::new();
                if has_presets {
                    let chip_gap = (6.0 * scale).round() as i32;
                    let inner_w = pw - pad_x * 2;
                    let chip_w = (inner_w - chip_gap * 3) / 4;
                    let cy = row_y + row_h + (8.0 * scale).round() as i32;
                    let defs = [
                        (tr!("直角", "Square"), Some(0)),
                        ("8", Some(8)),
                        ("24", Some(24)),
                        (tr!("胶囊", "Pill"), None),
                    ];
                    for (i, (label, val)) in defs.into_iter().enumerate() {
                        let cx = px + pad_x + i as i32 * (chip_w + chip_gap);
                        presets.push((
                            label,
                            val,
                            PhysicalRect::new(cx, cy, chip_w.max(24) as u32, preset_h as u32),
                        ));
                    }
                }

                let hint_rect = PhysicalRect::new(
                    px + pad_x,
                    row_y + row_h + preset_block_h + (6.0 * scale).round() as i32,
                    (pw - pad_x * 2) as u32,
                    hint_h as u32,
                );

                Some(PopupLayout::Slider {
                    target,
                    rect: PhysicalRect::new(px, py, pw as u32, ph as u32),
                    anchor_x: trig_cx,
                    anchor_above,
                    label_rect,
                    track_rect,
                    value_rect,
                    presets,
                    hint_rect,
                    title,
                    min,
                    max,
                    value,
                })
            }
        }
    }

    pub fn update_slider_from_x(&mut self, target: SliderTarget, x: i32) {
        if target == SliderTarget::MosaicStrength {
            if let Some(bar) = self.style_bar_layout() {
                if let Some(item) = bar
                    .items
                    .iter()
                    .find(|it| it.widget == StyleWidget::InlineMosaicSlider)
                {
                    let t =
                        ((x - item.rect.x) as f32 / item.rect.width.max(1) as f32).clamp(0.0, 1.0);
                    let val = (4.0 + t * 44.0).round() as u32;
                    self.canvas.set_mosaic_strength(val);
                    return;
                }
            }
        }
        if let Some(PopupLayout::Slider {
            track_rect,
            min,
            max,
            ..
        }) = self.popup_layout()
        {
            let t = ((x - track_rect.x) as f32 / track_rect.width.max(1) as f32).clamp(0.0, 1.0);
            let value = min as f32 + t * (max - min) as f32;
            match target {
                SliderTarget::CornerRadius => self.canvas.set_corner_radius(value.round() as u32),
                SliderTarget::MainSize => self.canvas.set_thickness_value(value),
                SliderTarget::MosaicStrength => {
                    self.canvas.set_mosaic_strength(value.round() as u32)
                }
                SliderTarget::WatermarkOpacity => {
                    self.canvas.set_watermark_opacity(value.round() as u32)
                }
                SliderTarget::WatermarkSpacing => {
                    self.canvas.set_watermark_spacing(value.round() as u32)
                }
            }
        }
    }
}
