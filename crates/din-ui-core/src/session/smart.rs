//! 截图时在后台看画面：找出光标下的物体当作吸附候选（[`super::object`]）、去掉物体周围的背景，
//! 以及标注里的描边工具（[`super::trace`]）。
//!
//! 大片背景要算几百毫秒，放在界面线程会卡，所以都由宿主放到后台：
//! [`CaptureSession::take_smart_job`] → [`SmartJob::run`] → [`CaptureSession::finish_smart_job`]，
//! 合入结果后再取一次，直到没有新的计算。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{Cutout, Selector, View};

use super::object::{self, Finding};
use super::trace::{self, Outline, Trace};
use super::{CaptureOutcome, CaptureSession};
use crate::canvas::ToolKind;

pub(super) enum Task {
    /// 找出这一点所在的物体。
    Find(PhysicalPoint),
    /// 接着找外面几层。
    Widen(u32, Selector),
    /// 抠出外框是第一个矩形的那一层；第二个是当时的选区。
    Cut(u32, Selector, PhysicalRect, PhysicalRect),
    /// 描边：从一点开始，或在上次的基础上往外一层。
    Trace(Option<Selector>, trace::Limit),
}

pub(super) enum Done {
    Found(Option<Finding>),
    Widened(u32, Selector, Vec<(PhysicalRect, bool)>),
    Cut(u32, Selector, PhysicalRect, Option<CapturedFrame>),
    /// 最后一项表示是不是在上次的基础上往外一层。
    Traced(Option<Selector>, Option<Outline>, bool),
}

/// 一次后台计算。
pub struct SmartJob {
    epoch: u32,
    frame: Arc<CapturedFrame>,
    stop: Arc<AtomicBool>,
    task: Task,
}

pub struct SmartResult {
    epoch: u32,
    frame: Arc<CapturedFrame>,
    /// 中途被叫停，没有算完。
    stopped: bool,
    done: Done,
}

#[derive(Default)]
pub struct SmartState {
    /// 最近一次截出来分析的画面：光标所在窗口，或整块显示器。
    frame: Option<Arc<CapturedFrame>>,
    /// 用户按键或点击要的计算，优先于悬停时的查找。
    job: Option<SmartJob>,
    busy: bool,
    /// 每次有新的按键或点击加一，晚到的旧结果据此丢弃。
    epoch: u32,
    pub(super) hover: object::Hover,
    /// 抠好的图。只有选区还正好是它的外框时才有效，见 [`CaptureSession::cut`]。
    cut: Option<CapturedFrame>,
    /// 去掉背景之前的选区，再按一次还原。
    plain: Option<PhysicalRect>,
    /// 每换一张抠图加一，渲染据此判断要不要重画。
    revision: u32,
    pub(super) trace: Option<Trace>,
    /// 刚才点的地方没有物体可描。
    pub(super) missed: bool,
}

impl SmartJob {
    pub fn run(self) -> SmartResult {
        let f = &*self.frame;
        let size = (f.width() as usize, f.height() as usize);
        let view = View::new(&f.bgra, size.0, size.1).map(|v| v.stoppable(&self.stop));
        let local =
            |pt: PhysicalPoint| ((pt.x - f.bounds.x) as usize, (pt.y - f.bounds.y) as usize);
        let done = match (self.task, view) {
            (Task::Find(pt), view) => {
                let (x, y) = local(pt);
                let selector = view.and_then(|v| Selector::click(v, x, y));
                Done::Found(
                    selector
                        .zip(view)
                        .map(|(s, v)| object::finding(s, v, f.bounds)),
                )
            }
            (Task::Widen(id, mut s), view) => {
                let rects = view.map(|v| object::widen(&mut s, v, f.bounds));
                Done::Widened(id, s, rects.unwrap_or_default())
            }
            (Task::Cut(id, mut s, rect, selection), view) => {
                let cut = view.and_then(|v| {
                    // 上次停在哪一层不一定，先往里找，再往外找。
                    let there = |s: &Selector| object::rect_of(s, v, f.bounds) == rect;
                    while !there(&s) && s.shrink(v) {}
                    while !there(&s) && s.grow(v) {}
                    to_frame(&s.cutout(v, true), f.bounds)
                });
                Done::Cut(id, s, selection, cut)
            }
            (Task::Trace(mut selector, limit), view) => {
                let again = selector.is_some();
                let outline = view.and_then(|v| {
                    if let Some(s) = selector.as_mut() {
                        s.grow(v).then_some(())?;
                    } else {
                        let (x, y) = local(limit.start);
                        selector = Selector::click(v, x, y);
                    }
                    trace::outline(selector.as_mut()?, v, f.bounds, limit)
                });
                Done::Traced(selector, outline, again)
            }
        };
        SmartResult {
            epoch: self.epoch,
            stopped: self.stop.load(Ordering::Relaxed),
            frame: self.frame,
            done,
        }
    }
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

impl CaptureSession {
    pub(super) fn smart_busy(&self) -> bool {
        self.smart.busy
    }

    /// 当前有效的抠图。选区被移动、改大小或重选后自动失效，变回普通矩形。
    pub fn cut(&self) -> Option<&CapturedFrame> {
        let cut = self.smart.cut.as_ref()?;
        (self.selection == Some(cut.bounds)).then_some(cut)
    }

    /// 抠图的版本号，没有抠图时是 0。
    pub fn cut_revision(&self) -> u32 {
        self.cut().map_or(0, |_| self.smart.revision)
    }

    /// 直接给出一张抠好的图，用于给透明贴图补标注。
    pub fn set_cut(&mut self, cut: CapturedFrame) {
        self.selection = Some(cut.bounds);
        self.hovered_snap = None;
        self.smart.plain = None;
        self.smart.cut = Some(cut);
        self.smart.revision += 1;
    }

    /// 完成时该用的画面：去掉了背景就给抠好的图，否则为空。识别文字、长截图和录屏仍用整块矩形。
    pub fn take_cut_for(&mut self, outcome: &CaptureOutcome) -> Option<CapturedFrame> {
        let (CaptureOutcome::CopyImage(rect)
        | CaptureOutcome::SaveImage(rect)
        | CaptureOutcome::PinImage(rect)) = outcome
        else {
            return None;
        };
        self.smart.cut.take_if(|cut| cut.bounds == *rect)
    }

    /// 丢掉正在算的和已经抠好的图，选区不变。
    pub(super) fn drop_smart(&mut self) {
        let s = &mut self.smart;
        s.epoch += 1;
        s.busy = false;
        s.job = None;
        s.cut = None;
        s.hover.cut_next = false;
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

    /// 排上一次用户要的计算，还没算完的上一次作废。
    pub(super) fn ask_smart(&mut self, frame: Arc<CapturedFrame>, task: Task) {
        self.smart.hover.stop();
        self.smart.epoch += 1;
        self.smart.busy = true;
        self.smart.job = Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            stop: Arc::default(),
            task,
        });
    }

    /// Q 键：选中的是画面里的物体时，去掉它周围的背景；再按一次还原成矩形。
    pub(super) fn toggle_cut(&mut self) -> bool {
        if self.pin_image_bounds.is_some() || self.smart.busy {
            return false;
        }
        if self.cut().is_some() {
            let Some(plain) = self.smart.plain.take() else {
                return false;
            };
            self.smart.cut = None;
            self.selection = Some(plain);
            return true;
        }
        let Some(rect) = self.selection else {
            return false;
        };
        let Some((object, level)) = self.object_like(rect) else {
            return false;
        };
        let id = object.id;
        match object.source.take() {
            Some((frame, selector)) => {
                self.ask_smart(frame, Task::Cut(id, selector, level, rect));
            }
            // 后台还在用它找外面几层，叫停后还回来再抠。
            None => {
                self.smart.hover.stop();
                self.smart.hover.cut_next = true;
            }
        }
        true
    }

    fn cut_if_waiting(&mut self) {
        if std::mem::take(&mut self.smart.hover.cut_next) {
            self.toggle_cut();
        }
    }

    /// 取出要在后台做的计算；没有按键或点击要的，就看看光标下有没有物体要找。
    pub fn take_smart_job(&mut self) -> Option<SmartJob> {
        if let Some(job) = self.smart.job.take() {
            return Some(job);
        }
        let (frame, task) = self.next_hover_task()?;
        Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            stop: self.smart.hover.start(self.cursor),
            task,
        })
    }

    /// 合入后台结果，返回选区是否变了。
    pub fn finish_smart_job(&mut self, result: SmartResult) -> bool {
        let current = result.epoch == self.smart.epoch;
        match result.done {
            Done::Found(finding) => self.finish_find(finding, result.frame, result.stopped),
            Done::Widened(id, selector, rects) => {
                self.finish_widen(id, (result.frame, selector), rects, result.stopped);
                self.cut_if_waiting();
            }
            Done::Cut(id, selector, rect, cut) => {
                self.smart.hover.give_back(id, (result.frame, selector));
                if !current {
                    self.cut_if_waiting();
                    return false;
                }
                self.smart.busy = false;
                if let Some(cut) = cut.filter(|_| self.selection == Some(rect)) {
                    self.set_cut(cut);
                    self.smart.plain = Some(rect);
                    self.hovered_action = self.hit_toolbar(self.cursor);
                    return true;
                }
            }
            Done::Traced(selector, outline, again) if current => {
                self.smart.busy = false;
                self.finish_trace(selector, outline, again);
            }
            Done::Traced(..) => {}
        }
        false
    }

    /// 写在选区标签里的操作提示。
    pub(super) fn smart_hint(&self) -> Option<String> {
        if self.smart.busy {
            return Some(tr!("正在识别…", "Finding the object…").into());
        }
        if self.pin_image_bounds.is_some() {
            return None;
        }
        if self.canvas.active_tool == Some(ToolKind::Trace) {
            return Some(self.trace_hint().into());
        }
        let rect = self
            .selection
            .filter(|_| self.canvas.active_tool.is_none())?;
        let hint = if self.cut().is_some() {
            self.smart.plain?;
            tr!("Q 还原背景", "Q: restore background")
        } else {
            self.object_level(rect)?;
            tr!("Q 去掉背景", "Q: remove background")
        };
        Some(format!("{} × {}  ·  {hint}", rect.width, rect.height))
    }
}
