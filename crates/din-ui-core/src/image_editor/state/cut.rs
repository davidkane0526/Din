//! 切条与裁切的几何与像素处理。

use super::{EditorTool, ImageEditorDoc, ImageSnapshot, MAX_IMAGE_UNDO};
use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};

/// 条带裁切轴向模式（支持自动方向判断，或显式锁定裁剪行 / 裁剪列）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripAxisMode {
    /// 自动：横向拖拽裁切列、纵向拖拽裁切行；单击时按图像纵横比自动决定。
    Auto,
    /// 裁剪行：强制横向整宽条带（移除选中行并上下无缝拼接）。
    Row,
    /// 裁剪列：强制纵向整高条带（移除选中列并左右无缝拼接）。
    Column,
}

/// 条带裁切方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripOrientation {
    /// 纵向整高条带：移除水平区间 `start..end` 的全部像素列并左右拼接。
    Vertical,
    /// 横向整宽条带：移除垂直区间 `start..end` 的全部像素行并上下拼接。
    Horizontal,
}

/// 待确认的条带裁切选区（图像像素坐标系）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripSelection {
    pub orientation: StripOrientation,
    pub start: i32,
    pub end: i32,
}

impl StripSelection {
    pub fn normalized(self) -> (i32, i32) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }

    pub fn is_valid(self, img_w: u32, img_h: u32) -> bool {
        let limit = match self.orientation {
            StripOrientation::Vertical => img_w as i32,
            StripOrientation::Horizontal => img_h as i32,
        };
        let (a, b) = self.normalized();
        let a = a.clamp(0, limit);
        let b = b.clamp(0, limit);
        let cut = b - a;
        cut >= 4 && (limit - cut) >= 16
    }
}

/// 条带或框选裁剪的拖拽调节控点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropHandle {
    StripStart,
    StripEnd,
    StripMove,
    Move,
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// 从图像中删减一条纵向或横向条带，并将两侧剩余画面无缝拼接为新帧。
pub fn excise_strip(frame: &CapturedFrame, sel: StripSelection) -> Option<CapturedFrame> {
    let w = frame.width() as usize;
    let h = frame.height() as usize;
    if w == 0 || h == 0 || !sel.is_valid(frame.width(), frame.height()) {
        return None;
    }
    let (a, b) = sel.normalized();
    match sel.orientation {
        StripOrientation::Vertical => {
            let x0 = (a.max(0) as usize).min(w);
            let x1 = (b.max(0) as usize).min(w);
            let cut = x1.saturating_sub(x0);
            let new_w = w.checked_sub(cut)?;
            if new_w < 16 {
                return None;
            }
            let mut bgra = Vec::with_capacity(new_w * h * 4);
            let src_stride = w * 4;
            let left_bytes = x0 * 4;
            let right_off = x1 * 4;
            for y in 0..h {
                let row = &frame.bgra[y * src_stride..(y + 1) * src_stride];
                if left_bytes > 0 {
                    bgra.extend_from_slice(&row[..left_bytes]);
                }
                if right_off < src_stride {
                    bgra.extend_from_slice(&row[right_off..]);
                }
            }
            Some(CapturedFrame {
                transparent: frame.transparent,
                bounds: PhysicalRect::new(0, 0, new_w as u32, h as u32),
                bgra,
            })
        }
        StripOrientation::Horizontal => {
            let y0 = (a.max(0) as usize).min(h);
            let y1 = (b.max(0) as usize).min(h);
            let cut = y1.saturating_sub(y0);
            let new_h = h.checked_sub(cut)?;
            if new_h < 16 {
                return None;
            }
            let row_bytes = w * 4;
            let mut bgra = Vec::with_capacity(w * new_h * 4);
            if y0 > 0 {
                bgra.extend_from_slice(&frame.bgra[..y0 * row_bytes]);
            }
            if y1 < h {
                bgra.extend_from_slice(&frame.bgra[y1 * row_bytes..]);
            }
            Some(CapturedFrame {
                transparent: frame.transparent,
                bounds: PhysicalRect::new(0, 0, w as u32, new_h as u32),
                bgra,
            })
        }
    }
}

/// 将图像裁剪为指定的内部像素矩形区域。
pub fn crop_frame(frame: &CapturedFrame, rect: PhysicalRect) -> Option<CapturedFrame> {
    let w = frame.width() as i32;
    let h = frame.height() as i32;
    let x0 = rect.x.clamp(0, w) as usize;
    let y0 = rect.y.clamp(0, h) as usize;
    let x1 = rect.right().clamp(0, w) as usize;
    let y1 = rect.bottom().clamp(0, h) as usize;
    let new_w = x1.saturating_sub(x0);
    let new_h = y1.saturating_sub(y0);
    if new_w < 8 || new_h < 8 {
        return None;
    }
    let src_stride = frame.width() as usize * 4;
    let copy_bytes = new_w * 4;
    let mut bgra = Vec::with_capacity(new_w * new_h * 4);
    for y in y0..y1 {
        let off = y * src_stride + x0 * 4;
        bgra.extend_from_slice(&frame.bgra[off..off + copy_bytes]);
    }
    Some(CapturedFrame {
        transparent: frame.transparent,
        bounds: PhysicalRect::new(0, 0, new_w as u32, new_h as u32),
        bgra,
    })
}

impl ImageEditorDoc {
    /// 切换条带裁切轴向模式（自动 / 裁剪行 / 裁剪列），若当前已有选区则同步按新方向就地重落。
    pub fn set_strip_axis(&mut self, axis: StripAxisMode) {
        self.strip_axis = axis;
        self.select_tool(Some(EditorTool::StripCut));
        if let Some(sel) = self.strip {
            let target_orient = match axis {
                StripAxisMode::Row => Some(StripOrientation::Horizontal),
                StripAxisMode::Column => Some(StripOrientation::Vertical),
                StripAxisMode::Auto => None,
            };
            if let Some(orient) = target_orient {
                if sel.orientation != orient {
                    let center =
                        PhysicalPoint::new(self.width() as i32 / 2, self.height() as i32 / 2);
                    self.select_default_strip_at(center);
                }
            }
        }
    }

    /// 在条带裁切模式下单击画布时，于点击处立即落下一个可拖拽调节边界的默认裁切行或裁切列。
    pub fn select_default_strip_at(&mut self, img_pt: PhysicalPoint) {
        let w = self.width() as i32;
        let h = self.height() as i32;
        let orientation = match self.strip_axis {
            StripAxisMode::Row => StripOrientation::Horizontal,
            StripAxisMode::Column => StripOrientation::Vertical,
            StripAxisMode::Auto => {
                if h >= w {
                    StripOrientation::Horizontal
                } else {
                    StripOrientation::Vertical
                }
            }
        };
        let (limit, center) = match orientation {
            StripOrientation::Vertical => (w, img_pt.x.clamp(0, w)),
            StripOrientation::Horizontal => (h, img_pt.y.clamp(0, h)),
        };
        let max_cut = (limit - 16).max(0);
        if max_cut < 4 {
            return;
        }
        let span = ((limit as f32 * 0.16).round() as i32)
            .clamp(32, 220)
            .min(max_cut)
            .max(4);
        let half = span / 2;
        let start = (center - half).clamp(0, (limit - span).max(0));
        let end = (start + span).min(limit);
        let sel = StripSelection {
            orientation,
            start,
            end,
        };
        if sel.is_valid(self.width(), self.height()) {
            self.strip = Some(sel);
        }
    }

    pub fn cancel_pending_cut(&mut self) -> bool {
        self.strip.take().is_some() | self.crop_rect.take().is_some()
    }

    /// 执行当前待确认的条带裁切或框选裁剪，并将前序图像与矢量标注完整压入撤销栈。
    pub fn apply_pending_cut(&mut self) -> bool {
        let w = self.width();
        let h = self.height();

        enum CutOp {
            Strip(StripSelection),
            Crop(PhysicalRect),
        }

        let op = if let Some(sel) = self.strip.filter(|s| s.is_valid(w, h)) {
            CutOp::Strip(sel)
        } else if let Some(rc) = self.crop_rect.filter(|r| r.width >= 8 && r.height >= 8) {
            CutOp::Crop(rc)
        } else {
            return false;
        };

        self.canvas.commit_text();
        self.canvas.commit_polyline();

        let prev_snapshot = ImageSnapshot {
            frame: self.frame.clone(),
            items: self.canvas.items.clone(),
            next_step: self.canvas.next_step,
        };

        // 先将当前已有矢量标注烘焙到临时帧上，再执行精确像素裁切，确保裁切前标注与图像像素严格对齐。
        let mut baked = self.frame.clone();
        self.canvas.composite_onto_frame(&mut baked);

        let next_frame = match op {
            CutOp::Strip(sel) => excise_strip(&baked, sel),
            CutOp::Crop(rc) => crop_frame(&baked, rc),
        };
        let Some(next_frame) = next_frame else {
            return false;
        };

        if self.image_undo.len() >= MAX_IMAGE_UNDO {
            self.image_undo.remove(0);
        }
        self.image_undo.push(prev_snapshot);
        self.image_redo.clear();

        self.frame = next_frame;
        self.canvas.clear_annotations();
        self.strip = None;
        self.crop_rect = None;
        self.frame_epoch = self.frame_epoch.wrapping_add(1);
        true
    }

    /// 计算悬浮在红色裁切条带或裁剪选区内部的白色圆角「裁剪」确认胶囊按钮位置。
    pub fn cut_confirm_button_rect(
        &self,
        canvas_rect: PhysicalRect,
        scale: f32,
    ) -> Option<PhysicalRect> {
        let w = self.width();
        let h = self.height();
        let (sx, sy, sw, sh) = self.viewport.image_screen_rect(canvas_rect, w, h);
        let btn_w = (92.0 * scale).round() as i32;
        let btn_h = (34.0 * scale).round() as i32;

        let region = if let Some(sel) = self.strip.filter(|s| s.is_valid(w, h)) {
            let (a, b) = sel.normalized();
            match sel.orientation {
                StripOrientation::Vertical => {
                    let x0 = (sx + a as f32 * self.viewport.zoom).round() as i32;
                    let x1 = (sx + b as f32 * self.viewport.zoom).round() as i32;
                    let y0 = sy.round() as i32;
                    let y1 = (sy + sh).round() as i32;
                    PhysicalRect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
                }
                StripOrientation::Horizontal => {
                    let x0 = sx.round() as i32;
                    let x1 = (sx + sw).round() as i32;
                    let y0 = (sy + a as f32 * self.viewport.zoom).round() as i32;
                    let y1 = (sy + b as f32 * self.viewport.zoom).round() as i32;
                    PhysicalRect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
                }
            }
        } else {
            let rc = self.crop_rect.filter(|r| r.width >= 8 && r.height >= 8)?;
            let x0 = (sx + rc.x as f32 * self.viewport.zoom).round() as i32;
            let y0 = (sy + rc.y as f32 * self.viewport.zoom).round() as i32;
            let x1 = (sx + rc.right() as f32 * self.viewport.zoom).round() as i32;
            let y1 = (sy + rc.bottom() as f32 * self.viewport.zoom).round() as i32;
            PhysicalRect::new(x0, y0, (x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32)
        };

        let visible = region.intersect(&canvas_rect)?;
        let cx = visible.x + visible.width as i32 / 2;
        let cy = visible.y + visible.height as i32 / 2;
        let pad = (12.0 * scale).round() as i32;
        let bx = (cx - btn_w / 2).clamp(
            canvas_rect.x + pad,
            (canvas_rect.right() - btn_w - pad).max(canvas_rect.x + pad),
        );
        let by = (cy - btn_h / 2).clamp(
            canvas_rect.y + pad,
            (canvas_rect.bottom() - btn_h - pad).max(canvas_rect.y + pad),
        );
        Some(PhysicalRect::new(bx, by, btn_w as u32, btn_h as u32))
    }

    /// 命中测试条带裁切的左右/上下虚线边界或带内区域，支持拖拽微调裁切范围。
    pub fn hit_strip_handle(
        &self,
        pt: PhysicalPoint,
        canvas_rect: PhysicalRect,
        scale: f32,
    ) -> Option<CropHandle> {
        let sel = self
            .strip
            .filter(|s| s.is_valid(self.width(), self.height()))?;
        let (sx, sy, sw, sh) =
            self.viewport
                .image_screen_rect(canvas_rect, self.width(), self.height());
        let tol = (7.0 * scale).round() as i32;
        let (a, b) = sel.normalized();
        match sel.orientation {
            StripOrientation::Vertical => {
                if (pt.y as f32) < sy - tol as f32 || (pt.y as f32) > sy + sh + tol as f32 {
                    return None;
                }
                let x0 = (sx + a as f32 * self.viewport.zoom).round() as i32;
                let x1 = (sx + b as f32 * self.viewport.zoom).round() as i32;
                if (pt.x - x0).abs() <= tol {
                    Some(CropHandle::StripStart)
                } else if (pt.x - x1).abs() <= tol {
                    Some(CropHandle::StripEnd)
                } else if pt.x > x0 && pt.x < x1 {
                    Some(CropHandle::StripMove)
                } else {
                    None
                }
            }
            StripOrientation::Horizontal => {
                if (pt.x as f32) < sx - tol as f32 || (pt.x as f32) > sx + sw + tol as f32 {
                    return None;
                }
                let y0 = (sy + a as f32 * self.viewport.zoom).round() as i32;
                let y1 = (sy + b as f32 * self.viewport.zoom).round() as i32;
                if (pt.y - y0).abs() <= tol {
                    Some(CropHandle::StripStart)
                } else if (pt.y - y1).abs() <= tol {
                    Some(CropHandle::StripEnd)
                } else if pt.y > y0 && pt.y < y1 {
                    Some(CropHandle::StripMove)
                } else {
                    None
                }
            }
        }
    }

    /// 命中测试框选裁剪的 8 个缩放控点及框内平移区。
    pub fn hit_crop_handle(
        &self,
        pt: PhysicalPoint,
        canvas_rect: PhysicalRect,
        scale: f32,
    ) -> Option<CropHandle> {
        let rc = self.crop_rect.filter(|r| r.width >= 8 && r.height >= 8)?;
        let (x0f, y0f) = self.viewport.image_to_client(
            rc.x as f32,
            rc.y as f32,
            canvas_rect,
            self.width(),
            self.height(),
        );
        let (x1f, y1f) = self.viewport.image_to_client(
            rc.right() as f32,
            rc.bottom() as f32,
            canvas_rect,
            self.width(),
            self.height(),
        );
        let x0 = x0f.round() as i32;
        let y0 = y0f.round() as i32;
        let x1 = x1f.round() as i32;
        let y1 = y1f.round() as i32;
        let tol = (8.0 * scale).round() as i32;

        let near_l = (pt.x - x0).abs() <= tol;
        let near_r = (pt.x - x1).abs() <= tol;
        let near_t = (pt.y - y0).abs() <= tol;
        let near_b = (pt.y - y1).abs() <= tol;
        let in_x = pt.x >= x0 - tol && pt.x <= x1 + tol;
        let in_y = pt.y >= y0 - tol && pt.y <= y1 + tol;

        if near_l && near_t {
            Some(CropHandle::TopLeft)
        } else if near_r && near_t {
            Some(CropHandle::TopRight)
        } else if near_r && near_b {
            Some(CropHandle::BottomRight)
        } else if near_l && near_b {
            Some(CropHandle::BottomLeft)
        } else if near_t && in_x {
            Some(CropHandle::Top)
        } else if near_b && in_x {
            Some(CropHandle::Bottom)
        } else if near_l && in_y {
            Some(CropHandle::Left)
        } else if near_r && in_y {
            Some(CropHandle::Right)
        } else if pt.x > x0 && pt.x < x1 && pt.y > y0 && pt.y < y1 {
            Some(CropHandle::Move)
        } else {
            None
        }
    }
}
