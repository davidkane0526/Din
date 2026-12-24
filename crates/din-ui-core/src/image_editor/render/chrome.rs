//! 标题栏、工具栏与样式条。

use super::super::state::{EditorTool, ImageEditorDoc, StripAxisMode};
use super::layout::{EditorControl, EditorLayout};
use super::theme::{ed, icon_color};
use crate::canvas::{MosaicEffect, ShapeKind, StrokeMode, ToolKind};
use crate::icons::{
    draw_crop_icon, draw_minimize_icon, draw_mode_brush_icon, draw_mode_rect_icon, draw_redo_icon,
    draw_shape_ellipse_icon, draw_shape_rect_icon, draw_strip_cut_icon, draw_text_bold_icon,
    draw_toolbar_icon_sized,
};
use crate::session::ToolbarAction;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::{ACCENT, ACCENT_HOVER, DANGER_BTN_HOVER, WHITE};
use din_core::{tr, PhysicalRect};

/// 将画布四角圆弧之外溢出的缩放图像像素重新涂回纯白底，确保圆角画布框边缘严丝合缝。
pub fn clip_rounded_corners_to_white(surface: &mut Surface<'_>, r: PhysicalRect, radius: f32) {
    let corner = (radius.ceil() as i32 + 1)
        .min(r.width as i32 / 2)
        .min(r.height as i32 / 2);
    if corner <= 0 {
        return;
    }
    let cx = r.x as f32 + r.width as f32 * 0.5;
    let cy = r.y as f32 + r.height as f32 * 0.5;
    let hx = r.width as f32 * 0.5 - radius;
    let hy = r.height as f32 * 0.5 - radius;

    for (y_range, x_range) in [
        (r.y..r.y + corner, r.x..r.x + corner),
        (r.y..r.y + corner, r.right() - corner..r.right()),
        (r.bottom() - corner..r.bottom(), r.x..r.x + corner),
        (
            r.bottom() - corner..r.bottom(),
            r.right() - corner..r.right(),
        ),
    ] {
        for py in y_range {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            for px in x_range.clone() {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let ox = dx.max(0.0);
                let oy = dy.max(0.0);
                let dist = (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - radius;
                let outside = (dist + 0.5).clamp(0.0, 1.0);
                if outside > 0.0 {
                    surface.blend_pixel(px, py, ed().chrome_bg, outside);
                }
            }
        }
    }
}

pub fn draw_strip_axis_bar(
    surface: &mut Surface<'_>,
    bar_rc: PhysicalRect,
    layout: &EditorLayout,
    doc: &ImageEditorDoc,
    hovered: Option<EditorControl>,
    texts: &mut Vec<TextRun>,
) {
    let s = layout.scale;
    let radius = bar_rc.height as f32 * 0.5;
    surface.draw_soft_shadow(bar_rc, radius, (2.5 * s).round() as i32);
    surface.fill_rounded_rect(bar_rc, radius, ed().bar_bg);
    surface.stroke_rounded_rect(bar_rc, radius, 1.0, ed().border);

    for hit in &layout.hits {
        let (label, active) = match hit.id {
            EditorControl::StyleStripAuto => {
                (tr!("自动", "Auto"), doc.strip_axis == StripAxisMode::Auto)
            }
            EditorControl::StyleStripRow => {
                (tr!("裁剪行", "Rows"), doc.strip_axis == StripAxisMode::Row)
            }
            EditorControl::StyleStripColumn => (
                tr!("裁剪列", "Columns"),
                doc.strip_axis == StripAxisMode::Column,
            ),
            _ => continue,
        };
        let hov = hovered == Some(hit.id);
        let r = hit.rect.height as f32 * 0.5;
        draw_small_btn_bg(surface, hit.rect, active, hov, r);
        texts.push(TextRun {
            x: hit.rect.x,
            y: hit.rect.y,
            width: hit.rect.width as i32,
            height: hit.rect.height as i32,
            text: label.into(),
            style: TextStyle::UiCaption,
            align: TextAlign::Center,
            color: icon_color(active, false),
        });
    }
}

pub fn draw_annotation_style_bar(
    surface: &mut Surface<'_>,
    bar_rc: PhysicalRect,
    layout: &EditorLayout,
    doc: &ImageEditorDoc,
    kind: ToolKind,
    hovered: Option<EditorControl>,
    texts: &mut Vec<TextRun>,
) {
    let s = layout.scale;
    let radius = 9.0 * s;
    surface.draw_soft_shadow(bar_rc, radius, (2.5 * s).round() as i32);
    surface.fill_rounded_rect(bar_rc, radius, ed().bar_bg);
    surface.stroke_rounded_rect(bar_rc, radius, 1.0, ed().border);

    let btn_r = 5.0 * s;
    let mut minus_rect = None;
    let mut plus_rect = None;

    for hit in &layout.hits {
        let hov = hovered == Some(hit.id);
        let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
        let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;
        match hit.id {
            EditorControl::StyleColor(idx) => {
                let c = doc.canvas.palette[idx];
                let selected = doc.canvas.active_display_color() == c;
                let rad = hit.rect.width as f32 * 0.44;
                if selected {
                    surface.stroke_circle(cx, cy, rad + 2.0 * s, 1.6 * s, ACCENT);
                } else if hov {
                    surface.stroke_circle(cx, cy, rad + 1.5 * s, 1.2 * s, ed().text_hint);
                }
                surface.fill_circle(cx, cy, rad, c);
                if c == WHITE {
                    surface.stroke_circle(cx, cy, rad, 1.0, ed().control_border);
                }
            }
            EditorControl::StyleShapeRect => {
                let active = doc.canvas.shape_kind == ShapeKind::Rect;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                draw_shape_rect_icon(surface, cx, cy, s * 0.85, icon_color(active, false));
            }
            EditorControl::StyleShapeEllipse => {
                let active = doc.canvas.shape_kind == ShapeKind::Ellipse;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                draw_shape_ellipse_icon(surface, cx, cy, s * 0.85, icon_color(active, false));
            }
            EditorControl::StyleShapeFilled => {
                let active = doc.canvas.shape_filled;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                let sz = (11.0 * s).round() as u32;
                let sq = PhysicalRect::new(
                    (cx - sz as f32 * 0.5).round() as i32,
                    (cy - sz as f32 * 0.5).round() as i32,
                    sz,
                    sz,
                );
                let fg = icon_color(active, false);
                if active {
                    surface.fill_rounded_rect(sq, 2.5 * s, fg);
                } else {
                    surface.stroke_rounded_rect(sq, 2.5 * s, 1.5 * s, fg);
                }
            }
            EditorControl::StyleMosaicRect => {
                let active = doc.canvas.mosaic_mode == StrokeMode::Rect;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                draw_mode_rect_icon(surface, cx, cy, s * 0.85, icon_color(active, false));
            }
            EditorControl::StyleMosaicBrush => {
                let active = doc.canvas.mosaic_mode == StrokeMode::Brush;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                draw_mode_brush_icon(surface, cx, cy, s * 0.85, icon_color(active, false));
            }
            EditorControl::StyleMosaicPixelate => {
                let active = doc.canvas.mosaic_effect == MosaicEffect::Pixelate;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                texts.push(TextRun {
                    x: hit.rect.x,
                    y: hit.rect.y,
                    width: hit.rect.width as i32,
                    height: hit.rect.height as i32,
                    text: tr!("马赛克", "Mosaic").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: icon_color(active, false),
                });
            }
            EditorControl::StyleMosaicBlur => {
                let active = doc.canvas.mosaic_effect == MosaicEffect::Blur;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                texts.push(TextRun {
                    x: hit.rect.x,
                    y: hit.rect.y,
                    width: hit.rect.width as i32,
                    height: hit.rect.height as i32,
                    text: tr!("模糊", "Blur").into(),
                    style: TextStyle::UiCaption,
                    align: TextAlign::Center,
                    color: icon_color(active, false),
                });
            }
            EditorControl::StyleTextBold => {
                let active = doc.canvas.text_bold;
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                draw_text_bold_icon(surface, cx, cy, s * 0.85, icon_color(active, false));
            }
            EditorControl::StyleSizeMinus => {
                minus_rect = Some(hit.rect);
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                surface.draw_line_aa(cx - 4.5 * s, cy, cx + 4.5 * s, cy, 1.6 * s, ed().icon);
            }
            EditorControl::StyleSizePlus => {
                plus_rect = Some(hit.rect);
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                surface.draw_line_aa(cx - 4.5 * s, cy, cx + 4.5 * s, cy, 1.6 * s, ed().icon);
                surface.draw_line_aa(cx, cy - 4.5 * s, cx, cy + 4.5 * s, 1.6 * s, ed().icon);
            }
            _ => {}
        }
    }

    if let (Some(mr), Some(pr)) = (minus_rect, plus_rect) {
        let value = if kind == ToolKind::Mosaic {
            doc.canvas.mosaic_strength
        } else {
            doc.canvas.current_size_value()
        };
        texts.push(TextRun {
            x: mr.right(),
            y: bar_rc.y,
            width: (pr.x - mr.right()).max(20),
            height: bar_rc.height as i32,
            text: value.to_string(),
            style: TextStyle::UiSemibold,
            align: TextAlign::Center,
            color: ed().icon,
        });
    }
}

pub fn draw_small_btn_bg(
    surface: &mut Surface<'_>,
    rc: PhysicalRect,
    active: bool,
    hovered: bool,
    radius: f32,
) {
    if active {
        surface.fill_rounded_rect(rc, radius, ed().active);
    } else if hovered {
        surface.fill_rounded_rect(rc, radius, ed().hover);
    }
}

pub fn draw_chrome_and_toolbar_buttons(
    surface: &mut Surface<'_>,
    layout: &EditorLayout,
    doc: &ImageEditorDoc,
    topmost: bool,
    hovered: Option<EditorControl>,
) {
    let s = layout.scale;
    let btn_r = 6.0 * s;
    let icon_box = 18.5 * s;
    let cap_icon_box = 16.0 * s;

    for hit in &layout.hits {
        let hov = hovered == Some(hit.id);
        let cx = hit.rect.x as f32 + hit.rect.width as f32 * 0.5;
        let cy = hit.rect.y as f32 + hit.rect.height as f32 * 0.5;

        match hit.id {
            EditorControl::ToggleTopmost => {
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                let fg = if topmost {
                    if hov {
                        ACCENT_HOVER
                    } else {
                        ACCENT
                    }
                } else if hov {
                    ed().icon
                } else {
                    ed().text_hint
                };
                draw_toolbar_icon_sized(surface, ToolbarAction::Pin, cx, cy, cap_icon_box, fg);
            }
            EditorControl::Minimize => {
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                draw_minimize_icon(
                    surface,
                    cx,
                    cy,
                    cap_icon_box,
                    if hov { ed().icon } else { ed().text_muted },
                );
            }
            EditorControl::Close => {
                if hov {
                    surface.fill_rounded_rect(hit.rect, btn_r, DANGER_BTN_HOVER);
                }
                let fg = if hov { WHITE } else { ed().text_muted };
                draw_toolbar_icon_sized(surface, ToolbarAction::Cancel, cx, cy, cap_icon_box, fg);
            }
            EditorControl::Tool(tool) => {
                let active = doc.active_tool == Some(tool);
                draw_small_btn_bg(surface, hit.rect, active, hov, btn_r);
                let fg = icon_color(active, false);
                match tool {
                    EditorTool::StripCut => draw_strip_cut_icon(surface, cx, cy, icon_box, fg),
                    EditorTool::RectCrop => draw_crop_icon(surface, cx, cy, icon_box, fg),
                    EditorTool::Annotate(kind) => draw_toolbar_icon_sized(
                        surface,
                        ToolbarAction::Tool(kind),
                        cx,
                        cy,
                        icon_box,
                        fg,
                    ),
                }
            }
            EditorControl::Undo => {
                let disabled = !doc.can_undo();
                draw_small_btn_bg(surface, hit.rect, false, hov && !disabled, btn_r);
                let fg = if disabled {
                    ed().icon_disabled
                } else {
                    ed().icon
                };
                draw_toolbar_icon_sized(surface, ToolbarAction::Undo, cx, cy, icon_box, fg);
            }
            EditorControl::Redo => {
                let disabled = !doc.can_redo();
                draw_small_btn_bg(surface, hit.rect, false, hov && !disabled, btn_r);
                let fg = if disabled {
                    ed().icon_disabled
                } else {
                    ed().icon
                };
                draw_redo_icon(surface, cx, cy, icon_box, fg);
            }
            EditorControl::Pin => {
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                draw_toolbar_icon_sized(surface, ToolbarAction::Pin, cx, cy, icon_box, ed().icon);
            }
            EditorControl::Save => {
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                draw_toolbar_icon_sized(surface, ToolbarAction::Save, cx, cy, icon_box, ed().icon);
            }
            EditorControl::Copy => {
                draw_small_btn_bg(surface, hit.rect, false, hov, btn_r);
                draw_toolbar_icon_sized(
                    surface,
                    ToolbarAction::Copy,
                    cx,
                    cy,
                    icon_box,
                    if hov { ACCENT } else { ed().icon },
                );
            }
            _ => {}
        }
    }
}
