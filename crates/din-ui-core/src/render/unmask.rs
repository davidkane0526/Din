//! 抠除面板底下的压暗遮罩。

use crate::session::CaptureSession;
use crate::surface::Surface;
use din_core::{PhysicalPoint, PhysicalRect};

/// 只在浅色主题下给面板底下的遮罩开口。
///
/// 实测（DKMaterial 亚克力，标准厚度，白色桌面）：浅色玻璃叠在遮罩上亮度从 247 降到 216，明显发灰，
/// 越薄越严重，所以要开口；深色玻璃只是略暗，白字反而更清楚，不开口也就没有边缘露浅的问题。
pub fn open_veil_under_panel(
    surface: &mut Surface<'_>,
    local_rect: PhysicalRect,
    radius: f32,
    curr_highlight: Option<PhysicalRect>,
) {
    if !crate::appearance::active_config().is_dark() {
        unmask_local_rounded_rect(surface, local_rect, radius, curr_highlight);
    }
}

/// 遮罩开口相对面板轮廓的内缩量：轮廓抗锯齿带为 ±0.5px，收进 1px 后两者不再重叠。
pub const UNMASK_INSET_PX: f32 = 1.0;

/// 在全屏遮罩上抠除独立 `DKMaterial` 浮窗底下的黑色压暗层，使原生 GPU 毛玻璃直接采样未压暗原图；
/// 选区内部（`curr_highlight`）保持不动，避免覆盖用户已绘制的标注。
///
/// 开口比面板轮廓收进 [`UNMASK_INSET_PX`]：玻璃轮廓的抗锯齿像素是半透明的，若开口也开到轮廓上，
/// 未压暗的原图会从这圈像素透出来，在圆角处形成浅色边。
pub fn unmask_local_rounded_rect(
    surface: &mut Surface<'_>,
    local_rect: PhysicalRect,
    radius: f32,
    curr_highlight: Option<PhysicalRect>,
) {
    let Some(unmasked) = surface.unmasked_backdrop else {
        return;
    };
    let bounds = PhysicalRect::new(0, 0, surface.width as u32, surface.height as u32);
    let Some(clip) = local_rect.intersect(&bounds) else {
        return;
    };
    let cx = local_rect.x as f32 + local_rect.width as f32 * 0.5;
    let cy = local_rect.y as f32 + local_rect.height as f32 * 0.5;
    let r = radius
        .min(local_rect.width as f32 * 0.5)
        .min(local_rect.height as f32 * 0.5)
        .max(0.0);
    let hx = local_rect.width as f32 * 0.5 - r;
    let hy = local_rect.height as f32 * 0.5 - r;
    let stride = surface.width;
    for y in clip.y..clip.bottom() {
        let dy = (y as f32 + 0.5 - cy).abs();
        let src_y = unmasked.src_y0 + y as usize;
        let dst_row = y as usize * stride;
        let src_row = src_y * unmasked.stride_px;
        for x in clip.x..clip.right() {
            if curr_highlight.is_some_and(|hl| hl.contains(PhysicalPoint::new(x, y))) {
                continue;
            }
            let dx = (x as f32 + 0.5 - cx).abs();
            let d = crate::surface::sd_rounded_box(dx - hx, dy - hy, r) + UNMASK_INSET_PX;
            if d >= 0.5 {
                continue;
            }
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let dst_off = (dst_row + x as usize) * 4;
            let src_off = (src_row + unmasked.src_x0 + x as usize) * 4;
            if src_off + 4 > unmasked.bgra.len() || dst_off + 4 > surface.bgra.len() {
                continue;
            }
            if cov >= 0.999 {
                surface.bgra[dst_off..dst_off + 3]
                    .copy_from_slice(&unmasked.bgra[src_off..src_off + 3]);
                surface.bgra[dst_off + 3] = 255;
            } else {
                let inv = 1.0 - cov;
                for c in 0..3 {
                    let s = unmasked.bgra[src_off + c] as f32;
                    let bg = surface.bgra[dst_off + c] as f32;
                    surface.bgra[dst_off + c] =
                        (s * cov + bg * inv).round().clamp(0.0, 255.0) as u8;
                }
                surface.bgra[dst_off + 3] = 255;
            }
        }
    }
}

pub fn unmask_global_rounded_rect(
    surface: &mut Surface<'_>,
    global_rect: PhysicalRect,
    mb: PhysicalRect,
    radius: f32,
    curr_highlight: Option<PhysicalRect>,
) {
    if global_rect.intersect(&mb).is_none() {
        return;
    }
    let local = PhysicalRect::new(
        global_rect.x - mb.x,
        global_rect.y - mb.y,
        global_rect.width,
        global_rect.height,
    );
    open_veil_under_panel(surface, local, radius, curr_highlight);
}

pub fn unmask_toolbar_footprints(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    curr_highlight: Option<PhysicalRect>,
) {
    if let Some(layout) = session.toolbar_layout() {
        let radius = crate::theme::ToolbarTheme::for_scale(scale).bar_radius;
        unmask_global_rounded_rect(surface, layout.bar_rect, mb, radius, curr_highlight);
    }
    if let Some(menu) = session.shape_menu_layout() {
        unmask_global_rounded_rect(surface, menu.rect, mb, 12.0 * scale, curr_highlight);
    } else if let Some(menu) = session.toolbar_menu_layout() {
        unmask_global_rounded_rect(surface, menu.rect, mb, 12.0 * scale, curr_highlight);
    } else if let Some(qr) = session.qr_menu_layout() {
        unmask_global_rounded_rect(surface, qr.rect, mb, 11.0 * scale, curr_highlight);
    }
}

pub fn unmask_style_bar_footprints(
    surface: &mut Surface<'_>,
    session: &CaptureSession,
    mb: PhysicalRect,
    scale: f32,
    curr_highlight: Option<PhysicalRect>,
) {
    if let Some(layout) = session.style_bar_layout() {
        unmask_global_rounded_rect(surface, layout.bar_rect, mb, 10.0 * scale, curr_highlight);
    }
    if let Some(pop) = session.popup_layout() {
        unmask_global_rounded_rect(surface, pop.rect(), mb, 10.0 * scale, curr_highlight);
    }
}

#[inline]
pub fn shadow_bounds(r: PhysicalRect, offset_y: i32) -> PhysicalRect {
    let reach = crate::surface::shadow_reach(offset_y);
    let left = r.x - reach;
    let top = r.y - reach / 2 - 1;
    let right = r.right() + reach;
    let bottom = r.bottom() + offset_y.max(0) + reach;
    PhysicalRect::new(
        left,
        top,
        (right - left).max(0) as u32,
        (bottom - top).max(0) as u32,
    )
}
