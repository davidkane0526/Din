//! 颜色、粗细与各工具的样式。

use super::types::{
    Annotation, ArrowStyle, LineStyle, MosaicEffect, ShapeKind, StepFormat, ToolKind,
};
use super::AnnotationCanvas;
use din_core::Rgba;

impl AnnotationCanvas {
    pub fn active_display_color(&self) -> Rgba {
        if self.active_tool == Some(ToolKind::Watermark) {
            self.watermark_color
        } else {
            self.color
        }
    }

    pub fn current_size_value(&self) -> u32 {
        match self.active_tool {
            Some(ToolKind::Text) => self.text_size,
            Some(ToolKind::Watermark) => self.watermark_size,
            Some(ToolKind::Step) => self.step_size,
            Some(ToolKind::Mosaic) => self.mosaic_brush_size,
            Some(ToolKind::Eraser) => self.eraser_size,
            _ => self.thickness.round() as u32,
        }
    }

    pub fn set_shape_kind(&mut self, kind: ShapeKind) {
        self.shape_kind = kind;
        if let Some(Annotation::Shape { kind: k, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *k = kind;
        }
    }

    pub fn toggle_shape_filled(&mut self) {
        self.shape_filled = !self.shape_filled;
        if let Some(Annotation::Shape { filled, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *filled = self.shape_filled;
        }
    }

    pub fn set_corner_radius(&mut self, value: u32) {
        let next = value.min(200);
        self.shape_corner_radius = next;
        if let Some(Annotation::Shape { corner_radius, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *corner_radius = next as f32;
        }
    }

    /// 将圆角调整为当前矩形的最大胶囊半径（无活动矩形时取 100）。
    pub fn set_corner_radius_full(&mut self) {
        let full = self
            .active_shape()
            .filter(|(kind, _, _)| *kind == ShapeKind::Rect)
            .map(|(_, rect, _)| (rect.width.min(rect.height) / 2).clamp(1, 200))
            .unwrap_or(100);
        self.set_corner_radius(full);
    }

    /// 滚轮平滑调整圆角半径，并同步更新刚刚绘制的矩形。
    pub fn adjust_corner_radius(&mut self, delta: i32) -> bool {
        let cur = self.shape_corner_radius as i32;
        let step = if cur < 16 {
            2
        } else if cur < 48 {
            4
        } else {
            6
        };
        let next = (cur + delta * step).clamp(0, 100) as u32;
        let changed = next != self.shape_corner_radius;
        if changed {
            self.set_corner_radius(next);
        }
        changed
    }

    pub fn set_line_style(&mut self, style: LineStyle) {
        self.line_style = style;
        if let Some(d) = self.polyline_draft.as_mut() {
            d.line_style = style;
        }
        if let Some(
            Annotation::Shape { line_style, .. }
            | Annotation::Pen { line_style, .. }
            | Annotation::Polyline { line_style, .. },
        ) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *line_style = style;
        }
    }

    pub fn set_arrow_style(&mut self, style: ArrowStyle) {
        self.arrow_style = style;
        if let Some(Annotation::Arrow { style: s, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *s = style;
        }
    }

    pub fn set_step_format(&mut self, fmt: StepFormat) {
        self.step_format = fmt;
        if let Some(Annotation::Step { format, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *format = fmt;
        }
    }

    pub fn adjust_next_step(&mut self, delta: i32) {
        self.next_step = (self.next_step as i32 + delta).clamp(1, 99) as u32;
    }

    pub fn set_mosaic_effect(&mut self, effect: MosaicEffect) {
        self.mosaic_effect = effect;
        if let Some(Annotation::Mosaic { effect: e, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *e = effect;
        }
    }

    pub fn set_mosaic_strength(&mut self, value: u32) {
        let next = value.clamp(4, 48);
        self.mosaic_strength = next;
        if let Some(Annotation::Mosaic { strength, .. }) =
            self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *strength = next;
        }
    }

    pub fn set_thickness_value(&mut self, value: f32) {
        match self.active_tool {
            Some(ToolKind::Text) => {
                self.text_size = (value.round() as u32).clamp(12, 80);
                self.sync_active_text();
            }
            Some(ToolKind::Watermark) => {
                self.watermark_size = (value.round() as u32).clamp(12, 64);
                self.ensure_watermark();
                self.sync_active_watermark();
            }
            Some(ToolKind::Step) => {
                let next = (value.round() as u32).clamp(18, 90);
                self.step_size = next;
                if let Some(Annotation::Step { size, .. }) =
                    self.last_drawn_index.and_then(|i| self.items.get_mut(i))
                {
                    *size = next;
                }
            }
            Some(ToolKind::Mosaic) => {
                let next = (value.round() as u32).clamp(6, 100);
                self.mosaic_brush_size = next;
                if let Some(Annotation::Mosaic { brush_radius, .. }) =
                    self.last_drawn_index.and_then(|i| self.items.get_mut(i))
                {
                    *brush_radius = next as f32 * 0.5;
                }
            }
            Some(ToolKind::Eraser) => {
                self.eraser_size = (value.round() as u32).clamp(6, 100);
            }
            Some(
                ToolKind::Shape
                | ToolKind::Pen
                | ToolKind::Arrow
                | ToolKind::Polyline
                | ToolKind::Trace,
            ) => {
                let next = value.round().clamp(1.0, 100.0);
                self.thickness = next;
                self.sync_last_thickness(next);
            }
            None => {}
        }
    }

    /// 切换指定色板槽位颜色对应标注图层的显示/隐藏（不删除标注）。
    pub fn toggle_color_layer(&mut self, idx: usize) {
        if idx < self.hidden_colors.len() {
            self.hidden_colors[idx] = !self.hidden_colors[idx];
        }
    }

    /// 判断某条标注当前是否被简易颜色图层隐藏。
    #[inline]
    pub fn is_annotation_hidden(&self, item: &Annotation) -> bool {
        let Some(c) = item.color() else {
            return false;
        };
        self.palette
            .iter()
            .enumerate()
            .any(|(i, &p)| self.hidden_colors[i] && p == c)
    }

    pub fn set_color(&mut self, color: Rgba) {
        for (i, &p) in self.palette.iter().enumerate() {
            if p == color {
                self.hidden_colors[i] = false;
            }
        }
        if self.active_tool == Some(ToolKind::Watermark) {
            self.watermark_color = color;
            self.ensure_watermark();
            self.sync_active_watermark();
            return;
        }
        self.color = color;
        if let Some(d) = self.polyline_draft.as_mut() {
            d.color = color;
        }
        if self.editing_text.is_some() {
            self.sync_active_text();
            return;
        }
        if let Some(item) = self.last_drawn_index.and_then(|i| self.items.get_mut(i)) {
            match item {
                Annotation::Shape { color: c, .. }
                | Annotation::Arrow { color: c, .. }
                | Annotation::Polyline { color: c, .. }
                | Annotation::Pen { color: c, .. }
                | Annotation::Text { color: c, .. }
                | Annotation::Step { color: c, .. } => *c = color,
                Annotation::Mosaic { .. } | Annotation::Watermark { .. } => {}
            }
        }
    }

    pub fn adjust_thickness(&mut self, delta: i32) -> bool {
        match self.active_tool {
            Some(ToolKind::Text) => {
                let next = (self.text_size as i32 + delta * 2).clamp(12, 80) as u32;
                let changed = next != self.text_size;
                self.text_size = next;
                if changed {
                    self.sync_active_text();
                }
                changed
            }
            Some(ToolKind::Watermark) => {
                let next = (self.watermark_size as i32 + delta * 2).clamp(12, 64) as u32;
                let changed = next != self.watermark_size;
                self.watermark_size = next;
                if changed {
                    self.ensure_watermark();
                    self.sync_active_watermark();
                }
                changed
            }
            Some(ToolKind::Step) => {
                let next = (self.step_size as i32 + delta * 2).clamp(18, 90) as u32;
                let changed = next != self.step_size;
                self.step_size = next;
                if changed {
                    if let Some(Annotation::Step { size, .. }) =
                        self.last_drawn_index.and_then(|i| self.items.get_mut(i))
                    {
                        *size = next;
                    }
                }
                changed
            }
            Some(ToolKind::Mosaic) => {
                let next = (self.mosaic_strength as i32 + delta * 2).clamp(4, 48) as u32;
                let changed = next != self.mosaic_strength;
                self.set_mosaic_strength(next);
                changed
            }
            Some(ToolKind::Eraser) => {
                let next = (self.eraser_size as i32 + delta * 2).clamp(6, 100) as u32;
                let changed = next != self.eraser_size;
                self.eraser_size = next;
                changed
            }
            Some(
                ToolKind::Shape
                | ToolKind::Pen
                | ToolKind::Arrow
                | ToolKind::Polyline
                | ToolKind::Trace,
            ) => {
                let step = if self.thickness < 12.0 {
                    1.0
                } else if self.thickness < 30.0 {
                    2.0
                } else {
                    4.0
                };
                let next = (self.thickness + delta as f32 * step)
                    .round()
                    .clamp(1.0, 100.0);
                let changed = (next - self.thickness).abs() > f32::EPSILON;
                self.thickness = next;
                if changed {
                    self.sync_last_thickness(next);
                }
                changed
            }
            None => false,
        }
    }

    pub fn sync_last_thickness(&mut self, next: f32) {
        if let Some(d) = self.polyline_draft.as_mut() {
            d.thickness = next;
        }
        if let Some(
            Annotation::Shape { thickness, .. }
            | Annotation::Arrow { thickness, .. }
            | Annotation::Polyline { thickness, .. }
            | Annotation::Pen { thickness, .. },
        ) = self.last_drawn_index.and_then(|i| self.items.get_mut(i))
        {
            *thickness = next;
        }
    }
}
