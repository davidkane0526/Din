//! 鼠标位置命中了什么。

use super::types::{ArrowHit, HitTarget, PolylineHit, ResizeHandle, ShapeHit, HANDLE_HIT_RADIUS};
use super::CaptureSession;
use crate::canvas::ShapeKind;
use din_core::PhysicalPoint;

impl CaptureSession {
    pub fn hit_test(&self, pt: PhysicalPoint) -> HitTarget {
        let Some(sel) = self.selection else {
            return HitTarget::Outside;
        };

        if self.pin_image_bounds.is_none() && self.cut().is_none() {
            for handle in ResizeHandle::ALL {
                let hp = handle.position_on(sel);
                if (pt.x - hp.x).abs() <= HANDLE_HIT_RADIUS
                    && (pt.y - hp.y).abs() <= HANDLE_HIT_RADIUS
                {
                    return HitTarget::Handle(handle);
                }
            }
        }

        let more = self
            .kept_area()
            .filter(|_| self.canvas.active_tool.is_some());
        if sel.contains(pt) || more.is_some_and(|area| area.contains(pt)) {
            HitTarget::Inside
        } else {
            HitTarget::Outside
        }
    }

    /// 返回当前活动矩形右上角内侧的画布圆角拖拽控点坐标（矩形过小时不显示）。
    pub fn active_shape_corner_handle(&self) -> Option<PhysicalPoint> {
        let (kind, rect, corner_radius) = self.canvas.active_shape()?;
        if kind != ShapeKind::Rect || rect.width < 32 || rect.height < 32 {
            return None;
        }
        let scale = self
            .monitor_for(PhysicalPoint::new(rect.x, rect.y))
            .map(|m| m.scale_factor().clamp(1.0, 3.0))
            .unwrap_or(1.0);
        let max_r = (rect.width.min(rect.height) as f32 * 0.5).max(1.0);
        let eff_r = corner_radius.min(max_r);
        let min_inset = (13.0 * scale).min(rect.width as f32 * 0.35);
        let hx = (rect.right() as f32 - eff_r.max(min_inset))
            .max(rect.x as f32 + rect.width as f32 * 0.5)
            .round() as i32;
        let hy = (rect.y as f32 + (13.0 * scale).min(rect.height as f32 * 0.35)).round() as i32;
        Some(PhysicalPoint::new(hx, hy))
    }

    /// 命中检测当前活动图形的圆角控点、8 方向缩放控点或图形内部移动区域。
    pub fn hit_active_shape(&self, pt: PhysicalPoint) -> Option<ShapeHit> {
        if self.pin_image_bounds.is_some() && self.hit_test(pt) == HitTarget::Outside {
            return None;
        }
        let (_, rect, _) = self.canvas.active_shape()?;
        if let Some(cp) = self.active_shape_corner_handle() {
            let dx = pt.x - cp.x;
            let dy = pt.y - cp.y;
            if dx * dx + dy * dy <= 10 * 10 {
                return Some(ShapeHit::CornerRadius);
            }
        }
        for handle in ResizeHandle::ALL {
            let hp = handle.position_on(rect);
            if (pt.x - hp.x).abs() <= HANDLE_HIT_RADIUS && (pt.y - hp.y).abs() <= HANDLE_HIT_RADIUS
            {
                return Some(ShapeHit::Handle(handle));
            }
        }
        rect.contains(pt).then_some(ShapeHit::Inside)
    }

    /// 命中检测当前活动框选马赛克的 8 方向缩放控点或矩形内部移动区域。
    pub fn hit_active_mosaic_rect(&self, pt: PhysicalPoint) -> Option<ShapeHit> {
        if self.pin_image_bounds.is_some() && self.hit_test(pt) == HitTarget::Outside {
            return None;
        }
        let rect = self.canvas.active_mosaic_rect()?;
        for handle in ResizeHandle::ALL {
            let hp = handle.position_on(rect);
            if (pt.x - hp.x).abs() <= HANDLE_HIT_RADIUS && (pt.y - hp.y).abs() <= HANDLE_HIT_RADIUS
            {
                return Some(ShapeHit::Handle(handle));
            }
        }
        rect.contains(pt).then_some(ShapeHit::Inside)
    }

    /// 命中检测当前活动箭头的起点、终点、中点曲线控点或箭身主体。
    pub fn hit_active_arrow(&self, pt: PhysicalPoint) -> Option<ArrowHit> {
        if self.pin_image_bounds.is_some() && self.hit_test(pt) == HitTarget::Outside {
            return None;
        }
        let (start, end, control) = self.canvas.active_arrow()?;
        if (pt.x - start.x).abs() <= HANDLE_HIT_RADIUS
            && (pt.y - start.y).abs() <= HANDLE_HIT_RADIUS
        {
            return Some(ArrowHit::Start);
        }
        if (pt.x - end.x).abs() <= HANDLE_HIT_RADIUS && (pt.y - end.y).abs() <= HANDLE_HIT_RADIUS {
            return Some(ArrowHit::End);
        }
        let mid = crate::canvas::quad_bezier_midpoint(start, control, end);
        let dx = pt.x - mid.x;
        let dy = pt.y - mid.y;
        if dx * dx + dy * dy <= 10 * 10 {
            return Some(ArrowHit::CurveControl);
        }
        let tol = (self.canvas.thickness * 0.5 + 8.0).max(10.0);
        if crate::canvas::dist_to_quad_bezier(pt, start, control, end) <= tol {
            return Some(ArrowHit::Shaft);
        }
        None
    }

    /// 命中检测当前活动折线的顶点控点、线段中点弯曲控点或线段主体（供二次拖拽微调折点/拉弯/整体移动）。
    pub fn hit_active_polyline(&self, pt: PhysicalPoint) -> Option<PolylineHit> {
        if self.pin_image_bounds.is_some() && self.hit_test(pt) == HitTarget::Outside {
            return None;
        }
        let (pts, controls) = self.canvas.active_polyline_with_controls()?;
        for (i, &v) in pts.iter().enumerate() {
            if (pt.x - v.x).abs() <= HANDLE_HIT_RADIUS && (pt.y - v.y).abs() <= HANDLE_HIT_RADIUS {
                return Some(PolylineHit::Vertex(i));
            }
        }
        for seg_idx in 0..pts.len() - 1 {
            let Some(mid) = crate::canvas::bend_handle(pts, controls, seg_idx) else {
                continue;
            };
            let dx = pt.x - mid.x;
            let dy = pt.y - mid.y;
            if dx * dx + dy * dy <= 10 * 10 {
                return Some(PolylineHit::CurveControl(seg_idx));
            }
        }
        let tol = self.canvas.line_grab(self.canvas.thickness, 6.0);
        for (seg_idx, w) in pts.windows(2).enumerate() {
            let ctrl = controls.get(seg_idx).copied().flatten();
            if crate::canvas::dist_to_quad_bezier(pt, w[0], ctrl, w[1]) <= tol {
                return Some(PolylineHit::Segment);
            }
        }
        None
    }
}
