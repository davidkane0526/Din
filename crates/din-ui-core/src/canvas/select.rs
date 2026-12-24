//! 选中并调整已有的图形、箭头与马赛克。

use super::draw::dist_to_quad_bezier;
use super::draw::dist_to_segment;
use super::types::{Annotation, ShapeKind, StrokeMode, ToolKind};
use super::AnnotationCanvas;
use din_core::{PhysicalPoint, PhysicalRect};

/// 判断点击是否命中已有图形以触发二次选中编辑：
/// 实心图形与紧凑图形命中内部即可选中，大型空心框仅命中边框附近（保留在其内部嵌套画新图形的能力）。
pub fn shape_hit_for_select(
    kind: ShapeKind,
    rect: PhysicalRect,
    thickness: f32,
    filled: bool,
    pt: PhysicalPoint,
) -> bool {
    let tol = (thickness * 0.5 + 10.0).max(12.0);
    let pad = tol.ceil() as i32;
    if pt.x < rect.x - pad
        || pt.x > rect.right() + pad
        || pt.y < rect.y - pad
        || pt.y > rect.bottom() + pad
    {
        return false;
    }
    let compact = rect.width <= 120 && rect.height <= 120;
    match kind {
        ShapeKind::Rect => {
            if filled || compact {
                return rect.contains(pt);
            }
            let tl = PhysicalPoint::new(rect.x, rect.y);
            let tr = PhysicalPoint::new(rect.right(), rect.y);
            let br = PhysicalPoint::new(rect.right(), rect.bottom());
            let bl = PhysicalPoint::new(rect.x, rect.bottom());
            dist_to_segment(pt, tl, tr) <= tol
                || dist_to_segment(pt, tr, br) <= tol
                || dist_to_segment(pt, br, bl) <= tol
                || dist_to_segment(pt, bl, tl) <= tol
        }
        ShapeKind::Ellipse | ShapeKind::Circle => {
            let rx = (rect.width as f32 * 0.5).max(1.0);
            let ry = (rect.height as f32 * 0.5).max(1.0);
            let cx = rect.x as f32 + rx;
            let cy = rect.y as f32 + ry;
            let nx = (pt.x as f32 - cx) / rx;
            let ny = (pt.y as f32 - cy) / ry;
            let norm = nx.hypot(ny);
            if filled || compact {
                return norm <= 1.05;
            }
            if norm < 1e-4 {
                return false;
            }
            let gx = nx / rx;
            let gy = ny / ry;
            let dist = ((norm - 1.0) / gx.hypot(gy)).abs();
            dist <= tol
        }
        ShapeKind::Line => {
            let tl = PhysicalPoint::new(rect.x, rect.y);
            let br = PhysicalPoint::new(rect.right(), rect.bottom());
            dist_to_segment(pt, tl, br) <= tol
        }
    }
}

impl AnnotationCanvas {
    /// 返回当前工具为图形且刚刚绘制的活动图形（用于叠加 8 点缩放控点与画布内圆角拖拽控点）。
    pub fn active_shape(&self) -> Option<(ShapeKind, PhysicalRect, f32)> {
        if self.active_tool != Some(ToolKind::Shape) || self.draft.is_some() {
            return None;
        }
        match self.last_drawn_index.and_then(|i| self.items.get(i)) {
            Some(Annotation::Shape {
                kind,
                rect,
                corner_radius,
                ..
            }) => Some((*kind, *rect, *corner_radius)),
            _ => None,
        }
    }

    /// 更新当前活动图形的外接矩形（供画布拖拽移动或 8 点控点缩放）。
    pub fn update_active_shape_rect(&mut self, next_rect: PhysicalRect) {
        if let Some(Annotation::Shape { rect, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *rect = next_rect;
        }
    }

    /// 点击画布上任意已有形状（实心/紧凑图形命中内部，大型空心框命中边框附近）将其重新选中并同步样式。
    pub fn select_shape_at(&mut self, pt: PhysicalPoint) -> Option<PhysicalRect> {
        let idx = self.items.iter().rposition(|item| match item {
            Annotation::Shape {
                kind,
                rect,
                thickness,
                filled,
                ..
            } => shape_hit_for_select(*kind, *rect, *thickness, *filled, pt),
            _ => false,
        })?;
        self.last_drawn_index = Some(idx);
        if let Annotation::Shape {
            kind,
            rect,
            color,
            thickness,
            line_style,
            filled,
            corner_radius,
        } = &self.items[idx]
        {
            self.shape_kind = *kind;
            self.color = *color;
            self.thickness = *thickness;
            self.line_style = *line_style;
            self.shape_filled = *filled;
            self.shape_corner_radius = corner_radius.round().clamp(0.0, 200.0) as u32;
            return Some(*rect);
        }
        None
    }

    /// 返回当前活动箭头的起点、终点与可选二次贝塞尔曲线控制点（供画布拖拽端点/拉弯/平移）。
    pub fn active_arrow(&self) -> Option<(PhysicalPoint, PhysicalPoint, Option<PhysicalPoint>)> {
        if self.active_tool != Some(ToolKind::Arrow) || self.draft.is_some() {
            return None;
        }
        match self.last_drawn_index.and_then(|i| self.items.get(i)) {
            Some(Annotation::Arrow {
                start,
                end,
                control,
                ..
            }) => Some((*start, *end, *control)),
            _ => None,
        }
    }

    /// 点击画布上任意已有箭头时将其重新选中，并同步样式条参数（箭头样式、颜色、粗细）。
    pub fn select_arrow_at(
        &mut self,
        pt: PhysicalPoint,
    ) -> Option<(PhysicalPoint, PhysicalPoint, Option<PhysicalPoint>)> {
        let idx = self.items.iter().rposition(|item| match item {
            Annotation::Arrow {
                start,
                end,
                control,
                thickness,
                ..
            } => {
                let tol = (*thickness * 0.5 + 9.0).max(12.0);
                dist_to_quad_bezier(pt, *start, *control, *end) <= tol
            }
            _ => false,
        })?;
        self.last_drawn_index = Some(idx);
        if let Annotation::Arrow {
            start,
            end,
            control,
            color,
            thickness,
            style,
        } = &self.items[idx]
        {
            self.color = *color;
            self.thickness = *thickness;
            self.arrow_style = *style;
            return Some((*start, *end, *control));
        }
        None
    }

    /// 更新当前活动箭头的起点、终点与可选曲线控制点。
    pub fn update_active_arrow(
        &mut self,
        next_start: PhysicalPoint,
        next_end: PhysicalPoint,
        next_control: Option<PhysicalPoint>,
    ) {
        if let Some(Annotation::Arrow {
            start,
            end,
            control,
            ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *start = next_start;
            *end = next_end;
            *control = next_control;
        }
    }

    /// 返回当前活动矩形马赛克区域（用于绘制虚线框线与 8 点缩放控点）。
    pub fn active_mosaic_rect(&self) -> Option<PhysicalRect> {
        if self.active_tool != Some(ToolKind::Mosaic)
            || self.mosaic_mode != StrokeMode::Rect
            || self.draft.is_some()
        {
            return None;
        }
        match self.last_drawn_index.and_then(|i| self.items.get(i)) {
            Some(Annotation::Mosaic {
                mode: StrokeMode::Rect,
                rect,
                ..
            }) => Some(*rect),
            _ => None,
        }
    }

    /// 点击已有框选马赛克区域时将其重新选中并同步样式条参数，便于二次移动或缩放打码区。
    pub fn select_mosaic_rect_at(&mut self, pt: PhysicalPoint) -> Option<PhysicalRect> {
        let idx = self.items.iter().rposition(|item| match item {
            Annotation::Mosaic {
                mode: StrokeMode::Rect,
                rect,
                ..
            } => rect.contains(pt),
            _ => false,
        })?;
        self.last_drawn_index = Some(idx);
        if let Annotation::Mosaic {
            rect,
            effect,
            strength,
            ..
        } = &self.items[idx]
        {
            self.mosaic_effect = *effect;
            self.mosaic_strength = *strength;
            return Some(*rect);
        }
        None
    }

    /// 更新当前活动框选马赛克的矩形范围。
    pub fn update_active_mosaic_rect(&mut self, next_rect: PhysicalRect) {
        if let Some(Annotation::Mosaic {
            mode: StrokeMode::Rect,
            rect,
            ..
        }) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *rect = next_rect;
        }
    }
}
