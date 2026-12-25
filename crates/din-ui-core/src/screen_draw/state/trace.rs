//! 描边：把 [`crate::trace`] 找到的轮廓画成笔迹。要告诉用户的话留在
//! [`ScreenDrawState::trace_hint`]。
//!
//! 截屏和计算由宿主放到后台：[`ScreenDrawState::take_trace_job`] → [`TraceJob::run`]
//! → [`ScreenDrawState::finish_trace`]，之后可能还有下一个在排队。

use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};
use din_segment::View;

use super::super::render::render_static_layer;
use super::types::{ActiveDraft, BoardMode, DrawItem, DrawTool, DRAW_COLORS};
use super::ScreenDrawState;
use crate::canvas::{sample_quad_bezier, Ring};
use crate::trace::{find, Found, Limit, Line, Step, Tracer};

#[derive(Default)]
pub(super) struct TraceState {
    /// 每次换工具加一，晚到的旧结果据此丢弃。
    id: u32,
    tracer: Tracer,
    /// 已经说过怎么换层，不用每描一个都说。
    told: bool,
}

/// 一次后台计算。
pub struct TraceJob {
    id: u32,
    path: Vec<PhysicalPoint>,
    limit: Limit,
    /// 白板和黑板上直接用画布，不截屏。
    board: Option<CapturedFrame>,
}

pub struct TraceResult {
    id: u32,
    found: Found,
}

impl TraceJob {
    /// `capture` 截取画布所在的显示器，不含画布自己；只在需要时调用。
    pub fn run(self, capture: impl FnOnce() -> Option<CapturedFrame>) -> TraceResult {
        let found = self.board.or_else(capture).and_then(|p| {
            // 画布上的坐标都从显示器左上角算起。
            let local = PhysicalRect::new(0, 0, p.width(), p.height());
            let view = View::new(&p.bgra, p.width() as usize, p.height() as usize)?;
            Some(find(view, local, &self.path, self.limit))
        });
        TraceResult {
            id: self.id,
            found: found.unwrap_or_default(),
        }
    }
}

/// 把带弧线的一圈展开成笔迹的点。
fn flatten((points, controls): &Ring) -> Vec<PhysicalPoint> {
    let mut out = Vec::with_capacity(points.len());
    for (i, seg) in points.windows(2).enumerate() {
        match controls.get(i).copied().flatten() {
            Some(ctrl) => out.extend(sample_quad_bezier(seg[0], ctrl, seg[1])),
            None => out.extend_from_slice(seg),
        }
    }
    out.dedup();
    out
}

impl Line for DrawItem {
    fn follows(&self, ring: &Ring) -> bool {
        matches!(self, Self::Pen { points, .. }
            if points.first() == ring.0.first() && *points == flatten(ring))
    }

    fn reshape(&mut self, ring: &Ring) {
        if let Self::Pen { points, .. } = self {
            *points = flatten(ring);
        }
    }

    fn tint(&self) -> Option<Rgba> {
        Some(self.color())
    }
}

impl ScreenDrawState {
    /// 放弃正在算的，画好的也不再跟着滚轮变。
    pub(crate) fn cancel_trace(&mut self) {
        self.trace.id = self.trace.id.wrapping_add(1);
        self.trace.told = false;
        self.trace.tracer.running = false;
        self.trace.tracer.cancel();
    }

    pub(super) fn trace_press(&mut self, pt: PhysicalPoint) {
        self.trace.tracer.press(pt);
        self.draft = Some(ActiveDraft::Trace(vec![pt]));
    }

    pub(super) fn trace_drag(&mut self, pt: PhysicalPoint) -> bool {
        let more = self.trace.tracer.drag(pt);
        if more {
            if let Some(ActiveDraft::Trace(path)) = &mut self.draft {
                path.push(pt);
            }
        }
        more
    }

    /// 系统可能合并移动消息，快速划过时甚至只会收到按下和松开。
    pub fn end_pointer_at(&mut self, pt: PhysicalPoint) -> bool {
        if matches!(self.draft, Some(ActiveDraft::Trace(_))) {
            self.trace.tracer.drag(pt);
        }
        self.end_pointer()
    }

    pub(super) fn trace_release(&mut self) {
        self.trace.tracer.release(self.scale);
    }

    /// 白板和黑板盖住了桌面，要描的是板上画的东西，不算之前描的线。
    fn board_picture(&mut self) -> Option<CapturedFrame> {
        if self.board == BoardMode::Transparent {
            return None;
        }
        let mut bgra = vec![0; self.bounds.width as usize * self.bounds.height as usize * 4];
        let drawn = self.trace.tracer.without(&self.items);
        let all = std::mem::replace(&mut self.items, drawn);
        render_static_layer(self, &mut bgra);
        self.items = all;
        CapturedFrame::new(self.bounds, bgra).ok()
    }

    /// 取出下一个要在后台做的计算；上一个还没回来时没有。
    pub fn take_trace_job(&mut self) -> Option<TraceJob> {
        let path = self.trace.tracer.next()?;
        self.trace.tracer.running = true;
        Some(TraceJob {
            id: self.trace.id,
            path,
            limit: Limit {
                clip: PhysicalRect::new(0, 0, self.bounds.width, self.bounds.height),
                scale: self.scale,
            },
            board: self.board_picture(),
        })
    }

    /// 合入后台结果。
    pub fn finish_trace(&mut self, result: TraceResult) {
        if result.id != self.trace.id {
            return;
        }
        self.trace.tracer.running = false;
        let shown = |i: &usize| !self.hidden_colors[*i];
        let palette: Vec<Rgba> = (0..DRAW_COLORS.len())
            .filter(shown)
            .map(|i| DRAW_COLORS[i])
            .collect();
        let (color, thickness) = (self.current_color(), self.current_stroke_width());
        let before = self.items.clone();
        let make = |ring: &Ring, color| DrawItem::Pen {
            points: flatten(ring),
            color,
            thickness,
        };
        let tracer = &mut self.trace.tracer;
        let added = tracer.add(&mut self.items, result.found, color, &palette, make);
        if self.items.len() != before.len() {
            let after = std::mem::replace(&mut self.items, before);
            self.push_undo();
            self.items = after;
            self.static_dirty = true;
        }
        self.trace_hint = self.trace.tracer.miss();
        if added.is_some() && !std::mem::replace(&mut self.trace.told, true) {
            self.trace_hint = Some(self.trace.tracer.hint(&self.items));
        }
    }

    /// 滚轮换层。没有正在调的描边时返回 `false`。
    pub(crate) fn trace_wheel(&mut self, up: bool) -> bool {
        if self.click_through || self.tool != DrawTool::Trace {
            return false;
        }
        match self.trace.tracer.step(&mut self.items, up) {
            Step::Idle => return false,
            Step::Stay => self.trace_hint = self.trace.tracer.miss(),
            Step::Moved(_) => {
                self.redo_stack.clear();
                self.static_dirty = true;
            }
        }
        true
    }

    /// 选了颜色或粗细，正在调的描边跟着改。返回它有没有变。
    pub(super) fn restyle_trace(&mut self) -> bool {
        if self.tool != DrawTool::Trace {
            return false;
        }
        let Some(at) = self.trace.tracer.active(&self.items) else {
            return false;
        };
        let style = (self.current_color(), self.current_stroke_width());
        let mut changed = false;
        for item in &mut self.items[at] {
            if let DrawItem::Pen {
                color, thickness, ..
            } = item
            {
                changed |= (*color, *thickness) != style;
                (*color, *thickness) = style;
            }
        }
        self.static_dirty |= changed;
        changed
    }
}
