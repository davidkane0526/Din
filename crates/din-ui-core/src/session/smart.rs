//! 截图时在画面里找物体，和标注里的描边工具（[`super::trace`]）。
//!
//! 界面元素总是先选。滚轮滚到光标下最小的元素，还要往里滚，才在画面里找物体；
//! 桌面、图片、画布上没有元素可认，滚一下就找。找到的一次给出由内到外几层，
//! 每层都带着抠好的图，选中后按物体的形状截取，Q 键可以换回矩形。
//!
//! 找一次要零点几秒，放在界面线程会卡，所以由宿主放到后台：
//! [`CaptureSession::take_smart_job`] → [`SmartJob::run`] → [`CaptureSession::finish_smart_job`]。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{objects, Cutout, Object, View};

use super::keep::KeepState;
use super::snap::{encloses, nearly_same};
use super::trace::{self, Outline, Trace};
use super::{CaptureOutcome, CaptureSession, DragMode};
use crate::canvas::ToolKind;

pub(super) enum Task {
    /// 找出光标所在的物体。带上光标下的界面元素，由内到外，和它们重复的不要。
    Find(Vec<PhysicalRect>),
    /// 描出点中的物体的边缘。
    Trace(trace::Limit),
}

enum Done {
    /// 由内到外的几层，和默认选哪一层。
    Found(Vec<CapturedFrame>, usize),
    Traced(Vec<Outline>),
}

/// 一次后台计算。
pub struct SmartJob {
    epoch: u32,
    frame: Arc<CapturedFrame>,
    from: PhysicalPoint,
    scale: f32,
    stop: Arc<AtomicBool>,
    task: Task,
}

pub struct SmartResult {
    epoch: u32,
    from: PhysicalPoint,
    done: Done,
}

#[derive(Default)]
pub struct SmartState {
    /// 最近一次截出来分析的画面：光标所在窗口，或整块显示器。
    frame: Option<Arc<CapturedFrame>>,
    job: Option<SmartJob>,
    /// 正在后台算的这一次从哪里开始，和叫停它的开关。
    running: Option<(PhysicalPoint, Arc<AtomicBool>)>,
    /// 每次重新开始或作废加一，晚到的旧结果据此丢弃。
    epoch: u32,
    /// 找到的物体，由内到外，每层都是抠好的图。
    found: Vec<CapturedFrame>,
    /// 找到它们时光标在哪里，走远了就不算数。
    found_at: Option<PhysicalPoint>,
    /// 正选着哪一层。只有高亮或选区还正好是它的外框时才有效，见 [`CaptureSession::object`]。
    pub(super) level: Option<usize>,
    /// 按 Q 换成了矩形。
    plain: bool,
    /// 图是宿主给的（透明贴图），没有背景可以还原。
    given: bool,
    /// 每换一张抠图加一，渲染据此判断要不要重画。
    revision: u32,
    pub(super) trace: Option<Trace>,
    pub(super) keep: KeepState,
    /// 刚才的地方没有物体可找。
    pub(super) missed: bool,
}

impl SmartJob {
    pub fn run(self) -> SmartResult {
        let f = &*self.frame;
        let size = (f.width() as usize, f.height() as usize);
        let image = matches!(self.task, Task::Find(_));
        let view = View::new(&f.bgra, size.0, size.1).map(|v| v.stoppable(&self.stop));
        let (x, y) = (self.from.x - f.bounds.x, self.from.y - f.bounds.y);
        let (layers, best) = view.map_or((Vec::new(), 0), |v| {
            objects(v, x as usize, y as usize, self.scale, image)
        });
        let done = match self.task {
            Task::Find(elements) => {
                let (layers, best) = fresh(&layers, best, f.bounds, &elements, self.scale);
                Done::Found(layers, best)
            }
            Task::Trace(limit) => {
                let outlines = layers.into_iter().skip(best);
                let outlines = outlines.filter_map(|o| trace::outline(o.cut, f.bounds, limit));
                Done::Traced(outlines.collect())
            }
        };
        SmartResult {
            epoch: self.epoch,
            from: self.from,
            done,
        }
    }
}

/// 换成桌面坐标，去掉和界面元素重复的矩形；同样大但有圆角的留下，它和元素截出来不一样。
/// 默认选比最小的元素还小的，没有就选刚好不小于它的那一层。
fn fresh(
    layers: &[Object],
    best: usize,
    screen: PhysicalRect,
    elements: &[PhysicalRect],
    scale: f32,
) -> (Vec<CapturedFrame>, usize) {
    let tol = (3.0 * scale).round() as i32;
    let mut picks = Vec::new();
    let mut pick = 0;
    for (i, layer) in layers.iter().enumerate() {
        let Some(cut) = to_frame(&layer.cut, screen).filter(|c| c.bounds.width > 1) else {
            continue;
        };
        let same = |r: &PhysicalRect| nearly_same(r, &cut.bounds, tol);
        if is_rect(&cut) && (same(&screen) || elements.iter().any(same)) {
            continue;
        }
        let small = elements
            .first()
            .is_none_or(|r| encloses(r, &cut.bounds, tol) && !nearly_same(r, &cut.bounds, tol));
        if i <= best && small {
            pick = picks.len();
        }
        picks.push(cut);
    }
    (picks, pick)
}

/// 四个角都是实的，按形状截和截矩形一样。
fn is_rect(c: &CapturedFrame) -> bool {
    let w = c.width() as usize;
    let solid = |x: usize, y: usize| c.bgra[(y * w + x) * 4 + 3] >= 128;
    let (mut x0, mut y0, mut x1, mut y1) = (w, c.height() as usize, 0, 0);
    for i in 0..w * y0 {
        let (x, y) = (i % w, i / w);
        if solid(x, y) {
            (x0, x1) = (x0.min(x), x1.max(x));
            (y0, y1) = (y0.min(y), y1.max(y));
        }
    }
    // 太小的不论。直角偶尔会缺最尖上的一个点，看它旁边的两个。
    x1 < x0 + 4
        || y1 < y0 + 4
        || [(x0, x0 + 1), (x1, x1 - 1)].iter().all(|&(x, next)| {
            let rows = [(y0, y0 + 1), (y1, y1 - 1)];
            rows.iter()
                .all(|&(y, below)| solid(next, y) || solid(x, below))
        })
}

/// 去掉四周多出来的透明边，换成桌面坐标。
fn to_frame(c: &Cutout, screen: PhysicalRect) -> Option<CapturedFrame> {
    let around = PhysicalRect::new(
        screen.x + c.x,
        screen.y + c.y,
        c.width as u32,
        c.height as u32,
    );
    let tight = PhysicalRect::new(
        around.x + 1,
        around.y + 1,
        around.width.saturating_sub(2),
        around.height.saturating_sub(2),
    );
    let whole = CapturedFrame {
        bounds: around,
        bgra: c.bgra.clone(),
        transparent: true,
    };
    whole.crop_global(tight.intersect(&screen)?)
}

/// 一两个像素的抖动不算移动。
fn close(a: PhysicalPoint, b: PhysicalPoint) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) <= 6
}

impl CaptureSession {
    pub(super) fn smart_busy(&self) -> bool {
        self.smart.running.is_some()
    }

    /// 高亮或选中的正好是找到的物体时，给出抠好的图。选区被移动、改大小或重选后自动失效。
    pub(super) fn object(&self) -> Option<&CapturedFrame> {
        let object = self.smart.found.get(self.smart.level?)?;
        (self.active_highlight() == Some(object.bounds)).then_some(object)
    }

    /// 该按形状截取时的抠图；按 Q 换成矩形后为空。
    pub fn cut(&self) -> Option<&CapturedFrame> {
        self.object().filter(|_| !self.smart.plain)
    }

    /// 抠图的版本号，没有抠图时是 0。
    pub fn cut_revision(&self) -> u32 {
        self.cut().map_or(0, |_| self.smart.revision)
    }

    /// 直接给出一张抠好的图，用于给透明贴图补标注。
    pub fn set_cut(&mut self, cut: CapturedFrame) {
        self.selection = Some(cut.bounds);
        self.hovered_snap = None;
        self.smart.found = vec![cut];
        self.smart.level = Some(0);
        self.smart.given = true;
        self.smart.revision += 1;
    }

    /// 换上另一组抠图，返回原来的。
    pub(super) fn put_cut(
        &mut self,
        found: Vec<CapturedFrame>,
        level: Option<usize>,
        plain: bool,
    ) -> (Vec<CapturedFrame>, Option<usize>, bool) {
        let s = &mut self.smart;
        s.revision += 1;
        (
            std::mem::replace(&mut s.found, found),
            std::mem::replace(&mut s.level, level),
            std::mem::replace(&mut s.plain, plain),
        )
    }

    /// 物体四周加了边，换成新的图，选区跟着变。
    pub(super) fn replace_cut(&mut self, cut: CapturedFrame) {
        let s = &mut self.smart;
        if let Some(old) = s.level.and_then(|i| s.found.get_mut(i)) {
            self.selection = Some(cut.bounds);
            *old = cut;
            s.revision += 1;
        }
    }

    /// 完成时该用的画面：选的是物体就给抠好的图，否则为空。识别文字、长截图和录屏仍用整块矩形。
    pub fn take_cut_for(&mut self, outcome: &CaptureOutcome) -> Option<CapturedFrame> {
        let (CaptureOutcome::CopyImage(rect)
        | CaptureOutcome::SaveImage(rect)
        | CaptureOutcome::PinImage(rect)) = outcome
        else {
            return None;
        };
        self.cut().filter(|cut| cut.bounds == *rect).cloned()
    }

    /// 叫停正在算的，结果作废。
    pub(super) fn stop_smart(&mut self) {
        let s = &mut self.smart;
        if let Some((_, stop)) = s.running.take() {
            stop.store(true, Ordering::Relaxed);
            s.epoch += 1;
            s.job = None;
        }
    }

    /// 丢掉正在算的和已经找到的，选区不变。
    pub(super) fn drop_smart(&mut self) {
        self.stop_smart();
        let s = &mut self.smart;
        s.found.clear();
        if s.level.take().is_some() {
            self.snap_pick = None;
        }
        s.plain = false;
        s.missed = false;
        self.forget_keep();
    }

    /// 截出 `area` 的画面，同一块反复用。
    pub(super) fn smart_frame(&mut self, area: PhysicalRect) -> Option<Arc<CapturedFrame>> {
        let area = area.intersect(&self.desktop_bounds())?;
        let kept = self.smart.frame.take().filter(|f| f.bounds == area);
        self.smart.frame = kept.or_else(|| self.snapshot.crop_global(area).map(Arc::new));
        self.smart.frame.clone()
    }

    pub(super) fn screen_scale(&self) -> f32 {
        let m = self.monitor_for(self.cursor);
        m.map_or(1.0, |m| m.scale_factor().clamp(1.0, 3.0))
    }

    /// 从 `from` 开始算，还没算完的上一次作废。
    pub(super) fn ask_smart(&mut self, area: PhysicalRect, from: PhysicalPoint, task: Task) {
        let Some(frame) = self.smart_frame(area).filter(|f| f.bounds.contains(from)) else {
            return;
        };
        self.stop_smart();
        let stop = Arc::<AtomicBool>::default();
        self.smart.missed = false;
        self.smart.running = Some((from, Arc::clone(&stop)));
        self.smart.job = Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            from,
            scale: self.screen_scale(),
            stop,
            task,
        });
    }

    /// 取出要在后台做的计算。
    pub fn take_smart_job(&mut self) -> Option<SmartJob> {
        self.smart.job.take()
    }

    /// 合入后台结果。
    pub fn finish_smart_job(&mut self, result: SmartResult) {
        if result.epoch != self.smart.epoch {
            return;
        }
        self.smart.running = None;
        match result.done {
            Done::Traced(outlines) => self.finish_trace(outlines),
            Done::Found(found, best) => {
                if self.selection.is_some() || self.drag != DragMode::Idle {
                    return;
                }
                let hit = found.get(best).map(|f| f.bounds);
                self.smart.missed = hit.is_none() && result.from == self.cursor;
                // 算的时候鼠标已经离开了，就不再跳过去。
                if hit.is_some_and(|r| r.contains(self.cursor)) {
                    self.forget_keep();
                    self.smart.found = found;
                    self.smart.found_at = Some(self.cursor);
                    self.smart.plain = false;
                    self.smart.given = false;
                    self.pick_object(best);
                }
            }
        }
    }

    pub(super) fn pick_object(&mut self, level: usize) {
        if let Some(object) = self.smart.found.get(level) {
            self.snap_to(object.bounds);
            self.smart.level = Some(level);
            self.smart.revision += 1;
        }
    }

    /// 比光标下最小的元素还小：在画面里找物体。返回画面是否要更新。
    pub(super) fn search_object(&mut self) -> bool {
        if self.pin_image_bounds.is_some() || self.smart.missed {
            return false;
        }
        if let Some((from, _)) = &self.smart.running {
            if *from == self.cursor {
                return false;
            }
        }
        let window = self.snap_window_at(self.cursor).map(|w| w.bounds);
        let area = window.or_else(|| self.monitor_for(self.cursor).map(|m| m.bounds));
        let elements = self.snap_candidates(self.cursor);
        if let Some(area) = area {
            self.ask_smart(area, self.cursor, Task::Find(elements));
        }
        self.smart_busy()
    }

    /// 找到的物体，由内到外；光标已经走开就没有了。
    pub(super) fn found_here(&self) -> &[CapturedFrame] {
        let near = |p: PhysicalPoint| close(p, self.cursor);
        match self.object().is_some() || self.smart.found_at.is_some_and(near) {
            true => &self.smart.found,
            false => &[],
        }
    }

    /// 鼠标还在选着的物体上，高亮就不动；移开了回到界面元素。
    pub(super) fn keep_object(&mut self, pt: PhysicalPoint) -> bool {
        if self.smart.running.is_some() || self.smart.missed {
            let from = self.smart.running.as_ref().map(|(p, _)| *p);
            if !from.is_some_and(|p| close(p, pt)) {
                self.stop_smart();
            }
            self.smart.missed = false;
        }
        let keep = self.object().is_some_and(|o| o.bounds.contains(pt));
        if !keep && self.smart.level.take().is_some() {
            self.snap_out();
        }
        keep
    }

    /// Q 键：选的是画面里的物体时，在按形状截取和截成矩形之间切换。
    pub(super) fn toggle_cut(&mut self) -> bool {
        if self.pin_image_bounds.is_some() || self.smart.given || self.object().is_none() {
            return false;
        }
        self.smart.plain = !self.smart.plain;
        self.smart.revision += 1;
        self.hovered_action = self.selection.and_then(|_| self.hit_toolbar(self.cursor));
        true
    }

    /// 写在选区标签里的操作提示。
    pub(super) fn smart_hint(&self) -> Option<String> {
        if self.smart_busy() {
            return Some(tr!("正在识别…", "Finding the object…").into());
        }
        if self.pin_image_bounds.is_some() {
            return None;
        }
        if self.canvas.active_tool == Some(ToolKind::Trace) {
            return Some(self.trace_hint().into());
        }
        let rect = self.active_highlight()?;
        let hint = if self.selection.is_none() && self.smart.missed {
            tr!("里面没有更小的物体了", "Nothing smaller here")
        } else if self.smart.given || self.canvas.active_tool.is_some() {
            return None;
        } else if self.cut().is_some() {
            tr!("Q 截成矩形", "Q: as a rectangle")
        } else {
            self.object()?;
            tr!("Q 按形状截", "Q: as its shape")
        };
        Some(format!("{} × {}  ·  {hint}", rect.width, rect.height))
    }
}
