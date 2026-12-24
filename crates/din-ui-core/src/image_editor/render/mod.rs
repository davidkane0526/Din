//! 图像编辑器自绘渲染与布局命中计算。
//!
//! 视觉布局严格对齐轻量现代图像编辑窗口风格：
//! - 顶部白底自定义标题栏：左侧品牌徽标与「图像编辑」，右侧置顶图钉、最小化、关闭；
//! - 中央圆角点阵画布视口：未选中工具时直接拖拽平移与滚轮缩放；选中条带裁切/框选裁剪/矢量标注图标即进入对应编辑态；
//! - 底部状态与工具栏：左侧显示实时缩放比例与像素尺寸，右侧集成条带裁切、框选裁剪、矢量标注、撤销/重做与贴图/保存/复制。

mod cache;
mod chrome;
mod layout;
mod overlays;
mod theme;
mod viewport;

use self::cache::rect_difference;
pub use self::cache::CompositeCache;
use self::chrome::{
    clip_rounded_corners_to_white, draw_annotation_style_bar, draw_chrome_and_toolbar_buttons,
    draw_strip_axis_bar,
};
pub use self::layout::{ControlHit, EditorControl, EditorLayout};
use self::overlays::{draw_rect_crop_overlay, draw_strip_cut_overlay};
pub use self::theme::refresh_editor_theme;
use self::theme::{ed, EdTheme, ED_LIGHT};
use self::viewport::{
    blit_viewport_image, draw_dotted_grid, draw_image_shadow_clipped, viewport_opaque_rect,
};
use super::state::{EditorTool, ImageEditorDoc};
use crate::icons::draw_app_icon;
use crate::paint::PaintTarget;
use crate::surface::Surface;
use crate::text::{TextAlign, TextRun, TextStyle};
use crate::theme::ACCENT;
use crate::widgets::{draw_tooltip_card, measure_tooltip};
use din_core::{tr, trf, PhysicalRect};

thread_local! {
    static ED: std::cell::Cell<EdTheme> = const { std::cell::Cell::new(ED_LIGHT) };
}

/// 编辑器增量重绘范围：拖拽画布时跳过顶栏/底栏与全部矢量图标重绘，保持高帧率。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderScope {
    Full,
    CanvasOnly,
}

/// 将完整或局部图像编辑器帧光栅化到目标缓冲并叠加文字。
#[allow(clippy::too_many_arguments)]
pub fn render_editor(
    target: &mut dyn PaintTarget,
    layout: &EditorLayout,
    doc: &ImageEditorDoc,
    cache: &mut CompositeCache,
    topmost: bool,
    hovered: Option<EditorControl>,
    scope: RenderScope,
) {
    let w = layout.width;
    let h = layout.height;
    let s = layout.scale;
    if w <= 0 || h <= 0 || target.size() != (w, h) {
        return;
    }

    refresh_editor_theme();
    let mut texts = Vec::with_capacity(16);
    {
        let mut surface = Surface::new(w as usize, h as usize, target.pixels_mut());
        rasterize_editor_pixels(
            &mut surface,
            layout,
            doc,
            cache,
            topmost,
            hovered,
            scope,
            &mut texts,
        );
    }

    if !texts.is_empty() {
        target.draw_texts(&texts);
    }

    if scope == RenderScope::Full {
        let tooltip_target = hovered.and_then(|id| {
            let (label, keys) = id.tooltip_parts(topmost)?;
            let hit = layout.hits.iter().find(|h| h.id == id)?;
            Some((hit.rect, label, keys))
        });
        if let Some((btn_rc, label, keys)) = tooltip_target {
            let mut overlay_texts = Vec::with_capacity(4);
            {
                let mut surface = Surface::new(w as usize, h as usize, target.pixels_mut());
                let (tip_w, tip_h, _, _) = measure_tooltip(label, keys, s);
                let gap = (6.0 * s).round() as i32;
                let tx = (btn_rc.x + btn_rc.width as i32 / 2 - tip_w / 2)
                    .clamp(8, (w - tip_w - 8).max(8));
                let ty = if btn_rc.y - gap - tip_h >= 6 {
                    btn_rc.y - gap - tip_h
                } else {
                    (btn_rc.bottom() + gap).min((h - tip_h - 6).max(6))
                };
                let tip_rc = PhysicalRect::new(tx, ty, tip_w as u32, tip_h as u32);
                draw_tooltip_card(
                    &mut surface,
                    tip_rc,
                    label,
                    keys,
                    s,
                    true,
                    &mut overlay_texts,
                );
            }
            if !overlay_texts.is_empty() {
                target.draw_texts(&overlay_texts);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rasterize_editor_pixels(
    surface: &mut Surface<'_>,
    layout: &EditorLayout,
    doc: &ImageEditorDoc,
    cache: &mut CompositeCache,
    topmost: bool,
    hovered: Option<EditorControl>,
    scope: RenderScope,
    texts: &mut Vec<TextRun>,
) {
    let w = layout.width;
    let h = layout.height;
    let s = layout.scale;
    let canvas_rc = layout.canvas_rect;
    let canvas_r = 10.0 * s;

    match scope {
        RenderScope::Full => {
            surface.fill_rect(0, 0, w, h, ed().chrome_bg);
        }
        RenderScope::CanvasOnly => {
            // 先用纯白清理画布框外缘 1px 描边环，防止重复抗锯齿叠加变深。
            let paint_rc = layout.canvas_paint_rect();
            for halo in rect_difference(paint_rc, canvas_rc).into_iter().flatten() {
                surface.fill_rect(
                    halo.x,
                    halo.y,
                    halo.width as i32,
                    halo.height as i32,
                    ed().chrome_bg,
                );
            }
        }
    }

    // 1. 中央圆角点阵画布背景（跳过被不透明图像完全覆盖的内部区域，显著减少大窗过绘）
    let (sx, sy, sw, sh) = doc
        .viewport
        .image_screen_rect(canvas_rc, doc.width(), doc.height());
    let img_screen_rc = PhysicalRect::new(
        sx.floor() as i32,
        sy.floor() as i32,
        sw.ceil().max(1.0) as u32,
        sh.ceil().max(1.0) as u32,
    );
    let opaque_img_vis = viewport_opaque_rect(
        canvas_rc,
        surface.width() as i32,
        surface.height() as i32,
        sx,
        sy,
        sw,
        sh,
        doc.viewport.zoom,
        doc.width() as i32,
        doc.height() as i32,
    );

    if let Some(ov) = opaque_img_vis {
        for strip in rect_difference(canvas_rc, ov).into_iter().flatten() {
            surface.fill_rect(
                strip.x,
                strip.y,
                strip.width as i32,
                strip.height as i32,
                ed().canvas_bg,
            );
        }
    } else {
        surface.fill_rect(
            canvas_rc.x,
            canvas_rc.y,
            canvas_rc.width as i32,
            canvas_rc.height as i32,
            ed().canvas_bg,
        );
    }
    draw_dotted_grid(surface, canvas_rc, opaque_img_vis, s);

    // 2. 图像外投影（仅绘四周外露细条，跳过图像内部）与高质量缩放绘制
    draw_image_shadow_clipped(surface, img_screen_rc, canvas_rc, opaque_img_vis);
    blit_viewport_image(surface, doc, cache, canvas_rc, sx, sy, sw, sh);

    // 3. 条带裁切（红色半透明带 + 虚线边界）或框选裁剪遮罩
    if let Some(sel) = doc
        .strip
        .filter(|st| st.is_valid(doc.width(), doc.height()))
    {
        draw_strip_cut_overlay(
            surface,
            canvas_rc,
            sx,
            sy,
            sw,
            sh,
            doc.viewport.zoom,
            sel,
            s,
        );
    } else if let Some(rc) = doc.crop_rect.filter(|r| r.width >= 8 && r.height >= 8) {
        draw_rect_crop_overlay(surface, canvas_rc, img_screen_rc, doc, rc, s, texts);
    }

    // 4. 清理画布四角外溢像素并描边圆角画布框
    clip_rounded_corners_to_white(surface, canvas_rc, canvas_r);
    surface.stroke_rounded_rect(canvas_rc, canvas_r, 1.0, ed().border);

    // 5. 悬浮白色圆角「裁剪」确认胶囊按钮
    if let Some(cut_hit) = layout
        .hits
        .iter()
        .find(|h| h.id == EditorControl::ConfirmCut)
    {
        let is_hov = hovered == Some(EditorControl::ConfirmCut);
        let pill_r = cut_hit.rect.height as f32 * 0.5;
        surface.draw_soft_shadow(cut_hit.rect, pill_r, (2.5 * s).round() as i32);
        surface.fill_rounded_rect(
            cut_hit.rect,
            pill_r,
            if is_hov { ed().active } else { ed().chrome_bg },
        );
        surface.stroke_rounded_rect(
            cut_hit.rect,
            pill_r,
            1.0,
            if is_hov { ACCENT } else { ed().border },
        );
        texts.push(TextRun {
            x: cut_hit.rect.x,
            y: cut_hit.rect.y,
            width: cut_hit.rect.width as i32,
            height: cut_hit.rect.height as i32,
            text: tr!("裁剪", "Crop").into(),
            style: TextStyle::UiBodySemibold,
            align: TextAlign::Center,
            color: if is_hov { ACCENT } else { ed().icon },
        });
    }

    // 6. 悬浮二级选项条（选中条带裁切或标注工具时展示）
    if let Some(bar_rc) = layout.style_bar_rect {
        match doc.active_tool {
            Some(EditorTool::StripCut) => {
                draw_strip_axis_bar(surface, bar_rc, layout, doc, hovered, texts);
            }
            Some(EditorTool::Annotate(kind)) => {
                draw_annotation_style_bar(surface, bar_rc, layout, doc, kind, hovered, texts);
            }
            Some(EditorTool::RectCrop) | None => {}
        }
    }

    if scope == RenderScope::CanvasOnly {
        return;
    }

    // 7. 顶部自定义白底标题栏（绘制真实 Din 应用图标，与调色板和任务栏统一）
    let pad_x = (14.0 * s).round() as i32;
    let icon_sz = (22.0 * s).round() as i32;
    let icon_rect = PhysicalRect::new(
        pad_x,
        (layout.title_h - icon_sz) / 2,
        icon_sz as u32,
        icon_sz as u32,
    );
    draw_app_icon(surface, icon_rect);

    let title_x = icon_rect.right() + (8.0 * s).round() as i32;
    let title_right = layout
        .hits
        .iter()
        .find(|h| h.id == EditorControl::ToggleTopmost)
        .map(|h| h.rect.x - (10.0 * s).round() as i32)
        .unwrap_or(w - 120);
    texts.push(TextRun {
        x: title_x,
        y: 0,
        width: (title_right - title_x).max(60),
        height: layout.title_h,
        text: tr!("图像编辑", "Image editor").into(),
        style: TextStyle::UiBodySemibold,
        align: TextAlign::LeftEllipsis,
        color: ed().icon,
    });

    // 8. 底部状态信息（缩放比例 + 图像像素尺寸）与工具栏分组分隔线
    let footer_y = h - layout.footer_h;
    let zoom_hit = layout
        .hits
        .iter()
        .find(|hit| hit.id == EditorControl::ZoomReset);
    if let Some(zh) = zoom_hit {
        let z_hov = hovered == Some(EditorControl::ZoomReset);
        if z_hov {
            surface.fill_rounded_rect(zh.rect, 6.0 * s, ed().hover);
        }
        texts.push(TextRun {
            x: zh.rect.x,
            y: footer_y,
            width: zh.rect.width as i32,
            height: layout.footer_h,
            text: trf!("缩放: {}%", "Zoom: {}%", doc.viewport.zoom_percent()),
            style: TextStyle::UiRegular,
            align: TextAlign::Center,
            color: if z_hov { ACCENT } else { ed().text_muted },
        });
        let dim_x = zh.rect.right() + (12.0 * s).round() as i32;
        texts.push(TextRun {
            x: dim_x,
            y: footer_y,
            width: (180.0 * s).round() as i32,
            height: layout.footer_h,
            text: trf!("尺寸: {} x {}", "Size: {} x {}", doc.width(), doc.height()),
            style: TextStyle::UiRegular,
            align: TextAlign::Left,
            color: ed().text_muted,
        });
    }

    let div_y = footer_y + (13.0 * s).round() as i32;
    let div_h = (layout.footer_h - (26.0 * s).round() as i32).max(12);
    for &dx in &layout.dividers {
        surface.fill_rect(dx, div_y, 1, div_h, ed().border);
    }

    // 9. 绘制顶部窗口按钮与底部全部图标按钮
    draw_chrome_and_toolbar_buttons(surface, layout, doc, topmost, hovered);

    // 10. 无边框窗口细外边框（浅色桌面下边界更利落）
    surface.stroke_rounded_rect(
        PhysicalRect::new(0, 0, w as u32, h as u32),
        8.0 * s,
        1.0,
        ed().border,
    );
}

#[cfg(test)]
mod tests;
