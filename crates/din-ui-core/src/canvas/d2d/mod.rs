//! Direct2D 矢量与文字标注高精度光栅化引擎。
//!
//! 解决纯软件逐段绘制带来的四大痛点：
//! 1. 实心箭头三角无锯齿（解析覆盖抗锯齿 `FillGeometry`）；
//! 2. 画笔、折线、弯曲箭头与圆角/直角矩形采用单路径 `ID2D1PathGeometry` 一次合成，彻底消除拐点与分段接缝处的透明度叠加黑斑；
//! 3. 手绘画笔采用二次贝塞尔中点平滑，告别快速拖动的折线棱角；
//! 4. 标注文字通过 DirectWrite + Direct2D `PushLayer` 均匀圆角描边直接合成到底图，彻底消除位图膨胀与双重伽马导致的发糊毛边。

mod arrow;
mod scratch;
mod shapes;
mod text;

use self::arrow::draw_arrow_d2d;
use self::scratch::ScratchDib;
use self::shapes::{
    draw_dashed_guide_rect_d2d, draw_pen_smooth_d2d, draw_polyline_d2d, draw_shape_d2d,
    make_stroke_style,
};
use self::text::draw_text_d2d;
use super::draw::{draw_mosaic_annotation, draw_watermark_tile};
use super::{Annotation, AnnotationCanvas, StrokeMode, WHITE};
use crate::text::{create_canvas_text_layout, with_canvas_d2d};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};
use std::cell::RefCell;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

// 保留导入防止未来渐变扩展或编译校验告警
#[allow(dead_code)]
type _UnusedStop = D2D1_GRADIENT_STOP;

thread_local! {
    static SCRATCH_DIB: RefCell<Option<ScratchDib>> = const { RefCell::new(None) };
}

/// 在应用进入托盘空闲态时释放线程级 Direct2D 标注离屏缓冲。
pub fn release_d2d_cache() {
    SCRATCH_DIB.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

#[inline]
fn rgba_to_d2d(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

#[inline]
fn pt_f(p: PhysicalPoint, origin: PhysicalPoint) -> D2D_POINT_2F {
    D2D_POINT_2F {
        x: (p.x - origin.x) as f32 + 0.5,
        y: (p.y - origin.y) as f32 + 0.5,
    }
}

/// 尝试通过 Direct2D + DirectWrite 渲染画布上的全部标注（含马赛克/水印按精确 Z 序穿插合成）。
/// 成功返回 `true`；仅在极端无 Direct2D 环境返回 `false` 以便回退软件渲染。
pub(super) fn render_canvas_d2d(
    canvas: &AnnotationCanvas,
    bgra: &mut [u8],
    width: usize,
    height: usize,
    origin: PhysicalPoint,
    clip: Option<PhysicalRect>,
    watermark_origin: Option<PhysicalPoint>,
) -> bool {
    if width == 0 || height == 0 {
        return true;
    }

    let (rx0, ry0, rw, rh) = if let Some(cl) = clip {
        let x0 = (cl.x - origin.x).clamp(0, width as i32);
        let y0 = (cl.y - origin.y).clamp(0, height as i32);
        let x1 = (cl.right() - origin.x).clamp(x0, width as i32);
        let y1 = (cl.bottom() - origin.y).clamp(y0, height as i32);
        (
            x0 as usize,
            y0 as usize,
            (x1 - x0) as usize,
            (y1 - y0) as usize,
        )
    } else {
        (0, 0, width, height)
    };
    if rw == 0 || rh == 0 {
        return true;
    }

    let sub_origin = PhysicalPoint::new(origin.x + rx0 as i32, origin.y + ry0 as i32);
    let sub_clip = Some(PhysicalRect::new(
        sub_origin.x,
        sub_origin.y,
        rw as u32,
        rh as u32,
    ));

    SCRATCH_DIB.with(|cell| {
        let mut slot = cell.borrow_mut();
        let need_realloc = match slot.as_ref() {
            Some(d) => d.width < rw as i32 || d.height < rh as i32,
            None => true,
        };
        if need_realloc {
            let alloc_w = (rw as i32).max(slot.as_ref().map_or(0, |d| d.width));
            let alloc_h = (rh as i32).max(slot.as_ref().map_or(0, |d| d.height));
            *slot = ScratchDib::new(alloc_w, alloc_h);
        }
        let Some(dib) = slot.as_mut() else {
            return false;
        };

        dib.copy_in(bgra, width, rx0, ry0, rw, rh);

        let bind_rect = RECT {
            left: 0,
            top: 0,
            right: rw as i32,
            bottom: rh as i32,
        };
        let dib_stride = dib.width as usize;
        let dib_dc = dib.mem_dc;

        // 按精确 Z 序合并连续矢量批次送入 Direct2D，遇到像素特效（马赛克/水印）时先结束当前 D2D 批次
        // 并释放 `DWRITE_ENGINE` 借用，避免水印首次生成文字遮罩时触发线程级 RefCell 重入。
        let all_items: Vec<&Annotation> = canvas
            .items
            .iter()
            .filter(|it| !canvas.is_annotation_hidden(it))
            .chain(canvas.draft.iter())
            .collect();
        let mut cursor = 0usize;
        while cursor < all_items.len() {
            match all_items[cursor] {
                Annotation::Mosaic {
                    mode,
                    rect,
                    points,
                    brush_radius,
                    effect,
                    strength,
                } => {
                    draw_mosaic_annotation(
                        *mode,
                        *rect,
                        points,
                        *brush_radius,
                        *effect,
                        *strength,
                        dib.pixels_mut(),
                        dib_stride,
                        rh,
                        sub_origin,
                        sub_clip,
                    );
                    cursor += 1;
                }
                Annotation::Watermark {
                    text,
                    color,
                    font_size,
                    opacity,
                    angle_deg,
                    spacing,
                    offset_x,
                    offset_y,
                } => {
                    draw_watermark_tile(
                        text,
                        *color,
                        *font_size,
                        *opacity,
                        *angle_deg,
                        *spacing,
                        *offset_x,
                        *offset_y,
                        dib.pixels_mut(),
                        dib_stride,
                        rh,
                        sub_origin,
                        sub_clip,
                        watermark_origin,
                    );
                    cursor += 1;
                }
                _ => {
                    let batch_start = cursor;
                    while cursor < all_items.len()
                        && !matches!(
                            all_items[cursor],
                            Annotation::Mosaic { .. } | Annotation::Watermark { .. }
                        )
                    {
                        cursor += 1;
                    }
                    let batch = &all_items[batch_start..cursor];
                    let ok = with_canvas_d2d(|d2d, dwrite, dc_rt, brush, set_text_mode| unsafe {
                        if dc_rt.BindDC(dib_dc, &bind_rect).is_err() {
                            return false;
                        }
                        dc_rt.BeginDraw();
                        dc_rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        for item in batch {
                            draw_vector_item_d2d(
                                item,
                                d2d,
                                dwrite,
                                dc_rt,
                                brush,
                                set_text_mode,
                                sub_origin,
                            );
                        }
                        let _ = dc_rt.EndDraw(None, None);
                        true
                    })
                    .unwrap_or(false);
                    if !ok {
                        return false;
                    }
                }
            }
        }

        let has_overlays = matches!(
            &canvas.draft,
            Some(Annotation::Mosaic {
                mode: StrokeMode::Rect,
                rect,
                ..
            }) if rect.width >= 2 && rect.height >= 2
        ) || canvas.polyline_draft.is_some()
            || canvas.editing_text.is_some()
            || canvas
                .eraser_rect
                .is_some_and(|a| a.width >= 2 && a.height >= 2);

        if has_overlays {
            let ok = with_canvas_d2d(|d2d, dwrite, dc_rt, brush, set_text_mode| unsafe {
                if dc_rt.BindDC(dib_dc, &bind_rect).is_err() {
                    return false;
                }
                dc_rt.BeginDraw();
                dc_rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                if let Some(Annotation::Mosaic {
                    mode: StrokeMode::Rect,
                    rect,
                    ..
                }) = &canvas.draft
                {
                    if rect.width >= 2 && rect.height >= 2 {
                        draw_dashed_guide_rect_d2d(
                            d2d,
                            dc_rt,
                            brush,
                            *rect,
                            Rgba::new(0x25, 0x89, 0xFF, 0xE6),
                            1.5,
                            sub_origin,
                        );
                    }
                }

                if let Some(pd) = &canvas.polyline_draft {
                    if pd.points.len() >= 2 {
                        draw_polyline_d2d(
                            d2d,
                            dc_rt,
                            brush,
                            &pd.points,
                            &[],
                            pd.color,
                            pd.thickness,
                            pd.line_style,
                            sub_origin,
                        );
                    }
                    if let Some(&last) = pd.points.last() {
                        if (pd.preview.x - last.x).abs() >= 2 || (pd.preview.y - last.y).abs() >= 2
                        {
                            let preview_color = Rgba::new(pd.color.r, pd.color.g, pd.color.b, 200);
                            let stroke = make_stroke_style(d2d, pd.line_style, false);
                            brush.SetColor(&rgba_to_d2d(preview_color));
                            dc_rt.DrawLine(
                                pt_f(last, sub_origin),
                                pt_f(pd.preview, sub_origin),
                                brush,
                                pd.thickness,
                                stroke.as_ref(),
                            );
                        }
                    }
                }

                if let Some(edit) = &canvas.editing_text {
                    let display = format!("{}|", edit.text);
                    draw_text_d2d(
                        dwrite,
                        dc_rt,
                        brush,
                        set_text_mode,
                        edit.pos,
                        &display,
                        edit.color,
                        edit.font_size,
                        edit.bold,
                        edit.italic,
                        edit.outline,
                        sub_origin,
                    );
                }

                if let Some(area) = canvas.eraser_rect {
                    if area.width >= 2 && area.height >= 2 {
                        draw_dashed_guide_rect_d2d(
                            d2d,
                            dc_rt,
                            brush,
                            area,
                            Rgba::new(0xFF, 0x3B, 0x30, 0xCC),
                            1.5,
                            sub_origin,
                        );
                    }
                }

                let _ = dc_rt.EndDraw(None, None);
                true
            })
            .unwrap_or(false);
            if !ok {
                return false;
            }
        }

        dib.copy_out(bgra, width, rx0, ry0, rw, rh);
        true
    })
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_vector_item_d2d(
    item: &Annotation,
    d2d: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    dc_rt: &ID2D1DCRenderTarget,
    brush: &ID2D1SolidColorBrush,
    set_text_mode: &dyn Fn(f32),
    origin: PhysicalPoint,
) {
    match item {
        Annotation::Shape {
            kind,
            rect,
            color,
            thickness,
            line_style,
            filled,
            corner_radius,
        } => {
            draw_shape_d2d(
                d2d,
                dc_rt,
                brush,
                *kind,
                *rect,
                *color,
                *thickness,
                *line_style,
                *filled,
                *corner_radius,
                origin,
            );
        }
        Annotation::Arrow {
            start,
            end,
            control,
            color,
            thickness,
            style,
        } => {
            draw_arrow_d2d(
                d2d, dc_rt, brush, *start, *end, *control, *color, *thickness, *style, origin,
            );
        }
        Annotation::Polyline {
            points,
            controls,
            color,
            thickness,
            line_style,
        } => {
            draw_polyline_d2d(
                d2d,
                dc_rt,
                brush,
                points,
                controls,
                *color,
                *thickness,
                *line_style,
                origin,
            );
        }
        Annotation::Pen {
            points,
            color,
            thickness,
            line_style,
        } => {
            draw_pen_smooth_d2d(
                d2d,
                dc_rt,
                brush,
                points,
                *color,
                *thickness,
                *line_style,
                origin,
            );
        }
        Annotation::Step {
            center,
            number,
            format,
            color,
            size,
        } => {
            let radius = *size as f32 * 0.5;
            let cx = (center.x - origin.x) as f32 + 0.5;
            let cy = (center.y - origin.y) as f32 + 0.5;
            let border = (radius * 0.12).clamp(2.0, 4.0);
            brush.SetColor(&rgba_to_d2d(WHITE));
            dc_rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius + border,
                    radiusY: radius + border,
                },
                brush,
            );
            brush.SetColor(&rgba_to_d2d(*color));
            dc_rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                },
                brush,
            );

            let label = format.format_value(*number);
            let text_color = if *color == WHITE {
                Rgba::new(0x1F, 0x23, 0x29, 0xFF)
            } else {
                WHITE
            };
            let char_count = label.chars().count().max(1) as f32;
            let font_px = ((radius * 2.0 * 0.56) / (1.0 + (char_count - 1.0) * 0.32))
                .round()
                .clamp(11.0, 48.0);
            if let Some((layout, left, top, tw, th)) =
                create_canvas_text_layout(dwrite, &label, font_px, true, false)
            {
                set_text_mode(font_px);
                brush.SetColor(&rgba_to_d2d(text_color));
                dc_rt.DrawTextLayout(
                    D2D_POINT_2F {
                        x: (cx - tw * 0.5 - left).round(),
                        y: (cy - th * 0.5 - top).round(),
                    },
                    &layout,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
        Annotation::Text {
            pos,
            text,
            color,
            font_size,
            bold,
            italic,
            outline,
        } => {
            draw_text_d2d(
                dwrite,
                dc_rt,
                brush,
                set_text_mode,
                *pos,
                text,
                *color,
                *font_size,
                *bold,
                *italic,
                *outline,
                origin,
            );
        }
        Annotation::Mosaic { .. } | Annotation::Watermark { .. } => {}
    }
}
