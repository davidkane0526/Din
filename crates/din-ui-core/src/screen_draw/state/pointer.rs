//! 按下、移动与松开，以及擦除命中。

use super::types::{
    ActiveDraft, DrawItem, DrawShapeKind, DrawTool, LaserPoint, LaserStroke, TextDraft,
    HIGHLIGHTER_WIDTH, LASER_WIDTH,
};
use super::ScreenDrawState;
use crate::canvas::snap_45_degrees;
use din_core::PhysicalPoint;

pub fn dist_sq(a: PhysicalPoint, b: PhysicalPoint) -> i64 {
    let dx = (a.x - b.x) as i64;
    let dy = (a.y - b.y) as i64;
    dx * dx + dy * dy
}

pub fn snap_square(start: PhysicalPoint, end: PhysicalPoint) -> PhysicalPoint {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let side = dx.abs().max(dy.abs());
    PhysicalPoint::new(
        start.x + if dx >= 0 { side } else { -side },
        start.y + if dy >= 0 { side } else { -side },
    )
}

pub fn point_to_segment_dist(p: PhysicalPoint, a: PhysicalPoint, b: PhysicalPoint) -> f32 {
    let vx = (b.x - a.x) as f32;
    let vy = (b.y - a.y) as f32;
    let wx = (p.x - a.x) as f32;
    let wy = (p.y - a.y) as f32;
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 1e-4 {
        return (wx * wx + wy * wy).sqrt();
    }
    let t = ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0);
    let dx = p.x as f32 - (a.x as f32 + t * vx);
    let dy = p.y as f32 - (a.y as f32 + t * vy);
    (dx * dx + dy * dy).sqrt()
}

pub fn item_hits_point(item: &DrawItem, pt: PhysicalPoint, tol: f32) -> bool {
    match item {
        DrawItem::Pen {
            points, thickness, ..
        }
        | DrawItem::Highlighter {
            points, thickness, ..
        } => {
            let r = tol + *thickness * 0.5;
            if points.len() == 1 {
                return point_to_segment_dist(pt, points[0], points[0]) <= r;
            }
            points
                .windows(2)
                .any(|w| point_to_segment_dist(pt, w[0], w[1]) <= r)
        }
        DrawItem::Line {
            start,
            end,
            thickness,
            ..
        } => point_to_segment_dist(pt, *start, *end) <= tol + *thickness * 0.5,
        DrawItem::Rect {
            start,
            end,
            thickness,
            ..
        } => {
            let x0 = start.x.min(end.x);
            let y0 = start.y.min(end.y);
            let x1 = start.x.max(end.x);
            let y1 = start.y.max(end.y);
            let r = tol + *thickness * 0.5;
            let tl = PhysicalPoint::new(x0, y0);
            let tr = PhysicalPoint::new(x1, y0);
            let br = PhysicalPoint::new(x1, y1);
            let bl = PhysicalPoint::new(x0, y1);
            point_to_segment_dist(pt, tl, tr) <= r
                || point_to_segment_dist(pt, tr, br) <= r
                || point_to_segment_dist(pt, br, bl) <= r
                || point_to_segment_dist(pt, bl, tl) <= r
        }
        DrawItem::Ellipse {
            start,
            end,
            thickness,
            ..
        } => {
            let rx = ((end.x - start.x).abs() as f32 * 0.5).max(1.0);
            let ry = ((end.y - start.y).abs() as f32 * 0.5).max(1.0);
            let cx = (start.x + end.x) as f32 * 0.5;
            let cy = (start.y + end.y) as f32 * 0.5;
            let nx = (pt.x as f32 - cx) / rx;
            let ny = (pt.y as f32 - cy) / ry;
            let d = (nx * nx + ny * ny).sqrt();
            let approx_dist = (d - 1.0).abs() * rx.min(ry);
            approx_dist <= tol + *thickness * 0.5
        }
        DrawItem::Arrow {
            start,
            end,
            thickness,
            ..
        } => point_to_segment_dist(pt, *start, *end) <= tol + *thickness * 0.75,
        DrawItem::Text {
            pos,
            text,
            font_size,
            ..
        } => {
            let lines = text.split('\n').count().max(1) as f32;
            let max_chars = text
                .split('\n')
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(1)
                .max(1) as f32;
            let est_w = (max_chars * *font_size as f32 * 0.75).max(*font_size as f32);
            let est_h = lines * *font_size as f32 * 1.35;
            let pad = tol as i32;
            pt.x >= pos.x - pad
                && pt.x <= pos.x + est_w.ceil() as i32 + pad
                && pt.y >= pos.y - pad
                && pt.y <= pos.y + est_h.ceil() as i32 + pad
        }
    }
}

impl ScreenDrawState {
    pub fn begin_pointer(&mut self, pt: PhysicalPoint, now_ms: u64) {
        if self.click_through {
            return;
        }
        if self.tool != DrawTool::Text && self.text_draft.is_some() {
            self.commit_text();
        }
        match self.tool {
            DrawTool::Pen => {
                self.draft = Some(ActiveDraft::Pen(vec![pt]));
            }
            DrawTool::Highlighter => {
                self.draft = Some(ActiveDraft::Highlighter(vec![pt]));
            }
            DrawTool::Laser => {
                let color = self.current_color();
                let thickness = self.current_stroke_width() * LASER_WIDTH;
                self.laser_strokes.push(LaserStroke {
                    points: vec![LaserPoint {
                        pos: pt,
                        born_ms: now_ms,
                    }],
                    color,
                    thickness,
                });
                self.active_laser = Some(self.laser_strokes.len() - 1);
            }
            DrawTool::Trace => self.trace_press(pt),
            DrawTool::Shape => {
                self.draft = Some(ActiveDraft::Shape {
                    kind: self.shape_kind,
                    start: pt,
                    end: pt,
                });
            }
            DrawTool::Text => {
                self.commit_text();
                self.text_draft = Some(TextDraft {
                    pos: pt,
                    text: String::new(),
                    color: self.current_color(),
                    font_size: self.current_font_size(),
                });
            }
            DrawTool::Eraser => {
                self.erasing = true;
                self.erase_at(pt);
            }
        }
    }

    pub fn move_pointer(&mut self, pt: PhysicalPoint, shift_held: bool, now_ms: u64) -> bool {
        if self.click_through {
            return false;
        }
        if self.erasing && self.tool == DrawTool::Eraser {
            return self.erase_at(pt);
        }
        if let Some(idx) = self.active_laser {
            if let Some(stroke) = self.laser_strokes.get_mut(idx) {
                if stroke
                    .points
                    .last()
                    .is_none_or(|last| dist_sq(last.pos, pt) >= 4)
                {
                    stroke.points.push(LaserPoint {
                        pos: pt,
                        born_ms: now_ms,
                    });
                }
                return true;
            }
        }
        match self.draft.as_mut() {
            Some(ActiveDraft::Pen(pts)) | Some(ActiveDraft::Highlighter(pts)) => {
                if pts.last().is_none_or(|&last| dist_sq(last, pt) >= 4) {
                    pts.push(pt);
                    return true;
                }
                false
            }
            Some(ActiveDraft::Shape { kind, start, end }) => {
                let target = match kind {
                    DrawShapeKind::Line | DrawShapeKind::Arrow => {
                        if shift_held {
                            snap_45_degrees(*start, pt)
                        } else {
                            pt
                        }
                    }
                    DrawShapeKind::Circle => snap_square(*start, pt),
                    DrawShapeKind::Ellipse | DrawShapeKind::Rect => {
                        if shift_held {
                            snap_square(*start, pt)
                        } else {
                            pt
                        }
                    }
                };
                if *end != target {
                    *end = target;
                    true
                } else {
                    false
                }
            }
            Some(ActiveDraft::Trace(_)) => self.trace_drag(pt),
            None => false,
        }
    }

    pub fn end_pointer(&mut self) -> bool {
        self.erasing = false;
        self.active_laser = None;
        let Some(draft) = self.draft.take() else {
            return false;
        };
        let color = self.current_color();
        let thickness = self.current_stroke_width();
        let item = match draft {
            ActiveDraft::Pen(mut points) => {
                if points.len() == 1 {
                    points.push(points[0]);
                }
                DrawItem::Pen {
                    points,
                    color,
                    thickness,
                }
            }
            ActiveDraft::Highlighter(mut points) => {
                if points.len() == 1 {
                    points.push(points[0]);
                }
                DrawItem::Highlighter {
                    points,
                    color,
                    thickness: thickness * HIGHLIGHTER_WIDTH,
                }
            }
            ActiveDraft::Trace(_) => {
                self.trace_release();
                return true;
            }
            ActiveDraft::Shape { kind, start, end } => match kind {
                DrawShapeKind::Line => {
                    if dist_sq(start, end) < 16 {
                        return false;
                    }
                    DrawItem::Line {
                        start,
                        end,
                        color,
                        thickness,
                    }
                }
                DrawShapeKind::Arrow => {
                    if dist_sq(start, end) < 16 {
                        return false;
                    }
                    DrawItem::Arrow {
                        start,
                        end,
                        color,
                        thickness,
                    }
                }
                DrawShapeKind::Circle | DrawShapeKind::Ellipse => {
                    if (start.x - end.x).abs() < 3 && (start.y - end.y).abs() < 3 {
                        return false;
                    }
                    DrawItem::Ellipse {
                        start,
                        end,
                        color,
                        thickness,
                    }
                }
                DrawShapeKind::Rect => {
                    if (start.x - end.x).abs() < 3 && (start.y - end.y).abs() < 3 {
                        return false;
                    }
                    DrawItem::Rect {
                        start,
                        end,
                        color,
                        thickness,
                    }
                }
            },
        };
        self.push_undo();
        self.items.push(item);
        self.static_dirty = true;
        true
    }

    pub fn erase_at(&mut self, pt: PhysicalPoint) -> bool {
        let tol = (14.0 * self.scale).max(8.0);
        let hit_idx = self
            .items
            .iter()
            .rposition(|item| item_hits_point(item, pt, tol));
        if let Some(idx) = hit_idx {
            self.push_undo();
            self.items.remove(idx);
            self.static_dirty = true;
            true
        } else {
            false
        }
    }
}
