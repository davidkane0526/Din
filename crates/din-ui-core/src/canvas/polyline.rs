//! 折线的绘制与编辑。

use super::draw::{dist_to_quad_bezier, quad_bezier_midpoint, snap_45_degrees};
use super::types::{Annotation, PolylineDraft, ToolKind};
use super::AnnotationCanvas;
use din_core::{PhysicalPoint, PhysicalRect};

/// 一圈首尾相接的顶点，和每段的弯曲控制点。
pub type Ring = (Vec<PhysicalPoint>, Vec<Option<PhysicalPoint>>);

/// 首尾是同一点，是一圈闭合的轮廓。
pub fn is_ring(points: &[PhysicalPoint]) -> bool {
    points.len() > 2 && points.first() == points.last()
}

/// 第 `seg` 段中点的拉弯控点。轮廓的拐角处有很多短段，那里不放控点，免得叠成一团。
pub fn bend_handle(
    points: &[PhysicalPoint],
    controls: &[Option<PhysicalPoint>],
    seg: usize,
) -> Option<PhysicalPoint> {
    let (a, b) = (points[seg], points[seg + 1]);
    let ctrl = controls.get(seg).copied().flatten();
    let short = (a.x - b.x).abs().max((a.y - b.y).abs()) < 32;
    if short && is_ring(points) {
        return None;
    }
    Some(quad_bezier_midpoint(a, ctrl, b))
}

impl AnnotationCanvas {
    pub fn is_drawing_polyline(&self) -> bool {
        self.polyline_draft.is_some()
    }

    /// 返回当前工具为折线且刚刚提交的活动折线顶点列表（供画布拖拽微调顶点或整体平移）。
    pub fn active_polyline(&self) -> Option<&[PhysicalPoint]> {
        self.active_polyline_with_controls().map(|(pts, _)| pts)
    }

    /// 返回当前活动折线的顶点与每段可选二次贝塞尔控制点列表。
    pub fn active_polyline_with_controls(
        &self,
    ) -> Option<(&[PhysicalPoint], &[Option<PhysicalPoint>])> {
        let ours = self.active_tool.is_some_and(ToolKind::makes_polyline);
        if !ours || self.polyline_draft.is_some() {
            return None;
        }
        match self.last_drawn_index.and_then(|i| self.items.get(i)) {
            Some(Annotation::Polyline {
                points, controls, ..
            }) if points.len() >= 2 => Some((points.as_slice(), controls.as_slice())),
            _ => None,
        }
    }

    /// 离线多近算抓住了线。描边工具收得紧，小物体里面才点得到。
    pub fn line_grab(&self, thickness: f32, slack: f32) -> f32 {
        if self.active_tool == Some(ToolKind::Trace) {
            thickness * 0.5 + 2.0
        } else {
            (thickness * 0.5 + slack).max(slack + 3.0)
        }
    }

    /// 点击画布上任意已有折线/直线时将其重新选中，并同步样式条颜色、粗细与线型。
    pub fn select_polyline_at(&mut self, pt: PhysicalPoint) -> bool {
        let Some(idx) = self.items.iter().rposition(|item| match item {
            Annotation::Polyline {
                points,
                controls,
                thickness,
                ..
            } => {
                let tol = self.line_grab(*thickness, 8.0);
                points.windows(2).enumerate().any(|(seg_idx, w)| {
                    let ctrl = controls.get(seg_idx).copied().flatten();
                    dist_to_quad_bezier(pt, w[0], ctrl, w[1]) <= tol
                })
            }
            _ => false,
        }) else {
            return false;
        };
        self.last_drawn_index = Some(idx);
        if let Annotation::Polyline {
            color,
            thickness,
            line_style,
            ..
        } = &self.items[idx]
        {
            self.color = *color;
            self.thickness = *thickness;
            self.line_style = *line_style;
        }
        true
    }

    /// 移动一个顶点。`closed` 表示首尾本来就是同一点，要一起动。
    pub fn move_active_polyline_vertex(&mut self, index: usize, pt: PhysicalPoint, closed: bool) {
        self.update_active_polyline_vertex(index, pt);
        let last = self.active_polyline().map_or(0, |p| p.len() - 1);
        if closed && (index == 0 || index == last) {
            self.update_active_polyline_vertex(last - index, pt);
        }
    }

    fn update_active_polyline_vertex(&mut self, index: usize, pt: PhysicalPoint) {
        if let Some(Annotation::Polyline {
            points, controls, ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            if let Some(&old) = points.get(index) {
                let dx = pt.x - old.x;
                let dy = pt.y - old.y;
                points[index] = pt;
                // 移动弯曲折线的端点时同步半幅平移相邻段控制点，保持曲率平滑自然。
                if index > 0 {
                    if let Some(Some(c)) = controls.get_mut(index - 1) {
                        *c = PhysicalPoint::new(c.x + dx / 2, c.y + dy / 2);
                    }
                }
                if let Some(Some(c)) = controls.get_mut(index) {
                    *c = PhysicalPoint::new(c.x + dx / 2, c.y + dy / 2);
                }
            }
        }
    }

    /// 更新当前活动折线第 `seg_index` 段的二次贝塞尔控制点（支持把直线拖拽变为平滑曲线）。
    pub fn update_active_polyline_curve(
        &mut self,
        seg_index: usize,
        control: Option<PhysicalPoint>,
    ) {
        if let Some(Annotation::Polyline {
            points, controls, ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            let seg_count = points.len().saturating_sub(1);
            if controls.len() < seg_count {
                controls.resize(seg_count, None);
            }
            if let Some(slot) = controls.get_mut(seg_index) {
                *slot = control;
            }
        }
    }

    pub fn translate_active_polyline(
        &mut self,
        origin_pts: &[PhysicalPoint],
        origin_controls: &[Option<PhysicalPoint>],
        dx: i32,
        dy: i32,
        bounds: PhysicalRect,
    ) {
        if let Some(Annotation::Polyline {
            points, controls, ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            if points.len() != origin_pts.len() || origin_pts.is_empty() {
                return;
            }
            let min_x = origin_pts.iter().map(|p| p.x).min().unwrap_or(0);
            let max_x = origin_pts.iter().map(|p| p.x).max().unwrap_or(0);
            let min_y = origin_pts.iter().map(|p| p.y).min().unwrap_or(0);
            let max_y = origin_pts.iter().map(|p| p.y).max().unwrap_or(0);
            // 线和选区一样宽时（描边贴着两边）没有余地可移，区间会倒过来。
            let keep = |d: i32, lo: i32, hi: i32| if lo <= hi { d.clamp(lo, hi) } else { 0 };
            let clamped_dx = keep(dx, bounds.x - min_x, (bounds.right() - 1) - max_x);
            let clamped_dy = keep(dy, bounds.y - min_y, (bounds.bottom() - 1) - max_y);
            for (dst, &orig) in points.iter_mut().zip(origin_pts) {
                *dst = PhysicalPoint::new(orig.x + clamped_dx, orig.y + clamped_dy);
            }
            let seg_count = points.len().saturating_sub(1);
            if controls.len() < seg_count {
                controls.resize(seg_count, None);
            }
            for (dst, &orig_c) in controls.iter_mut().zip(origin_controls) {
                *dst = orig_c.map(|c| PhysicalPoint::new(c.x + clamped_dx, c.y + clamped_dy));
            }
        }
    }

    /// 开始或追加折线顶点（参考 PixPin：连续左键定点，支持按住 Shift 45°/正交吸附）。
    pub fn click_polyline_point(&mut self, pt: PhysicalPoint, snap_angle: bool) {
        self.commit_text();
        if let Some(d) = self.polyline_draft.as_mut() {
            let anchor = *d.points.last().unwrap_or(&pt);
            let target = if snap_angle {
                snap_45_degrees(anchor, pt)
            } else {
                pt
            };
            let dx = target.x - anchor.x;
            let dy = target.y - anchor.y;
            if dx * dx + dy * dy >= 9 {
                d.points.push(target);
            }
            d.preview = target;
            d.dragging_segment = true;
            d.drag_start = pt;
        } else {
            self.polyline_draft = Some(PolylineDraft {
                points: vec![pt],
                preview: pt,
                color: self.color,
                thickness: self.thickness,
                line_style: self.line_style,
                dragging_segment: true,
                drag_start: pt,
            });
            self.last_drawn_index = None;
        }
    }

    pub fn update_polyline_preview(&mut self, pt: PhysicalPoint, snap_angle: bool) {
        if let Some(d) = self.polyline_draft.as_mut() {
            if let Some(&anchor) = d.points.last() {
                d.preview = if snap_angle {
                    snap_45_degrees(anchor, pt)
                } else {
                    pt
                };
            }
        }
    }

    /// 松开左键时的分流交互：
    /// - 按压并拖动超过 10px 后松开：落定终点并立即结束提交（不再停留在连续折线预览态）；
    /// - 原地单击松开：保留实时橡皮筋预览，可继续点击无限折角，直至右键/双击/Enter 结束。
    pub fn release_polyline_drag(&mut self, pt: PhysicalPoint, snap_angle: bool) {
        let mut should_commit = false;
        if let Some(d) = self.polyline_draft.as_mut() {
            if let Some(&anchor) = d.points.last() {
                let target = if snap_angle {
                    snap_45_degrees(anchor, pt)
                } else {
                    pt
                };
                d.preview = target;
                if d.dragging_segment {
                    d.dragging_segment = false;
                    let mdx = pt.x - d.drag_start.x;
                    let mdy = pt.y - d.drag_start.y;
                    let adx = target.x - anchor.x;
                    let ady = target.y - anchor.y;
                    if mdx * mdx + mdy * mdy >= 100 && adx * adx + ady * ady >= 16 {
                        d.points.push(target);
                        should_commit = true;
                    }
                }
            }
        }
        if should_commit {
            self.commit_polyline();
        }
    }

    /// 撤回折线绘制中的上一个折点（若仅剩起点则取消草稿）。
    pub fn pop_polyline_vertex(&mut self) -> bool {
        let Some(d) = self.polyline_draft.as_mut() else {
            return false;
        };
        if d.points.len() > 1 {
            d.points.pop();
        } else {
            self.polyline_draft = None;
        }
        true
    }

    /// 结束当前折线绘制并提交为正式标注（不足 2 个顶点时直接丢弃）。
    pub fn commit_polyline(&mut self) -> bool {
        let Some(d) = self.polyline_draft.take() else {
            return false;
        };
        if d.points.len() >= 2 {
            self.redo_stack.clear();
            let seg_count = d.points.len() - 1;
            self.items.push(Annotation::Polyline {
                points: d.points,
                controls: vec![None; seg_count],
                color: d.color,
                thickness: d.thickness,
                line_style: d.line_style,
            });
            self.last_drawn_index = Some(self.items.len() - 1);
            true
        } else {
            false
        }
    }

    /// 加入几圈首尾相接的轮廓，选中其中最大的一圈供继续编辑。
    pub fn push_rings(&mut self, rings: Vec<Ring>) {
        self.redo_stack.clear();
        let mut most = 0;
        for (points, controls) in rings {
            if points.len() > most {
                most = points.len();
                self.last_drawn_index = Some(self.items.len());
            }
            self.items.push(Annotation::Polyline {
                points,
                controls,
                color: self.color,
                thickness: self.thickness,
                line_style: self.line_style,
            });
        }
    }

    pub fn cancel_polyline(&mut self) -> bool {
        self.polyline_draft.take().is_some()
    }
}
