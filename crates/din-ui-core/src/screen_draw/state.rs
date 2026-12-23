//! 屏幕画笔（Epic Pen）纯状态机与数据结构。

use din_core::{tr, PhysicalPoint, PhysicalRect, Rgba};

use crate::canvas::snap_45_degrees;

pub const DRAW_COLORS: [Rgba; 6] = [
    Rgba::new(0xEF, 0x44, 0x44, 0xFF), // 红
    Rgba::new(0xF5, 0x9E, 0x0B, 0xFF), // 琥珀黄
    Rgba::new(0x22, 0xC5, 0x5E, 0xFF), // 翠绿
    Rgba::new(0x06, 0xB6, 0xD4, 0xFF), // 亮青
    Rgba::new(0xFF, 0xFF, 0xFF, 0xFF), // 纯白
    Rgba::new(0x1E, 0x29, 0x3B, 0xFF), // 墨黑
];

pub const STROKE_WIDTHS: [f32; 3] = [3.5, 7.0, 12.0];
pub const LASER_LIFETIME_MS: u64 = 1400;
pub const HIGHLIGHTER_ALPHA: u8 = 110;
pub const SPOTLIGHT_DIM_ALPHA: u8 = 175;
const MAX_UNDO_DEPTH: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockOrientation {
    Vertical,
    Horizontal,
}

impl DockOrientation {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Vertical => Self::Horizontal,
            Self::Horizontal => Self::Vertical,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
        }
    }

    pub fn from_str_key(s: &str) -> Self {
        if s.eq_ignore_ascii_case("horizontal") {
            Self::Horizontal
        } else {
            Self::Vertical
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawShapeKind {
    Line,
    Arrow,
    Circle,
    Ellipse,
    Rect,
}

impl DrawShapeKind {
    pub const ALL: [Self; 5] = [
        Self::Line,
        Self::Arrow,
        Self::Circle,
        Self::Ellipse,
        Self::Rect,
    ];

    pub const fn cycle(self) -> Self {
        match self {
            Self::Line => Self::Arrow,
            Self::Arrow => Self::Circle,
            Self::Circle => Self::Ellipse,
            Self::Ellipse => Self::Rect,
            Self::Rect => Self::Line,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Line => tr!("直线", "Line"),
            Self::Arrow => tr!("箭头", "Arrow"),
            Self::Circle => tr!("圆形", "Circle"),
            Self::Ellipse => tr!("椭圆", "Ellipse"),
            Self::Rect => tr!("矩形", "Rectangle"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawTool {
    Pen,
    Highlighter,
    Laser,
    Shape,
    Text,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMode {
    Transparent,
    Whiteboard,
    Blackboard,
}

impl BoardMode {
    pub const fn cycle(self) -> Self {
        match self {
            Self::Transparent => Self::Whiteboard,
            Self::Whiteboard => Self::Blackboard,
            Self::Blackboard => Self::Transparent,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawItem {
    Pen {
        points: Vec<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
    },
    Highlighter {
        points: Vec<PhysicalPoint>,
        color: Rgba,
        thickness: f32,
    },
    Line {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Rect {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Ellipse {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Arrow {
        start: PhysicalPoint,
        end: PhysicalPoint,
        color: Rgba,
        thickness: f32,
    },
    Text {
        pos: PhysicalPoint,
        text: String,
        color: Rgba,
        font_size: u32,
    },
}

impl DrawItem {
    #[inline]
    pub const fn color(&self) -> Rgba {
        match self {
            Self::Pen { color, .. }
            | Self::Highlighter { color, .. }
            | Self::Line { color, .. }
            | Self::Rect { color, .. }
            | Self::Ellipse { color, .. }
            | Self::Arrow { color, .. }
            | Self::Text { color, .. } => *color,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaserPoint {
    pub pos: PhysicalPoint,
    pub born_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaserStroke {
    pub points: Vec<LaserPoint>,
    pub color: Rgba,
    pub thickness: f32,
}

#[derive(Debug, Clone)]
pub enum ActiveDraft {
    Pen(Vec<PhysicalPoint>),
    Highlighter(Vec<PhysicalPoint>),
    Shape {
        kind: DrawShapeKind,
        start: PhysicalPoint,
        end: PhysicalPoint,
    },
}

#[derive(Debug, Clone)]
pub struct TextDraft {
    pub pos: PhysicalPoint,
    pub text: String,
    pub color: Rgba,
    pub font_size: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SpotlightState {
    pub enabled: bool,
    pub center: PhysicalPoint,
    pub radius: f32,
    pub dim_alpha: u8,
}

pub struct ScreenDrawState {
    pub bounds: PhysicalRect,
    pub scale: f32,
    pub tool: DrawTool,
    pub shape_kind: DrawShapeKind,
    pub board: BoardMode,
    pub click_through: bool,
    pub color_idx: usize,
    pub size_idx: usize,
    pub ink_visible: bool,
    /// 按色板槽位记录简易颜色图层显隐状态（`true` 表示隐藏该颜色的全部标注，不删除）。
    pub hidden_colors: [bool; 6],
    pub spotlight: SpotlightState,
    pub items: Vec<DrawItem>,
    undo_stack: Vec<Vec<DrawItem>>,
    redo_stack: Vec<Vec<DrawItem>>,
    pub draft: Option<ActiveDraft>,
    pub laser_strokes: Vec<LaserStroke>,
    active_laser: Option<usize>,
    pub text_draft: Option<TextDraft>,
    pub static_dirty: bool,
    erasing: bool,
}

impl ScreenDrawState {
    pub fn new(bounds: PhysicalRect, scale: f32) -> Self {
        let scale = scale.clamp(1.0, 3.0);
        let center = PhysicalPoint::new(bounds.width as i32 / 2, bounds.height as i32 / 2);
        Self {
            bounds,
            scale,
            tool: DrawTool::Pen,
            shape_kind: DrawShapeKind::Line,
            board: BoardMode::Transparent,
            click_through: false,
            color_idx: 0,
            size_idx: 1,
            ink_visible: true,
            hidden_colors: [false; 6],
            spotlight: SpotlightState {
                enabled: false,
                center,
                radius: 145.0 * scale,
                dim_alpha: SPOTLIGHT_DIM_ALPHA,
            },
            items: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            draft: None,
            laser_strokes: Vec::new(),
            active_laser: None,
            text_draft: None,
            static_dirty: true,
            erasing: false,
        }
    }

    pub fn current_color(&self) -> Rgba {
        DRAW_COLORS[self.color_idx.min(DRAW_COLORS.len() - 1)]
    }

    pub fn current_stroke_width(&self) -> f32 {
        STROKE_WIDTHS[self.size_idx.min(STROKE_WIDTHS.len() - 1)] * self.scale
    }

    pub fn current_font_size(&self) -> u32 {
        let base = match self.size_idx {
            0 => 20.0,
            1 => 28.0,
            _ => 38.0,
        };
        (base * self.scale).round() as u32
    }

    pub fn select_tool(&mut self, tool: DrawTool) {
        self.commit_text();
        self.draft = None;
        self.active_laser = None;
        self.erasing = false;
        self.tool = tool;
        if self.click_through {
            self.click_through = false;
            self.static_dirty = true;
        }
    }

    pub fn select_shape_kind(&mut self, kind: DrawShapeKind) {
        self.shape_kind = kind;
        self.select_tool(DrawTool::Shape);
    }

    pub fn activate_or_cycle_shape(&mut self) {
        if !self.click_through && self.tool == DrawTool::Shape {
            self.commit_text();
            self.draft = None;
            self.active_laser = None;
            self.erasing = false;
            self.shape_kind = self.shape_kind.cycle();
        } else {
            self.select_tool(DrawTool::Shape);
        }
    }

    pub fn select_color(&mut self, idx: usize) {
        if idx < DRAW_COLORS.len() {
            self.color_idx = idx;
            if self.hidden_colors[idx] {
                self.hidden_colors[idx] = false;
                self.static_dirty = true;
            }
            if let Some(td) = self.text_draft.as_mut() {
                td.color = DRAW_COLORS[idx];
            }
        }
    }

    /// 点击颜色块：若已选中该色则切换其图层显隐；若未选中则切换画笔颜色（若该层原为隐藏则自动恢复显示）。
    pub fn select_or_toggle_color(&mut self, idx: usize) {
        if idx >= DRAW_COLORS.len() {
            return;
        }
        if self.color_idx == idx {
            self.toggle_color_layer(idx);
        } else {
            self.select_color(idx);
        }
    }

    /// 切换指定色板颜色对应标注图层的显示/隐藏（不删除标注）。
    pub fn toggle_color_layer(&mut self, idx: usize) {
        if idx < self.hidden_colors.len() {
            self.hidden_colors[idx] = !self.hidden_colors[idx];
            self.static_dirty = true;
        }
    }

    /// 判断给定颜色的标注当前是否被简易颜色图层隐藏。
    #[inline]
    pub fn is_color_hidden(&self, color: Rgba) -> bool {
        DRAW_COLORS
            .iter()
            .enumerate()
            .any(|(i, &c)| self.hidden_colors[i] && c == color)
    }

    pub fn select_size(&mut self, idx: usize) {
        if idx < STROKE_WIDTHS.len() {
            self.size_idx = idx;
            let font_size = self.current_font_size();
            if let Some(td) = self.text_draft.as_mut() {
                td.font_size = font_size;
            }
        }
    }

    pub fn cycle_size(&mut self) {
        let next = (self.size_idx + 1) % STROKE_WIDTHS.len();
        self.select_size(next);
    }

    pub fn toggle_ink_visible(&mut self) {
        self.ink_visible = !self.ink_visible;
        self.static_dirty = true;
    }

    pub fn has_persistent_visual(&self) -> bool {
        (self.ink_visible && !self.items.is_empty()) || self.spotlight.enabled
    }

    pub fn toggle_click_through(&mut self) {
        self.commit_text();
        self.draft = None;
        self.active_laser = None;
        self.erasing = false;
        self.click_through = !self.click_through;
        if self.click_through && self.board != BoardMode::Transparent {
            self.board = BoardMode::Transparent;
        }
        self.static_dirty = true;
    }

    pub fn set_board(&mut self, mode: BoardMode) {
        if self.board == mode {
            return;
        }
        self.commit_text();
        self.board = mode;
        if mode != BoardMode::Transparent {
            self.click_through = false;
        }
        // 自动避让同色画笔：白板下把纯白改为墨黑，黑板下把墨黑改为纯白。
        if mode == BoardMode::Whiteboard && self.color_idx == 4 {
            self.color_idx = 5;
        } else if mode == BoardMode::Blackboard && self.color_idx == 5 {
            self.color_idx = 4;
        }
        self.static_dirty = true;
    }

    pub fn cycle_board(&mut self) {
        self.set_board(self.board.cycle());
    }

    pub fn toggle_spotlight(&mut self, cursor_local: PhysicalPoint) {
        self.spotlight.enabled = !self.spotlight.enabled;
        if self.spotlight.enabled {
            self.spotlight.center = cursor_local;
        }
    }

    pub fn update_spotlight_cursor(&mut self, cursor_local: PhysicalPoint) -> bool {
        if !self.spotlight.enabled || self.spotlight.center == cursor_local {
            return false;
        }
        self.spotlight.center = cursor_local;
        true
    }

    pub fn adjust_spotlight_radius(&mut self, steps: i32) {
        let min_r = 70.0 * self.scale;
        let max_r = 420.0 * self.scale;
        self.spotlight.radius =
            (self.spotlight.radius + steps as f32 * 16.0 * self.scale).clamp(min_r, max_r);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn has_content(&self) -> bool {
        !self.items.is_empty()
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.items.clone());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        self.commit_text();
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.items.clone());
        self.items = prev;
        self.static_dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        self.commit_text();
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.items.clone());
        self.items = next;
        self.static_dirty = true;
        true
    }

    pub fn clear_all(&mut self) -> bool {
        self.text_draft = None;
        self.draft = None;
        self.laser_strokes.clear();
        self.active_laser = None;
        if self.items.is_empty() {
            return false;
        }
        self.push_undo();
        self.items.clear();
        self.static_dirty = true;
        true
    }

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
                let thickness = self.current_stroke_width();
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
                    thickness: thickness * 2.6,
                }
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

    pub fn push_text_char(&mut self, ch: char) -> bool {
        let Some(td) = self.text_draft.as_mut() else {
            return false;
        };
        if ch.is_control() {
            return false;
        }
        td.text.push(ch);
        true
    }

    pub fn backspace_text(&mut self) -> bool {
        let Some(td) = self.text_draft.as_mut() else {
            return false;
        };
        td.text.pop().is_some()
    }

    pub fn newline_text(&mut self) -> bool {
        let Some(td) = self.text_draft.as_mut() else {
            return false;
        };
        td.text.push('\n');
        true
    }

    pub fn commit_text(&mut self) -> bool {
        let Some(td) = self.text_draft.take() else {
            return false;
        };
        if td.text.trim().is_empty() {
            return false;
        }
        self.push_undo();
        self.items.push(DrawItem::Text {
            pos: td.pos,
            text: td.text,
            color: td.color,
            font_size: td.font_size,
        });
        self.static_dirty = true;
        true
    }

    pub fn tick_laser(&mut self, now_ms: u64) -> bool {
        if self.laser_strokes.is_empty() {
            return false;
        }
        for stroke in &mut self.laser_strokes {
            stroke
                .points
                .retain(|p| now_ms.saturating_sub(p.born_ms) < LASER_LIFETIME_MS);
        }
        // 清理空轨迹后重置 active_laser 索引（若当前仍处于拖拽中则保持最新一条）。
        let was_active = self.active_laser.is_some();
        self.laser_strokes.retain(|s| !s.points.is_empty());
        if was_active {
            self.active_laser = self.laser_strokes.len().checked_sub(1);
        }
        true
    }

    fn erase_at(&mut self, pt: PhysicalPoint) -> bool {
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

fn dist_sq(a: PhysicalPoint, b: PhysicalPoint) -> i64 {
    let dx = (a.x - b.x) as i64;
    let dy = (a.y - b.y) as i64;
    dx * dx + dy * dy
}

fn snap_square(start: PhysicalPoint, end: PhysicalPoint) -> PhysicalPoint {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let side = dx.abs().max(dy.abs());
    PhysicalPoint::new(
        start.x + if dx >= 0 { side } else { -side },
        start.y + if dy >= 0 { side } else { -side },
    )
}

fn point_to_segment_dist(p: PhysicalPoint, a: PhysicalPoint, b: PhysicalPoint) -> f32 {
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

fn item_hits_point(item: &DrawItem, pt: PhysicalPoint, tol: f32) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_bounds() -> PhysicalRect {
        PhysicalRect::new(0, 0, 1920, 1080)
    }

    #[test]
    fn pen_highlighter_shape_arrow_text_and_undo_redo_work() {
        let mut st = ScreenDrawState::new(test_bounds(), 1.0);
        // 1. Pen
        st.begin_pointer(PhysicalPoint::new(10, 10), 100);
        st.move_pointer(PhysicalPoint::new(50, 40), false, 110);
        assert!(st.end_pointer());
        assert_eq!(st.items.len(), 1);
        assert!(matches!(st.items[0], DrawItem::Pen { .. }));

        // 2. Highlighter
        st.select_tool(DrawTool::Highlighter);
        st.begin_pointer(PhysicalPoint::new(20, 20), 200);
        st.move_pointer(PhysicalPoint::new(100, 20), false, 210);
        assert!(st.end_pointer());
        assert!(matches!(st.items[1], DrawItem::Highlighter { .. }));

        // 3. Default Shape = Line (with 45 deg Shift snap)
        st.select_tool(DrawTool::Shape);
        assert_eq!(st.shape_kind, DrawShapeKind::Line);
        st.begin_pointer(PhysicalPoint::new(50, 50), 250);
        st.move_pointer(PhysicalPoint::new(110, 55), true, 260);
        assert!(st.end_pointer());
        match &st.items[2] {
            DrawItem::Line { start, end, .. } => {
                assert_eq!(end.y, start.y);
            }
            other => panic!("expected Line, got {other:?}"),
        }

        // 4. Rect with Shift snap -> square
        st.select_shape_kind(DrawShapeKind::Rect);
        st.begin_pointer(PhysicalPoint::new(100, 100), 300);
        st.move_pointer(PhysicalPoint::new(180, 130), true, 310);
        assert!(st.end_pointer());
        match &st.items[3] {
            DrawItem::Rect { start, end, .. } => {
                assert_eq!((end.x - start.x).abs(), (end.y - start.y).abs());
                assert_eq!(end.x - start.x, 80);
            }
            other => panic!("expected Rect, got {other:?}"),
        }

        // 5. Circle always enforces equal width/height even without Shift
        st.select_shape_kind(DrawShapeKind::Circle);
        st.begin_pointer(PhysicalPoint::new(120, 120), 350);
        st.move_pointer(PhysicalPoint::new(200, 150), false, 360);
        assert!(st.end_pointer());
        match &st.items[4] {
            DrawItem::Ellipse { start, end, .. } => {
                assert_eq!((end.x - start.x).abs(), (end.y - start.y).abs());
                assert_eq!(end.x - start.x, 80);
            }
            other => panic!("expected Circle Ellipse, got {other:?}"),
        }

        // 6. Arrow with Shift snap -> 45 deg
        st.select_shape_kind(DrawShapeKind::Arrow);
        st.begin_pointer(PhysicalPoint::new(200, 200), 400);
        st.move_pointer(PhysicalPoint::new(260, 205), true, 410);
        assert!(st.end_pointer());
        match &st.items[5] {
            DrawItem::Arrow { start, end, .. } => {
                assert_eq!(end.y, start.y);
            }
            other => panic!("expected Arrow, got {other:?}"),
        }

        // 7. Text
        st.select_tool(DrawTool::Text);
        st.begin_pointer(PhysicalPoint::new(300, 300), 500);
        st.push_text_char('D');
        st.push_text_char('i');
        st.push_text_char('n');
        assert!(st.commit_text());
        assert_eq!(st.items.len(), 7);

        // Undo / Redo / Clear
        assert!(st.undo());
        assert_eq!(st.items.len(), 6);
        assert!(st.redo());
        assert_eq!(st.items.len(), 7);
        assert!(st.clear_all());
        assert!(st.items.is_empty());
        assert!(st.undo());
        assert_eq!(st.items.len(), 7);
    }

    #[test]
    fn shape_kind_cycle_and_dock_orientation_work() {
        let mut st = ScreenDrawState::new(test_bounds(), 1.0);
        assert_eq!(st.shape_kind, DrawShapeKind::Line);

        // First activation while on Pen selects Shape without advancing shape_kind
        st.activate_or_cycle_shape();
        assert_eq!(st.tool, DrawTool::Shape);
        assert_eq!(st.shape_kind, DrawShapeKind::Line);

        // Subsequent activations cycle Line -> Arrow -> Circle -> Ellipse -> Rect -> Line
        st.activate_or_cycle_shape();
        assert_eq!(st.shape_kind, DrawShapeKind::Arrow);
        st.activate_or_cycle_shape();
        assert_eq!(st.shape_kind, DrawShapeKind::Circle);
        st.activate_or_cycle_shape();
        assert_eq!(st.shape_kind, DrawShapeKind::Ellipse);
        st.activate_or_cycle_shape();
        assert_eq!(st.shape_kind, DrawShapeKind::Rect);
        st.activate_or_cycle_shape();
        assert_eq!(st.shape_kind, DrawShapeKind::Line);

        assert_eq!(
            DockOrientation::from_str_key("horizontal"),
            DockOrientation::Horizontal
        );
        assert_eq!(
            DockOrientation::from_str_key("other"),
            DockOrientation::Vertical
        );
        assert_eq!(
            DockOrientation::Vertical.toggle(),
            DockOrientation::Horizontal
        );
    }

    #[test]
    fn eraser_removes_hit_item_and_laser_expires() {
        let mut st = ScreenDrawState::new(test_bounds(), 1.0);
        st.select_shape_kind(DrawShapeKind::Line);
        st.begin_pointer(PhysicalPoint::new(100, 100), 10);
        st.move_pointer(PhysicalPoint::new(200, 100), false, 20);
        st.end_pointer();
        assert_eq!(st.items.len(), 1);

        st.select_tool(DrawTool::Eraser);
        st.begin_pointer(PhysicalPoint::new(150, 103), 30);
        st.end_pointer();
        assert!(st.items.is_empty());

        // Laser expiration
        st.select_tool(DrawTool::Laser);
        st.begin_pointer(PhysicalPoint::new(50, 50), 1000);
        st.move_pointer(PhysicalPoint::new(80, 80), false, 1500);
        st.end_pointer();
        assert!(st.tick_laser(2000));
        assert_eq!(st.laser_strokes[0].points.len(), 2);
        assert!(st.tick_laser(2500));
        assert_eq!(st.laser_strokes[0].points.len(), 1);
        assert!(st.tick_laser(3000));
        assert!(st.laser_strokes.is_empty());
        assert!(!st.tick_laser(3010));
    }

    #[test]
    fn click_through_board_and_spotlight_invariants() {
        let mut st = ScreenDrawState::new(test_bounds(), 1.0);
        st.set_board(BoardMode::Whiteboard);
        assert_eq!(st.board, BoardMode::Whiteboard);
        assert!(!st.click_through);

        // Enabling click-through on Whiteboard switches back to Transparent so user can see desktop
        st.toggle_click_through();
        assert!(st.click_through);
        assert_eq!(st.board, BoardMode::Transparent);

        // Spotlight radius clamps cleanly
        st.toggle_spotlight(PhysicalPoint::new(400, 300));
        assert!(st.spotlight.enabled);
        st.adjust_spotlight_radius(-50);
        assert!((st.spotlight.radius - 70.0).abs() < 1e-3);
        st.adjust_spotlight_radius(100);
        assert!((st.spotlight.radius - 420.0).abs() < 1e-3);
    }

    #[test]
    fn select_size_and_ink_visibility_work() {
        let mut st = ScreenDrawState::new(test_bounds(), 1.0);
        assert!(!st.has_persistent_visual());

        st.select_size(2);
        assert_eq!(st.size_idx, 2);
        st.select_size(99);
        assert_eq!(st.size_idx, 2);

        st.begin_pointer(PhysicalPoint::new(10, 10), 10);
        st.move_pointer(PhysicalPoint::new(40, 40), false, 20);
        st.end_pointer();
        assert!(st.has_persistent_visual());

        st.toggle_ink_visible();
        assert!(!st.ink_visible);
        assert!(!st.has_persistent_visual());
        st.toggle_ink_visible();
        assert!(st.ink_visible);
        assert!(st.has_persistent_visual());
    }
}
