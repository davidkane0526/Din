//! 二级样式条。

use super::super::color_picker::draw_swatch_checkerboard;
use super::style_popup::{
    draw_arrow_style_preview, draw_chevron, draw_line_style_preview, draw_slider_track,
    draw_style_popup,
};
use crate::canvas::{ShapeKind, StrokeMode, ToolKind};
use crate::icons::{
    draw_checkmark_icon, draw_corner_radius_icon, draw_line_icon, draw_mode_brush_icon,
    draw_mode_rect_icon, draw_opacity_icon, draw_oval_icon, draw_shape_ellipse_icon,
    draw_shape_rect_icon, draw_spacing_icon, draw_text_bold_icon, draw_text_italic_icon,
    draw_text_outline_icon, draw_thickness_icon,
};
use crate::session::{CaptureSession, SliderTarget, StylePopover, StyleWidget};
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ov, ACCENT, DANGER, WHITE};
use din_core::{tr, PhysicalRect, Rgba};

pub fn draw_style_bar(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    draw_style_bar_only(surface, session, mb, scale, texts);
    draw_style_popup(surface, session, mb, scale, texts);
}

pub fn draw_style_bar_only(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    texts: &mut Vec<TextRun>,
) {
    let Some(layout) = session.style_bar_layout() else {
        return;
    };
    let bar_global = layout.bar_rect;
    if bar_global.intersect(&mb).is_none() {
        return;
    }

    let bar_local = PhysicalRect::new(
        bar_global.x - mb.x,
        bar_global.y - mb.y,
        bar_global.width,
        bar_global.height,
    );
    let radius = 10.0 * scale;
    let swatch_r = 7.0 * scale;

    surface.draw_material_panel(
        bar_local,
        radius,
        (2.5 * scale).round() as i32,
        ov().bg,
        scale,
    );
    surface.stroke_rounded_rect(bar_local, radius, 1.0, ov().border);

    let div_y = bar_local.y + (8.0 * scale).round() as i32;
    let div_h = (bar_local.height as i32 - (16.0 * scale).round() as i32).max(4);
    for dx in layout.dividers {
        surface.fill_rect(dx - mb.x, div_y, 1, div_h, ov().border);
    }

    for item in layout.items {
        let local = PhysicalRect::new(
            item.rect.x - mb.x,
            item.rect.y - mb.y,
            item.rect.width,
            item.rect.height,
        );
        let cx = local.x as f32 + local.width as f32 * 0.5;
        let cy = local.y as f32 + local.height as f32 * 0.5;
        let is_hovered = session.hovered_style == Some(item.widget);

        match item.widget {
            StyleWidget::ShapeRect => {
                let active = session.canvas.shape_kind == ShapeKind::Rect;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_shape_rect_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::ShapeCircle => {
                let active = session.canvas.shape_kind == ShapeKind::Circle;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_shape_ellipse_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::ShapeEllipse => {
                let active = session.canvas.shape_kind == ShapeKind::Ellipse;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_oval_icon(surface, cx, cy, 18.0 * scale, c);
            }
            StyleWidget::ShapeLine => {
                let active = session.canvas.shape_kind == ShapeKind::Line;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_line_icon(surface, cx, cy, 18.0 * scale, c);
            }
            StyleWidget::ShapeFill => {
                let filled = session.canvas.shape_filled;
                let box_sz = (15.0 * scale).round() as u32;
                let bx = local.x + (3.0 * scale).round() as i32;
                let by = local.y + (local.height as i32 - box_sz as i32) / 2;
                let box_rc = PhysicalRect::new(bx, by, box_sz, box_sz);
                if filled {
                    surface.fill_rounded_rect(box_rc, 4.0 * scale, ACCENT);
                    let mcx = bx as f32 + box_sz as f32 * 0.5;
                    let mcy = by as f32 + box_sz as f32 * 0.5;
                    draw_checkmark_icon(surface, mcx, mcy, box_sz as f32 * 0.85, WHITE);
                } else {
                    surface.stroke_rounded_rect(box_rc, 4.0 * scale, 1.4 * scale, ov().grip);
                }
                texts.push(TextRun {
                    x: bx + box_sz as i32 + (4.0 * scale).round() as i32,
                    y: local.y,
                    width: (local.width as i32 - box_sz as i32 - (6.0 * scale).round() as i32)
                        .max(20),
                    height: local.height as i32,
                    text: tr!("填充", "Fill").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Left,
                    color: if filled { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::LineStylePill => {
                surface.fill_rounded_rect(local, local.height as f32 * 0.5, ov().hover);
                draw_line_style_preview(
                    surface,
                    local.x as f32 + 10.0 * scale,
                    local.right() as f32 - 22.0 * scale,
                    cy,
                    session.canvas.line_style,
                    (1.6 * scale).max(1.4),
                    ov().icon,
                );
                draw_chevron(
                    surface,
                    local.right() as f32 - 12.0 * scale,
                    cy,
                    scale,
                    session.style_popover == StylePopover::LineStyle,
                );
            }
            StyleWidget::ArrowStylePill => {
                surface.fill_rounded_rect(local, local.height as f32 * 0.5, ov().hover);
                draw_arrow_style_preview(
                    surface,
                    local.x as f32 + 10.0 * scale,
                    local.right() as f32 - 22.0 * scale,
                    cy,
                    session.canvas.arrow_style,
                    (1.6 * scale).max(1.4),
                    ov().icon,
                );
                draw_chevron(
                    surface,
                    local.right() as f32 - 12.0 * scale,
                    cy,
                    scale,
                    session.style_popover == StylePopover::ArrowStyle,
                );
            }
            StyleWidget::ThicknessBtn => {
                let active = session.style_popover == StylePopover::Slider(SliderTarget::MainSize);
                let icon_color = if active || is_hovered {
                    ACCENT
                } else {
                    ov().icon
                };
                draw_thickness_icon(
                    surface,
                    local.x as f32 + 11.0 * scale,
                    cy,
                    scale,
                    icon_color,
                );
                let vx = local.x + (23.0 * scale).round() as i32;
                let vw = (local.width as i32 - (23.0 * scale).round() as i32).max(26);
                let vrc = PhysicalRect::new(vx, local.y, vw as u32, local.height);
                surface.fill_rounded_rect(
                    vrc,
                    6.0 * scale,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: vrc.x,
                    y: vrc.y,
                    width: vrc.width as i32,
                    height: vrc.height as i32,
                    text: format!("{}", session.canvas.current_size_value()),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::CornerRadiusBtn => {
                let active =
                    session.style_popover == StylePopover::Slider(SliderTarget::CornerRadius);
                let icon_color = if active || is_hovered {
                    ACCENT
                } else {
                    ov().icon
                };
                draw_corner_radius_icon(
                    surface,
                    local.x as f32 + 11.5 * scale,
                    cy,
                    scale,
                    icon_color,
                );
                let vx = local.x + (24.0 * scale).round() as i32;
                let vw = (local.width as i32 - (24.0 * scale).round() as i32).max(28);
                let vrc = PhysicalRect::new(vx, local.y, vw as u32, local.height);
                surface.fill_rounded_rect(
                    vrc,
                    6.0 * scale,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: vrc.x,
                    y: vrc.y,
                    width: vrc.width as i32,
                    height: vrc.height as i32,
                    text: format!("{}", session.canvas.shape_corner_radius),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::TextBold => {
                let active = session.canvas.text_bold;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_text_bold_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::TextItalic => {
                let active = session.canvas.text_italic;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_text_italic_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::TextOutline => {
                let active = session.canvas.text_outline;
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_text_outline_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::FontSizeBtn => {
                let active = session.style_popover == StylePopover::Slider(SliderTarget::MainSize);
                surface.fill_rounded_rect(
                    local,
                    local.height as f32 * 0.5,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: local.x + (4.0 * scale).round() as i32,
                    y: local.y,
                    width: (local.width as i32 - (22.0 * scale).round() as i32).max(24),
                    height: local.height as i32,
                    text: format!("{}", session.canvas.current_size_value()),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
                draw_chevron(
                    surface,
                    local.right() as f32 - 11.0 * scale,
                    cy,
                    scale,
                    active,
                );
            }
            StyleWidget::WatermarkTextPill => {
                let editing = session.canvas.editing_watermark;
                surface.fill_rounded_rect(
                    local,
                    6.0 * scale,
                    if editing {
                        ov().input_bg
                    } else if is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                surface.stroke_rounded_rect(
                    local,
                    6.0 * scale,
                    if editing { 1.4 } else { 1.0 },
                    if editing { ACCENT } else { ov().border },
                );
                let display = if editing {
                    format!("{}|", session.canvas.watermark_text)
                } else if session.canvas.watermark_text.is_empty() {
                    tr!("点击输入水印", "Enter watermark text").into()
                } else {
                    session.canvas.watermark_text.clone()
                };
                texts.push(TextRun {
                    x: local.x + (8.0 * scale).round() as i32,
                    y: local.y,
                    width: (local.width as i32 - (16.0 * scale).round() as i32).max(24),
                    height: local.height as i32,
                    text: display,
                    style: TextStyle::UiCaption,
                    align: TextAlign::LeftEllipsis,
                    color: if session.canvas.watermark_text.is_empty() && !editing {
                        ov().text_hint
                    } else {
                        ov().icon
                    },
                });
            }
            StyleWidget::WatermarkOpacityBtn => {
                let active =
                    session.style_popover == StylePopover::Slider(SliderTarget::WatermarkOpacity);
                let icon_color = if active || is_hovered {
                    ACCENT
                } else {
                    ov().icon
                };
                draw_opacity_icon(
                    surface,
                    local.x as f32 + 11.0 * scale,
                    cy,
                    scale,
                    icon_color,
                );
                let vx = local.x + (23.0 * scale).round() as i32;
                let vw = (local.width as i32 - (23.0 * scale).round() as i32).max(28);
                let vrc = PhysicalRect::new(vx, local.y, vw as u32, local.height);
                surface.fill_rounded_rect(
                    vrc,
                    6.0 * scale,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: vrc.x,
                    y: vrc.y,
                    width: vrc.width as i32,
                    height: vrc.height as i32,
                    text: format!("{}%", session.canvas.watermark_opacity),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::WatermarkAnglePill => {
                surface.fill_rounded_rect(
                    local,
                    local.height as f32 * 0.5,
                    if is_hovered { ov().active } else { ov().hover },
                );
                texts.push(TextRun {
                    x: local.x,
                    y: local.y,
                    width: local.width as i32,
                    height: local.height as i32,
                    text: format!("{}°", session.canvas.watermark_angle),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: if is_hovered { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::WatermarkSpacingBtn => {
                let active =
                    session.style_popover == StylePopover::Slider(SliderTarget::WatermarkSpacing);
                let icon_color = if active || is_hovered {
                    ACCENT
                } else {
                    ov().icon
                };
                draw_spacing_icon(
                    surface,
                    local.x as f32 + 11.0 * scale,
                    cy,
                    scale,
                    icon_color,
                );
                let vx = local.x + (23.0 * scale).round() as i32;
                let vw = (local.width as i32 - (23.0 * scale).round() as i32).max(26);
                let vrc = PhysicalRect::new(vx, local.y, vw as u32, local.height);
                surface.fill_rounded_rect(
                    vrc,
                    6.0 * scale,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: vrc.x,
                    y: vrc.y,
                    width: vrc.width as i32,
                    height: vrc.height as i32,
                    text: format!("{}", session.canvas.watermark_spacing),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::StepPreview => {
                surface.fill_circle(cx, cy, 12.0 * scale, ov().icon);
                texts.push(TextRun {
                    x: local.x,
                    y: local.y,
                    width: local.width as i32,
                    height: local.height as i32,
                    text: session
                        .canvas
                        .step_format
                        .format_value(session.canvas.next_step),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: WHITE,
                });
            }
            StyleWidget::StepInc => {
                if is_hovered {
                    surface.fill_rounded_rect(local, 5.0 * scale, ov().hover);
                }
                draw_chevron(surface, cx, cy, scale, true);
            }
            StyleWidget::StepDec => {
                if is_hovered {
                    surface.fill_rounded_rect(local, 5.0 * scale, ov().hover);
                }
                draw_chevron(surface, cx, cy, scale, false);
            }
            StyleWidget::StepFormatPill => {
                let open = session.style_popover == StylePopover::StepFormat;
                surface.fill_rounded_rect(
                    local,
                    local.height as f32 * 0.5,
                    if open || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: local.x + (6.0 * scale).round() as i32,
                    y: local.y,
                    width: (local.width as i32 - (22.0 * scale).round() as i32).max(28),
                    height: local.height as i32,
                    text: session.canvas.step_format.preview_label().into(),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: ACCENT,
                });
                draw_chevron(
                    surface,
                    local.right() as f32 - 10.0 * scale,
                    cy,
                    scale,
                    open,
                );
            }
            StyleWidget::StepSizeBtn => {
                let active = session.style_popover == StylePopover::Slider(SliderTarget::MainSize);
                let icon_color = if active || is_hovered {
                    ACCENT
                } else {
                    ov().icon
                };
                draw_thickness_icon(
                    surface,
                    local.x as f32 + 11.0 * scale,
                    cy,
                    scale,
                    icon_color,
                );
                let vx = local.x + (23.0 * scale).round() as i32;
                let vw = (local.width as i32 - (23.0 * scale).round() as i32).max(26);
                let vrc = PhysicalRect::new(vx, local.y, vw as u32, local.height);
                surface.fill_rounded_rect(
                    vrc,
                    6.0 * scale,
                    if active || is_hovered {
                        ov().active
                    } else {
                        ov().hover
                    },
                );
                texts.push(TextRun {
                    x: vrc.x,
                    y: vrc.y,
                    width: vrc.width as i32,
                    height: vrc.height as i32,
                    text: format!("{}", session.canvas.step_size),
                    style: TextStyle::UiValue,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::ModeRect => {
                let active = match session.canvas.active_tool {
                    Some(ToolKind::Mosaic) => session.canvas.mosaic_mode == StrokeMode::Rect,
                    Some(ToolKind::Eraser) => session.canvas.eraser_mode == StrokeMode::Rect,
                    _ => false,
                };
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_mode_rect_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::ModeBrush => {
                let active = match session.canvas.active_tool {
                    Some(ToolKind::Mosaic) => session.canvas.mosaic_mode == StrokeMode::Brush,
                    Some(ToolKind::Eraser) => session.canvas.eraser_mode == StrokeMode::Brush,
                    _ => false,
                };
                let c = if active {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().active);
                    ACCENT
                } else {
                    if is_hovered {
                        surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                    }
                    ov().icon
                };
                draw_mode_brush_icon(surface, cx, cy, scale, c);
            }
            StyleWidget::MosaicEffectPill => {
                surface.fill_rounded_rect(local, local.height as f32 * 0.5, ov().hover);
                texts.push(TextRun {
                    x: local.x + (8.0 * scale).round() as i32,
                    y: local.y,
                    width: (local.width as i32 - (24.0 * scale).round() as i32).max(28),
                    height: local.height as i32,
                    text: session.canvas.mosaic_effect.label().into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: ov().icon,
                });
                draw_chevron(
                    surface,
                    local.right() as f32 - 11.0 * scale,
                    cy,
                    scale,
                    session.style_popover == StylePopover::MosaicEffect,
                );
            }
            StyleWidget::InlineMosaicSlider => {
                draw_slider_track(surface, local, scale, 4, 48, session.canvas.mosaic_strength);
            }
            StyleWidget::Keep(keep) => {
                let active = session.keep() == keep;
                if active || is_hovered {
                    let fill = if active { ov().active } else { ov().hover };
                    surface.fill_rounded_rect(local, 6.0 * scale, fill);
                }
                texts.push(TextRun {
                    x: local.x,
                    y: local.y,
                    width: local.width as i32,
                    height: local.height as i32,
                    text: keep.label().into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: if active { ACCENT } else { ov().icon },
                });
            }
            StyleWidget::ClearAllBtn => {
                if is_hovered {
                    surface.fill_rounded_rect(local, 6.0 * scale, ov().hover);
                }
                texts.push(TextRun {
                    x: local.x,
                    y: local.y,
                    width: local.width as i32,
                    height: local.height as i32,
                    text: tr!("全部清除", "Clear all").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: DANGER,
                });
            }
            StyleWidget::ActiveSwatch => {
                let active_color = session.canvas.active_display_color();
                let pad = (3.0 * scale).round() as i32;
                let inner = PhysicalRect::new(
                    local.x + pad,
                    local.y + pad,
                    (local.width as i32 - pad * 2).max(4) as u32,
                    (local.height as i32 - pad * 2).max(4) as u32,
                );
                let inner_r = (swatch_r - 1.5 * scale).max(2.0);
                surface.stroke_rainbow_rounded_rect(
                    local,
                    swatch_r + 1.5 * scale,
                    (2.0 * scale).max(1.8),
                );
                if active_color.a < 255 {
                    draw_swatch_checkerboard(surface, inner, inner_r, scale);
                }
                surface.fill_rounded_rect(inner, inner_r, active_color);
                if active_color == WHITE
                    || (active_color.r > 240 && active_color.g > 240 && active_color.b > 240)
                {
                    surface.stroke_rounded_rect(inner, inner_r, 1.0, ov().border);
                }
            }
            StyleWidget::ColorSwatch(i) => {
                let color = session.canvas.palette[i];
                let hidden = session.canvas.hidden_colors[i];
                if color.a < 255 || hidden {
                    draw_swatch_checkerboard(surface, local, swatch_r, scale);
                }
                let fill = if hidden {
                    Rgba::new(color.r, color.g, color.b, 92)
                } else {
                    color
                };
                surface.fill_rounded_rect(local, swatch_r, fill);
                if hidden || color == WHITE || (color.r > 240 && color.g > 240 && color.b > 240) {
                    surface.stroke_rounded_rect(local, swatch_r, 1.0, ov().border);
                }
                if hidden {
                    let pad = 3.0 * scale;
                    surface.draw_line_aa(
                        local.x as f32 + pad,
                        local.bottom() as f32 - pad,
                        local.right() as f32 - pad,
                        local.y as f32 + pad,
                        (1.6 * scale).max(1.2),
                        ov().icon,
                    );
                }
                if session.canvas.active_display_color() == color {
                    surface.stroke_rounded_rect(local, swatch_r, (1.8 * scale).max(1.5), ACCENT);
                }
            }
        }
    }
}
