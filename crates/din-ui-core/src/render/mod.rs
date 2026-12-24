//! 截图蒙层合成与增量脏区渲染调度模块。
//!
//! 职责划分：
//! - `mod.rs`：维护显示器原图/压暗底图缓存（[`MonitorCache`]）与跨帧 8 图层增量脏区引擎
//!   （[`render_monitor_incremental`]），通过不动点脏区传播与局部矩形合并，将 4K 拖拽单帧耗时降至亚毫秒级；
//! - [`crate::surface`]：32 位 BGRA 软件像素画布与抗锯齿 SDF 基础绘图原语；
//! - [`toolbar`]：主工具栏、下拉切换菜单、二级样式条、滑块弹层及活动图形/折线控点；
//! - [`color_picker`]：PixPin 风格标注调色板浮窗（SV 方格、色相/透明度滑轨、吸管与格式输入）；
//! - [`overlays`]：选区边框/手柄/尺寸胶囊、自动避让快捷键提示卡、像素放大镜与屏幕像素标尺。

mod backdrop;
mod cache;
mod color_picker;
mod dirty;
mod incremental;
mod overlays;
pub mod panels;
mod toolbar;
mod unmask;

pub use self::cache::{MonitorCache, MonitorRenderState};
use self::color_picker::draw_color_picker;
use self::dirty::{blit_cached_background, push_clamped};
#[cfg(test)]
use self::incremental::render_monitor_incremental;
pub use self::incremental::render_monitor_incremental_with_external_panels;
use self::overlays::{
    draw_magnifier, draw_pixel_ruler, draw_region_frame, draw_shortcut_guide, draw_size_editor,
};
use self::toolbar::{
    draw_active_shape_handles, draw_style_bar, draw_toolbar, draw_toolbar_tooltip_only,
};
use self::unmask::{
    open_veil_under_panel, shadow_bounds, unmask_style_bar_footprints, unmask_toolbar_footprints,
};
pub use crate::icons::draw_toolbar_icon;
use crate::session::CaptureSession;
pub use crate::surface::Surface;
use crate::text::TextRun;
use din_core::{MonitorInfo, PhysicalRect};
pub use overlays::{
    compute_shortcut_guide_layout, draw_shortcut_guide_with_layout, magnifier_panel_rect,
    ShortcutGuideLayout,
};
pub use toolbar::{
    draw_style_bar_only, draw_style_popup, draw_toolbar_bar_only, draw_toolbar_menu_only,
};

/// 增量渲染输出：本帧需要绘制的 GDI 文本列表，以及本帧实际发生像素变化的显示器局部脏区列表。
pub struct RenderOutput {
    pub texts: Vec<TextRun>,
    pub dirty_rects: Vec<PhysicalRect>,
    pub full_redraw: bool,
}

#[cfg(test)]
pub fn render_monitor(
    session: &CaptureSession,
    monitor: &MonitorInfo,
    cache: &MonitorCache,
    dst_bgra: &mut [u8],
) -> Vec<TextRun> {
    render_monitor_inner(session, monitor, cache, dst_bgra, false)
}

fn render_monitor_inner(
    session: &CaptureSession,
    monitor: &MonitorInfo,
    cache: &MonitorCache,
    dst_bgra: &mut [u8],
    external_dkm_panels: bool,
) -> Vec<TextRun> {
    let mb = monitor.bounds;
    let w = mb.width as usize;
    let h = mb.height as usize;
    let scale = monitor.scale_factor().clamp(1.0, 3.0);

    blit_cached_background(session, mb, cache, dst_bgra);

    if let Some(sel) = session.selection {
        session.render_annotations(dst_bgra, mb, sel);
    }

    let curr_highlight = session
        .active_highlight()
        .and_then(|s| s.intersect(&mb))
        .map(|s| PhysicalRect::new(s.x - mb.x, s.y - mb.y, s.width, s.height));

    let mut surface = Surface::new(w, h, dst_bgra).with_unmasked_backdrop(
        &session.snapshot.bgra,
        session.snapshot.width() as usize,
        cache.src_x0,
        cache.src_y0,
        curr_highlight,
    );
    let mut texts = Vec::with_capacity(5);

    if let Some((rect, with_handles)) = session.region_frame() {
        let show_pill = session.size_editor.is_none();
        let badge_highlighted = with_handles && session.hovered_size_badge && show_pill;
        draw_region_frame(
            &mut surface,
            rect,
            mb,
            scale,
            with_handles,
            badge_highlighted,
            show_pill,
            session.cut(),
            &session.region_label(rect),
            &mut texts,
        );
    }
    if session.selection.is_some() {
        draw_active_shape_handles(&mut surface, session, mb, scale, &mut texts);
        if external_dkm_panels {
            unmask_toolbar_footprints(&mut surface, session, mb, scale, curr_highlight);
            draw_toolbar_tooltip_only(&mut surface, session, mb, scale, &mut texts);
            unmask_style_bar_footprints(&mut surface, session, mb, scale, curr_highlight);
        } else {
            draw_toolbar(&mut surface, session, mb, scale, &mut texts);
            draw_style_bar(&mut surface, session, mb, scale, &mut texts);
        }
    }

    if session.show_ruler {
        draw_pixel_ruler(&mut surface, session, mb, scale, &mut texts);
    }

    let magnifier_rect = if session.show_magnifier() && mb.contains(session.cursor) {
        Some(magnifier_panel_rect(session, mb, scale))
    } else {
        None
    };

    if session.show_shortcut_guide() && mb.contains(session.cursor) {
        if external_dkm_panels {
            if let Some(gl) = compute_shortcut_guide_layout(session, mb, scale, magnifier_rect) {
                open_veil_under_panel(
                    &mut surface,
                    gl.panel_rect,
                    crate::theme::ToolbarTheme::for_scale(scale).bar_radius,
                    curr_highlight,
                );
            }
        } else {
            draw_shortcut_guide(&mut surface, session, mb, scale, magnifier_rect, &mut texts);
        }
    }

    if let Some(panel_rect) = magnifier_rect {
        draw_magnifier(&mut surface, session, mb, panel_rect, scale, &mut texts);
    }

    if let Some(picker) = &session.color_picker {
        draw_color_picker(&mut surface, picker, mb, &mut texts);
    }

    if let Some(editor) = &session.size_editor {
        draw_size_editor(&mut surface, editor, mb, &mut texts);
    }

    texts
}

#[cfg(test)]
mod tests;
