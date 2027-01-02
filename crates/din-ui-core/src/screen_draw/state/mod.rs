//! 屏幕画笔（Epic Pen）纯状态机与数据结构。

mod pointer;
mod trace;
mod types;

use self::trace::TraceState;
pub use self::trace::{TraceJob, TraceResult};
use self::types::MAX_UNDO_DEPTH;
pub use self::types::{
    ActiveDraft, BoardMode, DockOrientation, DrawItem, DrawShapeKind, DrawTool, LaserPoint,
    LaserStroke, SpotlightState, TextDraft, DRAW_COLORS, HIGHLIGHTER_ALPHA, HIGHLIGHTER_WIDTH,
    LASER_LIFETIME_MS, LASER_WIDTH, SPOTLIGHT_DIM_ALPHA, STROKE_WIDTHS,
};
use din_core::{PhysicalPoint, PhysicalRect, Rgba};

pub struct ScreenDrawState {
    pub bounds: PhysicalRect,
    pub scale: f32,
    pub tool: DrawTool,
    /// 荧光笔和激光渐隐笔共用一个按钮，这里记住按钮上是哪一支。
    pub marker: DrawTool,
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
    trace: TraceState,
    /// 描边要给用户看的提示，由宿主取走。
    pub trace_hint: Option<&'static str>,
}

impl ScreenDrawState {
    pub fn new(bounds: PhysicalRect, scale: f32) -> Self {
        let scale = scale.clamp(1.0, 3.0);
        let center = PhysicalPoint::new(bounds.width as i32 / 2, bounds.height as i32 / 2);
        Self {
            bounds,
            scale,
            tool: DrawTool::Pen,
            marker: DrawTool::Highlighter,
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
            trace: TraceState::default(),
            trace_hint: None,
        }
    }

    /// 画布换成新的虚拟桌面矩形（显示器拓扑变化）：笔迹按全局坐标保留，
    /// 本地坐标随原点差整体平移，不清标注。描边进行中的计算作废。
    pub fn resize_bounds(&mut self, bounds: PhysicalRect) {
        if self.bounds == bounds {
            return;
        }
        let dx = self.bounds.x - bounds.x;
        let dy = self.bounds.y - bounds.y;
        if dx != 0 || dy != 0 {
            for item in self
                .items
                .iter_mut()
                .chain(self.undo_stack.iter_mut().flatten())
                .chain(self.redo_stack.iter_mut().flatten())
            {
                shift_item(item, dx, dy);
            }
            match &mut self.draft {
                Some(ActiveDraft::Pen(pts))
                | Some(ActiveDraft::Highlighter(pts))
                | Some(ActiveDraft::Trace(pts)) => shift_points(pts, dx, dy),
                Some(ActiveDraft::Shape { start, end, .. }) => {
                    shift_point(start, dx, dy);
                    shift_point(end, dx, dy);
                }
                None => {}
            }
            for stroke in &mut self.laser_strokes {
                for p in &mut stroke.points {
                    shift_point(&mut p.pos, dx, dy);
                }
            }
            if let Some(td) = &mut self.text_draft {
                shift_point(&mut td.pos, dx, dy);
            }
            shift_point(&mut self.spotlight.center, dx, dy);
        }
        self.bounds = bounds;
        self.cancel_trace();
        self.static_dirty = true;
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
        self.cancel_trace();
        self.tool = tool;
        if matches!(tool, DrawTool::Highlighter | DrawTool::Laser) {
            self.marker = tool;
        }
        if self.click_through {
            self.click_through = false;
            self.static_dirty = true;
        }
    }

    /// 荧光笔 / 激光渐隐笔按钮：先换到按钮上那支，已经在用就换成另一支。
    pub fn activate_or_swap_marker(&mut self) {
        let active = !self.click_through && self.tool == self.marker;
        self.select_tool(match self.marker {
            DrawTool::Highlighter if active => DrawTool::Laser,
            DrawTool::Laser if active => DrawTool::Highlighter,
            marker => marker,
        });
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
            self.restyle_trace();
        }
    }

    /// 点击颜色块：若已选中该色则切换其图层显隐；若未选中则切换画笔颜色（若该层原为隐藏则自动恢复显示）。
    pub fn select_or_toggle_color(&mut self, idx: usize) {
        if idx >= DRAW_COLORS.len() {
            return;
        }
        // 描边自动换过颜色，再点当前色是把它改回来，不是隐藏。
        if self.color_idx == idx && !self.restyle_trace() {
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
            self.restyle_trace();
        }
    }

    /// 往上滚粗一档，往下滚细一档，到头就停。
    pub fn step_size(&mut self, up: bool) {
        let next = if up {
            Some(self.size_idx + 1)
        } else {
            self.size_idx.checked_sub(1)
        };
        next.into_iter().for_each(|idx| self.select_size(idx));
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
        self.cancel_trace();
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
        self.cancel_trace();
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
}

fn shift_point(pt: &mut PhysicalPoint, dx: i32, dy: i32) {
    pt.x += dx;
    pt.y += dy;
}

fn shift_points(pts: &mut [PhysicalPoint], dx: i32, dy: i32) {
    for pt in pts {
        shift_point(pt, dx, dy);
    }
}

fn shift_item(item: &mut DrawItem, dx: i32, dy: i32) {
    match item {
        DrawItem::Pen { points, .. } | DrawItem::Highlighter { points, .. } => {
            shift_points(points, dx, dy)
        }
        DrawItem::Line { start, end, .. }
        | DrawItem::Rect { start, end, .. }
        | DrawItem::Ellipse { start, end, .. }
        | DrawItem::Arrow { start, end, .. } => {
            shift_point(start, dx, dy);
            shift_point(end, dx, dy);
        }
        DrawItem::Text { pos, .. } => shift_point(pos, dx, dy),
    }
}

#[cfg(test)]
mod tests;
