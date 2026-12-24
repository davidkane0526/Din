//! 按下、拖动与松开时新建标注。

use super::text_edit::compute_text_edit_pos;
use super::types::{Annotation, ShapeKind, StrokeMode, TextEdit, ToolKind};
use super::AnnotationCanvas;
use din_core::{PhysicalPoint, PhysicalRect};

impl AnnotationCanvas {
    pub fn begin_draw(&mut self, pt: PhysicalPoint) {
        let Some(tool) = self.active_tool else {
            return;
        };
        if tool != ToolKind::Text {
            self.commit_text();
        }
        match tool {
            ToolKind::Shape => {
                if self.shape_kind == ShapeKind::Line {
                    self.draft = Some(Annotation::Polyline {
                        points: vec![pt, pt],
                        controls: vec![None],
                        color: self.color,
                        thickness: self.thickness,
                        line_style: self.line_style,
                    });
                } else {
                    self.draft = Some(Annotation::Shape {
                        kind: self.shape_kind,
                        rect: PhysicalRect::new(pt.x, pt.y, 1, 1),
                        color: self.color,
                        thickness: self.thickness,
                        line_style: self.line_style,
                        filled: self.shape_filled,
                        corner_radius: self.shape_corner_radius as f32,
                    });
                }
            }
            ToolKind::Arrow => {
                self.draft = Some(Annotation::Arrow {
                    start: pt,
                    end: pt,
                    control: None,
                    color: self.color,
                    thickness: self.thickness,
                    style: self.arrow_style,
                });
            }
            // 由会话在后台识别，见 `session/smart.rs`。
            ToolKind::Trace => {}
            ToolKind::Polyline => {
                self.click_polyline_point(pt, false);
            }
            ToolKind::Pen => {
                self.draft = Some(Annotation::Pen {
                    points: vec![pt],
                    color: self.color,
                    thickness: self.thickness,
                    line_style: self.line_style,
                });
            }
            ToolKind::Text => {
                self.commit_text();
                let pos =
                    compute_text_edit_pos(pt, self.text_size, self.text_bold, self.text_italic);
                self.editing_text = Some(TextEdit {
                    anchor: pt,
                    pos,
                    text: String::new(),
                    color: self.color,
                    font_size: self.text_size,
                    bold: self.text_bold,
                    italic: self.text_italic,
                    outline: self.text_outline,
                });
            }
            ToolKind::Watermark => {
                self.ensure_watermark();
            }
            ToolKind::Step => {
                let number = self.next_step;
                self.next_step += 1;
                self.redo_stack.clear();
                self.items.push(Annotation::Step {
                    center: pt,
                    number,
                    format: self.step_format,
                    color: self.color,
                    size: self.step_size,
                });
                self.last_drawn_index = Some(self.items.len() - 1);
            }
            ToolKind::Mosaic => {
                self.draft = Some(Annotation::Mosaic {
                    mode: self.mosaic_mode,
                    rect: PhysicalRect::new(pt.x, pt.y, 1, 1),
                    points: vec![pt],
                    brush_radius: self.mosaic_brush_size as f32 * 0.5,
                    effect: self.mosaic_effect,
                    strength: self.mosaic_strength,
                });
            }
            ToolKind::Eraser => match self.eraser_mode {
                StrokeMode::Brush => self.erase_at(pt),
                StrokeMode::Rect => {
                    self.eraser_rect = Some(PhysicalRect::new(pt.x, pt.y, 1, 1));
                }
            },
        }
    }

    pub fn update_draw(&mut self, anchor: PhysicalPoint, pt: PhysicalPoint) {
        if self.active_tool == Some(ToolKind::Eraser) {
            match self.eraser_mode {
                StrokeMode::Brush => self.erase_at(pt),
                StrokeMode::Rect => {
                    self.eraser_rect = Some(PhysicalRect::from_points(anchor, pt));
                }
            }
            return;
        }
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        match draft {
            Annotation::Shape { kind, rect, .. } => {
                if *kind == ShapeKind::Circle {
                    let dx = pt.x - anchor.x;
                    let dy = pt.y - anchor.y;
                    let side = dx.abs().max(dy.abs());
                    let end = PhysicalPoint::new(
                        anchor.x + if dx >= 0 { side } else { -side },
                        anchor.y + if dy >= 0 { side } else { -side },
                    );
                    *rect = PhysicalRect::from_points(anchor, end);
                } else {
                    *rect = PhysicalRect::from_points(anchor, pt);
                }
            }
            Annotation::Polyline { points, .. } if points.len() == 2 => {
                points[1] = pt;
            }
            Annotation::Arrow { end, .. } => {
                *end = pt;
            }
            Annotation::Pen { points, .. } => {
                if let Some(&last) = points.last() {
                    let dx = pt.x - last.x;
                    let dy = pt.y - last.y;
                    if dx * dx + dy * dy >= 4 {
                        points.push(pt);
                    }
                }
            }
            Annotation::Mosaic {
                mode, rect, points, ..
            } => match mode {
                StrokeMode::Rect => *rect = PhysicalRect::from_points(anchor, pt),
                StrokeMode::Brush => {
                    if let Some(&last) = points.last() {
                        let dx = pt.x - last.x;
                        let dy = pt.y - last.y;
                        if dx * dx + dy * dy >= 9 {
                            points.push(pt);
                        }
                    }
                }
            },
            Annotation::Polyline { .. }
            | Annotation::Text { .. }
            | Annotation::Step { .. }
            | Annotation::Watermark { .. } => {}
        }
    }

    pub fn finish_draw(&mut self) {
        if let Some(area) = self.eraser_rect.take() {
            if area.width >= 4 && area.height >= 4 {
                self.items.retain(|item| !item.intersects_rect(area));
                self.last_drawn_index = None;
            }
            return;
        }
        let Some(draft) = self.draft.take() else {
            return;
        };
        let valid = match &draft {
            Annotation::Shape { rect, .. } => rect.width >= 4 && rect.height >= 4,
            Annotation::Mosaic {
                mode, rect, points, ..
            } => match mode {
                StrokeMode::Rect => rect.width >= 4 && rect.height >= 4,
                StrokeMode::Brush => !points.is_empty(),
            },
            Annotation::Arrow { start, end, .. } => {
                (end.x - start.x).abs() >= 4 || (end.y - start.y).abs() >= 4
            }
            Annotation::Polyline { points, .. } | Annotation::Pen { points, .. } => {
                points.len() >= 2
            }
            Annotation::Text { .. } | Annotation::Step { .. } | Annotation::Watermark { .. } => {
                true
            }
        };
        if valid {
            self.redo_stack.clear();
            self.items.push(draft);
            self.last_drawn_index = Some(self.items.len() - 1);
        }
    }

    pub fn erase_at(&mut self, pt: PhysicalPoint) {
        let r = self.eraser_size as f32 * 0.5;
        if let Some(idx) = self.items.iter().rposition(|item| item.hit_test(pt, r)) {
            let removed = self.items.remove(idx);
            self.redo_stack.push(removed);
            self.last_drawn_index = None;
        }
    }
}
