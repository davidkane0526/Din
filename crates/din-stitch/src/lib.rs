mod matching;

use self::matching::{
    choose_best_seam, detect_static_bottom, detect_static_top, find_best_vertical_offset,
};
use din_core::{tr, CapturedFrame, PhysicalRect};

/// 长截图拼接方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchDirection {
    /// 纵向向下滚动拼接（默认）。
    Vertical,
    /// 横向向右滚动拼接。
    Horizontal,
}

impl StitchDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vertical => tr!("纵向", "Vertical"),
            Self::Horizontal => tr!("横向", "Horizontal"),
        }
    }
}

/// 单次追加帧的拼接结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchUpdate {
    /// 画面未发生明显滚动
    Unchanged,
    /// 成功拼接新增行（纵向为新增像素行数，横向为新增像素列数）
    Appended { added_rows: u32, total_height: u32 },
    /// 滚动幅度过大或无重叠区域，无法可靠拼接
    NoOverlap,
    /// 帧尺寸与初始选区不一致
    SizeMismatch,
}

/// 纵向 / 横向双模式长截图拼接引擎。
///
/// 横向模式在内部采用零重复转置坐标系：横向向右滚动等价于转置域中的纵向向下滚动，
/// 固定左侧栏/右侧栏自动复用固定顶栏/底栏剥离逻辑，底部横向滚动条自动复用右侧避让逻辑，
/// 导出快照与实时缩略图时再还原至真实宽高坐标。
pub struct ScrollStitcher {
    direction: StitchDirection,
    /// 原始单帧物理宽度
    src_frame_width: u32,
    /// 原始单帧物理高度
    src_frame_height: u32,
    /// 内部规范坐标系宽度（纵向 = 帧宽，横向 = 帧高）
    canonical_width: u32,
    /// 内部规范坐标系单帧长度（纵向 = 帧高，横向 = 帧宽）
    canonical_frame_len: u32,
    /// 拼接主体（不含固定尾栏）
    body: Vec<u8>,
    body_height: u32,
    /// 最近一帧检测到的固定尾栏长度与像素（纵向 = 固定底栏，横向 = 固定右侧栏）
    footer_height: u32,
    footer: Vec<u8>,
    /// 上一帧规范坐标系原始像素，用于与下一帧比对
    last_frame: Vec<u8>,
    /// 已成功拼接的帧数
    stitched_frames: usize,
}

impl ScrollStitcher {
    pub fn new(first_frame: &CapturedFrame) -> Self {
        Self::with_direction(first_frame, StitchDirection::Vertical)
    }

    pub fn with_direction(first_frame: &CapturedFrame, direction: StitchDirection) -> Self {
        let src_w = first_frame.width();
        let src_h = first_frame.height();
        let (canonical_width, canonical_frame_len, canonical) = match direction {
            StitchDirection::Vertical => (src_w, src_h, first_frame.bgra.clone()),
            StitchDirection::Horizontal => (
                src_h,
                src_w,
                transpose_bgra(&first_frame.bgra, src_w as usize, src_h as usize),
            ),
        };
        Self {
            direction,
            src_frame_width: src_w,
            src_frame_height: src_h,
            canonical_width,
            canonical_frame_len,
            body: canonical.clone(),
            body_height: canonical_frame_len,
            footer_height: 0,
            footer: Vec::new(),
            last_frame: canonical,
            stitched_frames: 1,
        }
    }

    pub fn direction(&self) -> StitchDirection {
        self.direction
    }

    pub fn frame_width(&self) -> u32 {
        self.src_frame_width
    }

    pub fn frame_height(&self) -> u32 {
        self.src_frame_height
    }

    /// 导出长图的真实总宽度（纵向为单帧宽度，横向为累计拼接总宽度）。
    pub fn total_width(&self) -> u32 {
        match self.direction {
            StitchDirection::Vertical => self.src_frame_width,
            StitchDirection::Horizontal => self.body_height + self.footer_height,
        }
    }

    /// 导出长图的真实总高度（纵向为累计拼接总高度，横向为单帧高度）。
    pub fn total_height(&self) -> u32 {
        match self.direction {
            StitchDirection::Vertical => self.body_height + self.footer_height,
            StitchDirection::Horizontal => self.src_frame_height,
        }
    }

    /// 兼容旧调用，等价于 [`Self::total_width`]。
    pub fn width(&self) -> u32 {
        self.total_width()
    }

    pub fn stitched_frames(&self) -> usize {
        self.stitched_frames
    }

    /// 传入新一帧画面，按当前方向（纵向向下 / 横向向右）尝试无缝拼接。
    pub fn add_frame(&mut self, frame: &CapturedFrame) -> StitchUpdate {
        if frame.width() != self.src_frame_width || frame.height() != self.src_frame_height {
            return StitchUpdate::SizeMismatch;
        }
        let transposed;
        let curr_bgra: &[u8] = match self.direction {
            StitchDirection::Vertical => &frame.bgra,
            StitchDirection::Horizontal => {
                transposed = transpose_bgra(
                    &frame.bgra,
                    self.src_frame_width as usize,
                    self.src_frame_height as usize,
                );
                &transposed
            }
        };
        self.add_canonical_frame(curr_bgra)
    }

    fn add_canonical_frame(&mut self, curr_bgra: &[u8]) -> StitchUpdate {
        let w = self.canonical_width as usize;
        let h = self.canonical_frame_len as usize;
        if w < 16 || h < 16 {
            return StitchUpdate::NoOverlap;
        }

        // 避开最右侧（纵向为右滚动条，横向为底部横向滚动条）区域
        let x_start = (w / 20).min(12);
        let x_end = if w > 80 { w - 22 } else { w };

        if self.last_frame == curr_bgra {
            return StitchUpdate::Unchanged;
        }

        // 2. 动态识别固定头栏与固定尾栏（连续未变化的起始/末尾条带）
        let max_static = h / 3;
        let static_top =
            detect_static_top(&self.last_frame, curr_bgra, w, max_static, x_start, x_end);
        let static_bottom = detect_static_bottom(
            &self.last_frame,
            curr_bgra,
            w,
            h,
            max_static,
            x_start,
            x_end,
        );

        let active_top = static_top;
        let active_bottom = h.saturating_sub(static_bottom);
        if active_bottom <= active_top + 12 {
            return StitchUpdate::Unchanged;
        }
        let active_h = active_bottom - active_top;

        let max_dy = (active_h * 85 / 100).min(active_h - 12);
        let Some(dy) = find_best_vertical_offset(
            &self.last_frame,
            curr_bgra,
            w,
            active_top,
            active_bottom,
            x_start,
            x_end,
            max_dy,
        ) else {
            return StitchUpdate::Unchanged;
        };

        // 在重叠区内选择两帧高度吻合且优先位于行间空白的接缝行，避开上一帧底边截断字形或局部浮窗残留。
        // 按上一帧的实际尾栏长度定位接缝，即使两帧对白边或固定尾栏的估计不同也不会跳行。
        let row_bytes = w * 4;
        let prev_body_end = h - self.footer_height as usize;
        let overlap_end = active_bottom.min(prev_body_end).saturating_sub(dy);
        if overlap_end <= active_top {
            return StitchUpdate::NoOverlap;
        }
        let seam = choose_best_seam(
            &self.last_frame,
            curr_bgra,
            w,
            active_top,
            overlap_end,
            dy,
            x_start,
            x_end,
        );
        let prev_frame_start = (self.body_height + self.footer_height) as usize - h;
        let keep_rows = prev_frame_start + seam + dy;

        self.body.truncate(keep_rows * row_bytes);
        self.body
            .extend_from_slice(&curr_bgra[seam * row_bytes..active_bottom * row_bytes]);
        self.body_height = (keep_rows + active_bottom - seam) as u32;
        self.footer_height = static_bottom as u32;
        self.footer.clear();
        self.footer
            .extend_from_slice(&curr_bgra[active_bottom * row_bytes..]);

        self.last_frame.copy_from_slice(curr_bgra);
        self.stitched_frames += 1;

        StitchUpdate::Appended {
            added_rows: dy as u32,
            total_height: self.body_height + self.footer_height,
        }
    }

    /// 导出当前拼接结果快照（不消耗拼接器，横向模式自动转置回真实宽高）。
    pub fn snapshot(&self) -> CapturedFrame {
        let canonical_len = self.body_height + self.footer_height;
        let mut canonical = Vec::with_capacity(self.body.len() + self.footer.len());
        canonical.extend_from_slice(&self.body);
        canonical.extend_from_slice(&self.footer);
        match self.direction {
            StitchDirection::Vertical => CapturedFrame {
                transparent: false,
                bounds: PhysicalRect::new(0, 0, self.canonical_width, canonical_len),
                bgra: canonical,
            },
            StitchDirection::Horizontal => {
                let bgra = transpose_bgra(
                    &canonical,
                    self.canonical_width as usize,
                    canonical_len as usize,
                );
                CapturedFrame {
                    transparent: false,
                    bounds: PhysicalRect::new(0, 0, canonical_len, self.canonical_width),
                    bgra,
                }
            }
        }
    }

    /// 按规范行号读取当前长图中的一行 BGRA 像素（零拷贝，供实时缩略图预览采样）。
    fn row_slice(&self, y: usize) -> Option<&[u8]> {
        let row_bytes = self.canonical_width as usize * 4;
        let bh = self.body_height as usize;
        if y < bh {
            self.body.get(y * row_bytes..(y + 1) * row_bytes)
        } else {
            let fy = y - bh;
            if fy < self.footer_height as usize {
                self.footer.get(fy * row_bytes..(fy + 1) * row_bytes)
            } else {
                None
            }
        }
    }

    /// 将当前拼接长图的指定滚动轴视口高质量降采样写入目标 BGRA 缓冲区（兼容纵向与横向缩略图）。
    ///
    /// - 纵向模式：`src_axis_start..src_axis_start + src_axis_len` 为源 Y 范围；
    /// - 横向模式：`src_axis_start..src_axis_start + src_axis_len` 为源 X 范围。
    #[allow(clippy::too_many_arguments)]
    pub fn render_preview_into(
        &self,
        dst: &mut [u8],
        dst_stride_px: usize,
        dst_x: usize,
        dst_y: usize,
        dst_w: usize,
        dst_h: usize,
        src_axis_start: usize,
        src_axis_len: usize,
    ) {
        let canonical_w = self.canonical_width as usize;
        let canonical_len = (self.body_height + self.footer_height) as usize;
        if canonical_w == 0 || canonical_len == 0 || dst_w == 0 || dst_h == 0 || src_axis_len == 0 {
            return;
        }
        let clamped_start = src_axis_start.min(canonical_len.saturating_sub(1));
        let clamped_len = src_axis_len.min(canonical_len - clamped_start).max(1);

        match self.direction {
            StitchDirection::Vertical => {
                for py in 0..dst_h {
                    let sy0 = clamped_start + (py * clamped_len) / dst_h;
                    let sy1 = (clamped_start + ((py + 1) * clamped_len) / dst_h).min(canonical_len);
                    let sy_mid = ((sy0 + sy1) / 2).min(canonical_len - 1);

                    let Some(row0) = self.row_slice(sy0) else {
                        continue;
                    };
                    let row1 = self.row_slice(sy_mid).unwrap_or(row0);

                    let dst_row_off = (dst_y + py) * dst_stride_px * 4;
                    for px in 0..dst_w {
                        let sx0 = (px * canonical_w) / dst_w;
                        let sx1 = (((px + 1) * canonical_w) / dst_w)
                            .saturating_sub(1)
                            .max(sx0)
                            .min(canonical_w - 1);

                        let a = sx0 * 4;
                        let b = sx1 * 4;
                        let out = dst_row_off + (dst_x + px) * 4;
                        if out + 4 <= dst.len() {
                            dst[out] = ((row0[a] as u16
                                + row0[b] as u16
                                + row1[a] as u16
                                + row1[b] as u16)
                                / 4) as u8;
                            dst[out + 1] = ((row0[a + 1] as u16
                                + row0[b + 1] as u16
                                + row1[a + 1] as u16
                                + row1[b + 1] as u16)
                                / 4) as u8;
                            dst[out + 2] = ((row0[a + 2] as u16
                                + row0[b + 2] as u16
                                + row1[a + 2] as u16
                                + row1[b + 2] as u16)
                                / 4) as u8;
                            dst[out + 3] = 255;
                        }
                    }
                }
            }
            StitchDirection::Horizontal => {
                // 在转置域中：规范行号 = 真实 X，规范列号 = 真实 Y。
                for px in 0..dst_w {
                    let sx0 = clamped_start + (px * clamped_len) / dst_w;
                    let sx1 = (clamped_start + ((px + 1) * clamped_len) / dst_w).min(canonical_len);
                    let sx_mid = ((sx0 + sx1) / 2).min(canonical_len - 1);

                    let Some(col0) = self.row_slice(sx0) else {
                        continue;
                    };
                    let col1 = self.row_slice(sx_mid).unwrap_or(col0);

                    for py in 0..dst_h {
                        let sy0 = (py * canonical_w) / dst_h;
                        let sy1 = (((py + 1) * canonical_w) / dst_h)
                            .saturating_sub(1)
                            .max(sy0)
                            .min(canonical_w - 1);

                        let a = sy0 * 4;
                        let b = sy1 * 4;
                        let out = ((dst_y + py) * dst_stride_px + (dst_x + px)) * 4;
                        if out + 4 <= dst.len() {
                            dst[out] = ((col0[a] as u16
                                + col0[b] as u16
                                + col1[a] as u16
                                + col1[b] as u16)
                                / 4) as u8;
                            dst[out + 1] = ((col0[a + 1] as u16
                                + col0[b + 1] as u16
                                + col1[a + 1] as u16
                                + col1[b + 1] as u16)
                                / 4) as u8;
                            dst[out + 2] = ((col0[a + 2] as u16
                                + col0[b + 2] as u16
                                + col1[a + 2] as u16
                                + col1[b + 2] as u16)
                                / 4) as u8;
                            dst[out + 3] = 255;
                        }
                    }
                }
            }
        }
    }
}

/// 将 `w × h` 的 32 位 BGRA 图像转置为 `h × w`（供横向长截图复用同一套纵向核心拼接管线）。
fn transpose_bgra(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_row = y * w;
        for x in 0..w {
            let s = (src_row + x) * 4;
            let d = (x * h + y) * 4;
            dst[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    dst
}

#[cfg(test)]
mod tests;
