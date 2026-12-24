//! 点一下找出画面里的物体，两处用到：截图时的智能选区（只选中、截取），和标注里的描边工具
//! （画出物体的边缘）。
//!
//! 分割交给宿主在后台线程做：大片背景要算几百毫秒，放在界面线程会卡。
//! 流程是 [`CaptureSession::take_smart_job`] → [`SmartJob::run`] → [`CaptureSession::finish_smart_job`]。

use std::sync::Arc;

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{Cutout, Selector, View};

use super::{CaptureOutcome, CaptureSession};
use crate::canvas::{Annotation, Ring, ToolKind};

/// 轮廓：几圈首尾相接的顶点，和每段的弯曲控制点，桌面坐标。
type Rings = Vec<Ring>;

enum Step {
    Click(PhysicalPoint),
    Grow,
    Shrink,
}

/// 一次后台计算。
pub struct SmartJob {
    epoch: u32,
    frame: Arc<CapturedFrame>,
    selector: Option<Selector>,
    step: Step,
    /// 描边工具要的是轮廓：限在这个范围里，按这个屏幕缩放取顶点。为空时要的是抠图。
    outline: Option<(PhysicalRect, f32)>,
}

enum Found {
    Cut(CapturedFrame),
    Outline(Outline),
}

/// 一次描边的结果。
struct Outline {
    rings: Rings,
    /// 物体盖住的地方，再点里面就换到外面一层。
    mask: Cutout,
    origin: PhysicalPoint,
}

/// 算好的结果；没有找到物体、或没有更大更小的一层时，`found` 为空。
pub struct SmartResult {
    epoch: u32,
    selector: Option<Selector>,
    found: Option<Found>,
    outline: bool,
    /// 在刚描好的物体上换到外面一层。
    again: bool,
}

/// 刚描好的一圈，还没被撤销或改动时，再点一次就换成外面一层。
struct Trace {
    /// 换层时借给后台，算完还回来。
    selector: Option<Selector>,
    outline: Outline,
    /// 在标注列表里从第几项开始。
    first: usize,
}

#[derive(Default)]
pub struct SmartState {
    /// 点击就选物体，而不是拉选区。
    on: bool,
    /// 光标所在显示器的画面，第一次点击时截出来，之后反复用。
    frame: Option<Arc<CapturedFrame>>,
    selector: Option<Selector>,
    job: Option<SmartJob>,
    busy: bool,
    /// 每次重新点击加一，晚到的旧结果据此丢弃。
    epoch: u32,
    /// 抠好的图。只有选区还正好是它的外框时才有效，见 [`CaptureSession::cut`]。
    cut: Option<CapturedFrame>,
    /// 每换一张抠图加一，渲染据此判断要不要重画。
    revision: u32,
    trace: Option<Trace>,
    /// 刚才点的地方没有物体可描。
    missed: bool,
}

impl SmartJob {
    pub fn run(mut self) -> SmartResult {
        let f = &*self.frame;
        let view = View::new(&f.bgra, f.width() as usize, f.height() as usize);
        let found = view.and_then(|view| {
            let moved = match self.step {
                Step::Click(pt) => {
                    let (x, y) = (pt.x - f.bounds.x, pt.y - f.bounds.y);
                    self.selector = Selector::click(view, x as usize, y as usize);
                    self.selector.is_some()
                }
                Step::Grow => self.selector.as_mut()?.grow(view),
                Step::Shrink => self.selector.as_mut()?.shrink(view),
            };
            let selector = self.selector.as_mut().filter(|_| moved)?;
            let Some((clip, scale)) = self.outline else {
                return to_frame(&selector.cutout(view, true), f.bounds).map(Found::Cut);
            };
            // 点在空白背景上时没有边缘可画。
            if selector.is_backdrop() {
                return None;
            }
            let mut mask = selector.cutout(view, false);
            clip_to(&mut mask, f.bounds, clip);
            let rings = to_rings(&mask, f.bounds, scale);
            (!rings.is_empty()).then_some(Found::Outline(Outline {
                rings,
                mask,
                origin: PhysicalPoint::new(f.bounds.x, f.bounds.y),
            }))
        });
        SmartResult {
            epoch: self.epoch,
            found,
            selector: self.selector,
            outline: self.outline.is_some(),
            again: matches!(self.step, Step::Grow),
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

impl Outline {
    fn contains(&self, pt: PhysicalPoint) -> bool {
        let m = &self.mask;
        let (x, y) = (pt.x - self.origin.x - m.x, pt.y - self.origin.y - m.y);
        let inside = x >= 0 && y >= 0 && x < m.width as i32 && y < m.height as i32;
        inside && m.alpha[y as usize * m.width + x as usize] >= 128
    }
}

/// 选区以外的部分不画。
fn clip_to(c: &mut Cutout, screen: PhysicalRect, clip: PhysicalRect) {
    for (i, a) in c.alpha.iter_mut().enumerate() {
        let pt = PhysicalPoint::new(
            screen.x + c.x + (i % c.width) as i32,
            screen.y + c.y + (i / c.width) as i32,
        );
        if !clip.contains(pt) {
            *a = 0;
        }
    }
}

/// `scale` 是屏幕缩放：高分屏上控点画得大，顶点也要相应稀一些。
fn to_rings(c: &Cutout, screen: PhysicalRect, scale: f32) -> Rings {
    let to_px = |v: f32, from: i32, len: u32| from + (v.round() as i32).clamp(0, len as i32 - 1);
    let to_pt = |p: din_segment::Pt| {
        PhysicalPoint::new(
            to_px(p.0, screen.x, screen.width),
            to_px(p.1, screen.y, screen.height),
        )
    };
    let mut rings: Rings = Vec::new();
    for ring in c.curves(2.5 * scale) {
        let (mut points, controls): (Vec<_>, Vec<_>) = ring
            .into_iter()
            .map(|(p, ctrl)| (to_pt(p), ctrl.map(to_pt)))
            .unzip();
        if points.len() > 1 {
            points.extend(points.first().copied());
            rings.push((points, controls));
        }
    }
    rings
}

impl CaptureSession {
    pub fn smart_on(&self) -> bool {
        self.smart.on
    }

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
        self.smart.cut = Some(cut);
        self.smart.revision += 1;
    }

    /// 完成时该用的画面：选中了物体就给抠好的图，否则为空。识别文字、长截图和录屏仍用整块矩形。
    pub fn take_cut_for(&mut self, outcome: &CaptureOutcome) -> Option<CapturedFrame> {
        let (CaptureOutcome::CopyImage(rect)
        | CaptureOutcome::SaveImage(rect)
        | CaptureOutcome::PinImage(rect)) = outcome
        else {
            return None;
        };
        self.smart.cut.take_if(|cut| cut.bounds == *rect)
    }

    /// 丢掉正在算的和已经选中的物体，选区不变。
    pub(super) fn drop_smart(&mut self) {
        let s = &mut self.smart;
        s.epoch += 1;
        s.busy = false;
        s.job = None;
        s.selector = None;
        s.cut = None;
    }

    /// Q 键：开关智能选区。已选中物体时关闭，选区留作普通矩形。
    pub(super) fn toggle_smart(&mut self) -> bool {
        if self.pin_image_bounds.is_some() {
            return false;
        }
        self.smart.on = !self.smart.on;
        self.drop_smart();
        self.hover_snap(self.cursor);
        if self.selection.is_some() {
            self.hovered_snap = None;
        }
        true
    }

    /// `pt` 所在显示器的画面，截一次反复用。
    fn screen_frame(&mut self, pt: PhysicalPoint) -> Option<Arc<CapturedFrame>> {
        let screen = self.monitor_for(pt)?.bounds;
        let kept = self.smart.frame.take().filter(|f| f.bounds == screen);
        self.smart.frame = kept.or_else(|| self.snapshot.crop_global(screen).map(Arc::new));
        self.smart.frame.clone()
    }

    fn screen_scale(&self) -> f32 {
        let m = self.monitor_for(self.cursor);
        m.map_or(1.0, |m| m.scale_factor().clamp(1.0, 3.0))
    }

    /// 点击是否由智能选区处理。正在用标注工具时照常画标注。
    pub(super) fn smart_click(&mut self, pt: PhysicalPoint) -> bool {
        if !self.smart.on || self.canvas.active_tool.is_some() {
            return false;
        }
        // 再点一次已选中的物体不重来，免得把滚轮换好的层丢了，双击复制也靠它。
        let hit = |cut: &CapturedFrame| {
            let p = cut.pixel_at_global(pt);
            p.is_some_and(|p| p.a >= 128)
        };
        if self.cut().is_some_and(hit) {
            return true;
        }
        let Some(frame) = self.screen_frame(pt) else {
            return true;
        };
        self.smart.epoch += 1;
        self.smart.job = Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            selector: None,
            step: Step::Click(pt),
            outline: None,
        });
        self.smart.busy = true;
        true
    }

    /// 滚轮换到更大或更小的一层。上一次还没算完时忽略。
    pub(super) fn smart_wheel(&mut self, delta: i32) -> bool {
        if self.cut().is_none() || self.canvas.active_tool.is_some() {
            return false;
        }
        let frame = self.smart.frame.clone();
        if let (false, Some(frame)) = (self.smart.busy, frame) {
            if let Some(selector) = self.smart.selector.take() {
                self.smart.job = Some(SmartJob {
                    epoch: self.smart.epoch,
                    frame,
                    selector: Some(selector),
                    step: if delta > 0 { Step::Grow } else { Step::Shrink },
                    outline: None,
                });
                self.smart.busy = true;
            }
        }
        true
    }

    /// 取出等着在后台做的计算。
    pub fn take_smart_job(&mut self) -> Option<SmartJob> {
        self.smart.job.take()
    }

    /// 上一次描的还原样留在标注最后，没有撤销、拖动过。
    fn trace_untouched(&self) -> bool {
        self.smart.trace.as_ref().is_some_and(|t| {
            let items = self.canvas.items.get(t.first..).unwrap_or_default();
            items.len() == t.outline.rings.len()
                && items.iter().zip(&t.outline.rings).all(|(item, ring)| {
                    matches!(item, Annotation::Polyline { points, controls, .. }
                        if *points == ring.0 && *controls == ring.1)
                })
        })
    }

    /// 合入后台结果，返回选区是否变了。
    pub fn finish_smart_job(&mut self, result: SmartResult) -> bool {
        if result.epoch != self.smart.epoch {
            return false;
        }
        self.smart.busy = false;
        if result.outline {
            self.finish_trace(result);
            return false;
        }
        if result.selector.is_some() {
            self.smart.selector = result.selector;
        }
        let Some(Found::Cut(cut)) = result.found else {
            return false;
        };
        self.set_cut(cut);
        self.hovered_action = self.hit_toolbar(self.cursor);
        true
    }

    fn finish_trace(&mut self, result: SmartResult) {
        let current = self.canvas.active_tool == Some(ToolKind::Trace);
        if !current || (result.again && !self.trace_untouched()) {
            return;
        }
        let Some(Found::Outline(outline)) = result.found else {
            self.smart.missed = true;
            if let Some(trace) = self.smart.trace.as_mut().filter(|_| result.again) {
                trace.selector = result.selector;
            }
            return;
        };
        if let Some(old) = self.smart.trace.take_if(|_| result.again) {
            self.canvas.items.truncate(old.first);
        }
        self.pad_cut();
        let first = self.canvas.items.len();
        self.canvas.push_rings(outline.rings.clone());
        self.smart.trace = Some(Trace {
            selector: result.selector,
            outline,
            first,
        });
    }

    /// 选区紧贴着抠出来的物体，四周加一圈透明，边缘线才不会被裁掉一半。
    fn pad_cut(&mut self) {
        let pad = (self.canvas.thickness / 2.0).ceil() as i32 + 1;
        let desktop = self.desktop_bounds();
        let Some(cut) = self.cut() else {
            return;
        };
        let b = cut.bounds;
        let edge = (0..b.width as i32)
            .flat_map(|x| [(x, 0), (x, b.height as i32 - 1)])
            .chain((0..b.height as i32).flat_map(|y| [(0, y), (b.width as i32 - 1, y)]))
            .any(|(x, y)| {
                let p = cut.pixel_at_global(PhysicalPoint::new(b.x + x, b.y + y));
                p.is_some_and(|p| p.a > 0)
            });
        let around =
            PhysicalRect::from_ltrb(b.x - pad, b.y - pad, b.right() + pad, b.bottom() + pad);
        let (Some(around), true) = (around.intersect(&desktop), edge) else {
            return;
        };
        let stride = around.width as usize * 4;
        let mut bgra = [255, 255, 255, 0].repeat((around.width * around.height) as usize);
        for (y, row) in cut.bgra.chunks_exact(b.width as usize * 4).enumerate() {
            let at = ((b.y - around.y) as usize + y) * stride + (b.x - around.x) as usize * 4;
            bgra[at..at + row.len()].copy_from_slice(row);
        }
        self.set_cut(CapturedFrame {
            bounds: around,
            bgra,
            transparent: true,
        });
    }

    /// 描边工具点了一下：描出点中的物体；点在刚描好的物体里，就换成外面更大的一层。
    pub(super) fn trace_click(&mut self, pt: PhysicalPoint) {
        let (Some(clip), Some(frame)) = (self.selection, self.screen_frame(pt)) else {
            return;
        };
        let mut selector = None;
        if self.trace_untouched() {
            let trace = self.smart.trace.as_mut();
            if let Some(trace) = trace.filter(|t| t.outline.contains(pt)) {
                selector = trace.selector.take();
                // 正在换层时又点一下，等这次算完。
                if selector.is_none() && self.smart.busy {
                    return;
                }
            }
        }
        let step = match selector {
            Some(_) => Step::Grow,
            None => Step::Click(pt),
        };
        self.smart.missed = false;
        self.smart.epoch += 1;
        self.smart.busy = true;
        self.smart.job = Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            selector,
            step,
            outline: Some((clip, self.screen_scale())),
        });
    }

    /// 智能选区期间写在选区标签里的操作提示。
    pub(super) fn smart_hint(&self) -> Option<String> {
        if self.smart.busy {
            return Some(tr!("正在识别…", "Finding the object…").into());
        }
        if self.canvas.active_tool == Some(ToolKind::Trace) && self.pin_image_bounds.is_none() {
            let hint = match (self.smart.missed, self.trace_untouched()) {
                (true, true) => tr!("外面没有更大的物体了", "Nothing larger around it"),
                (true, false) => tr!(
                    "这里没有找到物体，换个地方点",
                    "No object here, try another spot"
                ),
                (false, true) => tr!(
                    "再点一下，换到外面一层",
                    "Click again for the next larger one"
                ),
                (false, false) => tr!(
                    "点一下物体，画出它的边缘",
                    "Click an object to draw its edge"
                ),
            };
            return Some(hint.into());
        }
        let choosing = self.smart.on && self.canvas.active_tool.is_none();
        if let Some(cut) = self.cut().filter(|_| choosing) {
            let hint = tr!("滚轮换层  ·  Q 退出", "Wheel: larger/smaller  ·  Q: exit");
            return Some(format!("{} × {}  ·  {hint}", cut.width(), cut.height()));
        }
        let picking = self.smart.on && self.selection.is_none();
        picking.then(|| {
            tr!(
                "点一下选中物体  ·  Q 退出",
                "Click an object to select it  ·  Q: exit"
            )
            .into()
        })
    }
}
