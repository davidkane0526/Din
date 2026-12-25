//! 描边：点一下桌面上的物体，把它的边缘画成一圈笔迹；再点一下换到外面一层。没找到时在
//! [`ScreenDrawState::trace_hint`] 留下提示。
//!
//! 截屏和计算由宿主放到后台：[`ScreenDrawState::take_trace_job`] → [`TraceJob::run`]
//! → [`ScreenDrawState::finish_trace`]。

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{objects, View};

use super::super::render::render_static_layer;
use super::types::{BoardMode, DrawItem, DrawTool};
use super::ScreenDrawState;
use crate::canvas::{sample_quad_bezier, Ring};
use crate::session::trace::{self, Limit, Outline};

/// 刚描好的一圈，还没被撤销或擦除时，再点一次就换成外面一层。
struct Traced {
    /// 点中的物体和它外面几层，由内到外。
    outlines: Vec<Outline>,
    level: usize,
    /// 在标注列表里从第几项开始。
    first: usize,
    items: Vec<DrawItem>,
}

#[derive(Default)]
pub(super) struct TraceState {
    /// 每次点击或换工具加一，晚到的旧结果据此丢弃。
    id: u32,
    job: Option<TraceJob>,
    last: Option<Traced>,
}

/// 一次后台计算。
pub struct TraceJob {
    id: u32,
    from: PhysicalPoint,
    limit: Limit,
    /// 白板和黑板上直接用画布，不截屏。
    board: Option<CapturedFrame>,
}

pub struct TraceResult {
    id: u32,
    outlines: Vec<Outline>,
}

impl TraceJob {
    /// `capture` 截取画布所在的显示器，不含画布自己；只在需要时调用。
    pub fn run(self, capture: impl FnOnce() -> Option<CapturedFrame>) -> TraceResult {
        let outlines = self.board.or_else(capture).and_then(|p| {
            // 画布上的坐标都从显示器左上角算起。
            let local = PhysicalRect::new(0, 0, p.width(), p.height());
            let view = View::new(&p.bgra, p.width() as usize, p.height() as usize)?;
            let (x, y) = (self.from.x as usize, self.from.y as usize);
            let (layers, best) = objects(view, x, y, self.limit.scale, false);
            let layers = layers.into_iter().skip(best);
            Some(
                layers
                    .filter_map(|o| trace::outline(o.cut, local, self.limit))
                    .collect(),
            )
        });
        TraceResult {
            id: self.id,
            outlines: outlines.unwrap_or_default(),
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

impl ScreenDrawState {
    /// 放弃正在算的和上次的结果；已经画出来的留着。
    pub(crate) fn cancel_trace(&mut self) {
        self.trace = TraceState {
            id: self.trace.id.wrapping_add(1),
            ..TraceState::default()
        };
    }

    /// 上一次描的还原样留在标注最后。
    fn trace_untouched(&self) -> bool {
        let last = self.trace.last.as_ref();
        last.is_some_and(|t| self.items.get(t.first..) == Some(&t.items[..]))
    }

    /// 点在刚描好的物体里就换到外面一层，否则从这里重新找。
    pub(super) fn trace_click(&mut self, pt: PhysicalPoint) {
        let clip = PhysicalRect::new(0, 0, self.bounds.width, self.bounds.height);
        if !clip.contains(pt) {
            return;
        }
        self.trace.id = self.trace.id.wrapping_add(1);
        self.trace.job = None;
        if self.trace_untouched() {
            let last = self.trace.last.as_mut();
            if let Some(t) = last.filter(|t| t.outlines[t.level].contains(pt)) {
                if t.level + 1 < t.outlines.len() {
                    t.level += 1;
                    self.redo_stack.clear();
                    self.draw_trace();
                } else {
                    self.trace_hint = Some(tr!("外面没有更大的物体了", "Nothing larger around it"));
                }
                return;
            }
        }
        self.trace.job = Some(TraceJob {
            id: self.trace.id,
            from: pt,
            limit: Limit {
                clip,
                scale: self.scale,
            },
            board: self.board_picture(),
        });
    }

    /// 白板和黑板盖住了桌面，要描的是板上画的东西。
    fn board_picture(&self) -> Option<CapturedFrame> {
        if self.board == BoardMode::Transparent {
            return None;
        }
        let mut bgra = vec![0; self.bounds.width as usize * self.bounds.height as usize * 4];
        render_static_layer(self, &mut bgra);
        CapturedFrame::new(self.bounds, bgra).ok()
    }

    pub fn take_trace_job(&mut self) -> Option<TraceJob> {
        self.trace.job.take()
    }

    /// 合入后台结果。
    pub fn finish_trace(&mut self, result: TraceResult) {
        if result.id != self.trace.id || self.tool != DrawTool::Trace {
            return;
        }
        if result.outlines.is_empty() {
            self.trace_hint = Some(tr!(
                "这里没有找到物体，换个地方点",
                "No object here, try another spot"
            ));
            return;
        }
        self.push_undo();
        self.trace.last = Some(Traced {
            outlines: result.outlines,
            level: 0,
            first: self.items.len(),
            items: Vec::new(),
        });
        self.draw_trace();
    }

    /// 画出当前这一层，换层时替换刚才那一圈，撤销一次就整个去掉。
    fn draw_trace(&mut self) {
        let (color, thickness) = (self.current_color(), self.current_stroke_width());
        if let Some(t) = &mut self.trace.last {
            self.items.truncate(t.first);
            let rings = t.outlines[t.level].rings.iter();
            t.items = rings
                .map(|ring| DrawItem::Pen {
                    points: flatten(ring),
                    color,
                    thickness,
                })
                .collect();
            self.items.extend_from_slice(&t.items);
            self.static_dirty = true;
        }
    }
}
