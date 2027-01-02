//! 拼接预览窗。

use crate::surface::Surface;
use crate::theme::{ACCENT, SUCCESS_GREEN};
use din_core::PhysicalRect;
use din_stitch::{ScrollStitcher, StitchDirection};

pub struct PreviewMetrics {
    pub direction: StitchDirection,
    pub x: i32,
    pub y: i32,
    pub bottom_anchor: i32,
    pub width: i32,
    pub height: i32,
    pub max_width: i32,
    pub max_height: i32,
    /// 工作区上边界（含边距），纵向生长时顶边不越过它。
    pub min_y: i32,
}

impl PreviewMetrics {
    /// `work` 是选区所在显示器的工作区：预览停靠与钳制都以它为准，
    /// 副屏负坐标、侧边任务栏下也不会跑回主屏或压住任务栏。
    pub fn compute(
        rect: PhysicalRect,
        direction: StitchDirection,
        scale: f32,
        bar_rect: PhysicalRect,
        work: PhysicalRect,
    ) -> Self {
        let gap = (10.0 * scale).round() as i32;
        let min_x = work.x + 8;
        let min_y = work.y + 8;
        match direction {
            StitchDirection::Vertical => {
                let width = (rect.width as f32 * 0.22)
                    .round()
                    .clamp(150.0 * scale, 220.0 * scale) as i32;

                // 优先停靠在选区左侧底齐，左侧空间不足时自动切到右侧
                let x = if rect.x - gap - width >= min_x {
                    rect.x - gap - width
                } else if rect.right() + gap + width + 8 <= work.right() {
                    rect.right() + gap
                } else if rect.x - work.x > work.right() - rect.right() {
                    min_x
                } else {
                    (work.right() - width - 8).max(min_x)
                };

                let bottom_anchor = rect.bottom().min(work.bottom() - 8);
                let max_height = (rect.height as i32)
                    .min((bottom_anchor - min_y).max(120))
                    .max(120);

                let init_h =
                    ((rect.height as u64 * width as u64) / rect.width.max(1) as u64) as i32;
                let height = init_h.clamp((64.0 * scale).round() as i32, max_height);
                let y = (bottom_anchor - height).max(min_y);

                Self {
                    direction,
                    x,
                    y,
                    bottom_anchor,
                    width,
                    height,
                    max_width: width,
                    max_height,
                    min_y,
                }
            }
            StitchDirection::Horizontal => {
                let height = (rect.height as f32 * 0.22)
                    .round()
                    .clamp(100.0 * scale, 150.0 * scale) as i32;
                let bar_above = bar_rect.y < rect.y;

                // 避开悬浮工具栏：默认停靠在选区正上方，空间不足或工具栏在上方时自动避让至下方
                let y = if !bar_above {
                    if rect.y - gap - height >= min_y {
                        rect.y - gap - height
                    } else if bar_rect.bottom() + gap + height + 8 <= work.bottom() {
                        bar_rect.bottom() + gap
                    } else {
                        min_y
                    }
                } else if rect.bottom() + gap + height + 8 <= work.bottom() {
                    rect.bottom() + gap
                } else if bar_rect.y - gap - height >= min_y {
                    bar_rect.y - gap - height
                } else {
                    (work.bottom() - height - 8).max(min_y)
                };

                let x = rect.x.clamp(min_x, (work.right() - 120 - 8).max(min_x));
                let max_width = (rect.width as i32)
                    .min((work.right() - x - 8).max(120))
                    .max(120);
                let init_w =
                    ((rect.width as u64 * height as u64) / rect.height.max(1) as u64) as i32;
                let width = init_w.clamp((80.0 * scale).round() as i32, max_width);

                Self {
                    direction,
                    x,
                    y,
                    bottom_anchor: y + height,
                    width,
                    height,
                    max_width,
                    max_height: height,
                    min_y,
                }
            }
        }
    }

    pub fn desired_rect(&self, total_w: u32, total_h: u32, scale: f32) -> (i32, i32, i32, i32) {
        match self.direction {
            StitchDirection::Vertical => {
                let scaled_h =
                    ((total_h as u64 * self.width as u64) / total_w.max(1) as u64) as i32;
                let height = scaled_h.clamp((64.0 * scale).round() as i32, self.max_height);
                let top_y = (self.bottom_anchor - height).max(self.min_y);
                (self.x, top_y, self.width, height)
            }
            StitchDirection::Horizontal => {
                let scaled_w =
                    ((total_w as u64 * self.height as u64) / total_h.max(1) as u64) as i32;
                let width = scaled_w.clamp((80.0 * scale).round() as i32, self.max_width);
                (self.x, self.y, width, self.height)
            }
        }
    }

    pub fn max_buffer_bytes(&self) -> usize {
        (self.max_width.max(1) as usize) * (self.max_height.max(1) as usize) * 4
    }
}

/// 画已拼接内容的缩略图，绿框标出当前采集区。`bgra` 须为预览窗口大小。
pub fn rasterize_preview(
    bgra: &mut [u8],
    preview: &PreviewMetrics,
    stitcher: &ScrollStitcher,
    scale: f32,
) {
    let w = preview.width;
    let h = preview.height;
    let border = (2.0 * scale).round().max(2.0) as i32;

    let total_w = stitcher.total_width().max(1) as usize;
    let total_h = stitcher.total_height().max(1) as usize;
    let frame_w = stitcher.frame_width().max(1) as usize;
    let frame_h = stitcher.frame_height().max(1) as usize;

    let (src_axis_start, src_axis_len) = match preview.direction {
        StitchDirection::Vertical => {
            let visible_src_h = ((h as u64 * total_w as u64) / w.max(1) as u64).max(1) as usize;
            if total_h <= visible_src_h {
                (0, total_h)
            } else {
                (total_h - visible_src_h, visible_src_h)
            }
        }
        StitchDirection::Horizontal => {
            let visible_src_w = ((w as u64 * total_h as u64) / h.max(1) as u64).max(1) as usize;
            if total_w <= visible_src_w {
                (0, total_w)
            } else {
                (total_w - visible_src_w, visible_src_w)
            }
        }
    };

    // 铺满纯画面缩略图（无标题栏、无白边）
    stitcher.render_preview_into(
        bgra,
        w as usize,
        0,
        0,
        w as usize,
        h as usize,
        src_axis_start,
        src_axis_len,
    );

    {
        let mut surface = Surface::new(w as usize, h as usize, bgra);
        // 外围蓝色边框（已拼接区域）
        surface.fill_rect(0, 0, w, border, ACCENT);
        surface.fill_rect(0, h - border, w, border, ACCENT);
        surface.fill_rect(0, 0, border, h, ACCENT);
        surface.fill_rect(w - border, 0, border, h, ACCENT);

        // 当前可视采集区绿色高亮框（纵向位于底部，横向位于右侧）
        match preview.direction {
            StitchDirection::Vertical => {
                let cur_h = ((frame_h as u64 * h as u64) / src_axis_len.max(1) as u64)
                    .clamp(border as u64 * 4, h as u64) as i32;
                let cur_y = (h - cur_h).max(0);
                surface.fill_rect(0, cur_y, w, border, SUCCESS_GREEN);
                surface.fill_rect(0, h - border, w, border, SUCCESS_GREEN);
                surface.fill_rect(0, cur_y, border, cur_h, SUCCESS_GREEN);
                surface.fill_rect(w - border, cur_y, border, cur_h, SUCCESS_GREEN);
            }
            StitchDirection::Horizontal => {
                let cur_w = ((frame_w as u64 * w as u64) / src_axis_len.max(1) as u64)
                    .clamp(border as u64 * 4, w as u64) as i32;
                let cur_x = (w - cur_w).max(0);
                surface.fill_rect(cur_x, 0, cur_w, border, SUCCESS_GREEN);
                surface.fill_rect(cur_x, h - border, cur_w, border, SUCCESS_GREEN);
                surface.fill_rect(cur_x, 0, border, h, SUCCESS_GREEN);
                surface.fill_rect(w - border, 0, border, h, SUCCESS_GREEN);
            }
        }
    }
}
