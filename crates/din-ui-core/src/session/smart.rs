//! 智能选区：点一下选中画面里的物体，滚轮换层，再抠出来或描出轮廓。
//!
//! 分割交给宿主在后台线程做：大片背景要算几百毫秒，放在界面线程会卡。
//! 流程是 [`CaptureSession::take_smart_job`] → [`SmartJob::run`] → [`CaptureSession::finish_smart_job`]。

use std::sync::Arc;

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{Cutout, Selector, View};

use super::{CaptureOutcome, CaptureSession};
use crate::canvas::{Ring, ToolKind};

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
    scale: f32,
    selector: Option<Selector>,
    step: Step,
}

/// 算好的结果；没有找到物体、或没有更大更小的一层时，`cut` 为空。
pub struct SmartResult {
    epoch: u32,
    selector: Option<Selector>,
    cut: Option<(CapturedFrame, Rings)>,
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
    rings: Rings,
    /// 每换一张抠图加一，渲染据此判断要不要重画。
    revision: u32,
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
            let cutout = self.selector.as_mut().filter(|_| moved)?.cutout(view, true);
            Some((
                to_frame(&cutout, f.bounds)?,
                to_rings(&cutout, f.bounds, self.scale),
            ))
        });
        SmartResult {
            epoch: self.epoch,
            cut: found,
            selector: self.selector,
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
        s.rings.clear();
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
        let Some(screen) = self.monitor_for(pt).map(|m| m.bounds) else {
            return true;
        };
        let reuse = self.smart.frame.take();
        let frame = reuse.filter(|f| f.bounds.contains(pt));
        let Some(frame) = frame.or_else(|| self.snapshot.crop_global(screen).map(Arc::new)) else {
            return true;
        };
        self.smart.frame = Some(Arc::clone(&frame));
        self.smart.epoch += 1;
        self.smart.job = Some(SmartJob {
            epoch: self.smart.epoch,
            frame,
            scale: self.screen_scale(),
            selector: None,
            step: Step::Click(pt),
        });
        self.smart.busy = true;
        true
    }

    /// 滚轮换到更大或更小的一层。上一次还没算完时忽略。
    pub(super) fn smart_wheel(&mut self, delta: i32) -> bool {
        if self.cut().is_none() || self.canvas.active_tool.is_some() {
            return false;
        }
        let (frame, scale) = (self.smart.frame.clone(), self.screen_scale());
        if let (false, Some(frame)) = (self.smart.busy, frame) {
            if let Some(selector) = self.smart.selector.take() {
                self.smart.job = Some(SmartJob {
                    epoch: self.smart.epoch,
                    frame,
                    scale,
                    selector: Some(selector),
                    step: if delta > 0 { Step::Grow } else { Step::Shrink },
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

    /// 合入后台结果，返回选区是否变了。
    pub fn finish_smart_job(&mut self, result: SmartResult) -> bool {
        if result.epoch != self.smart.epoch {
            return false;
        }
        self.smart.busy = false;
        if result.selector.is_some() {
            self.smart.selector = result.selector;
        }
        let Some((cut, rings)) = result.cut else {
            return false;
        };
        self.smart.rings = rings;
        self.set_cut(cut);
        self.hovered_action = self.hit_toolbar(self.cursor);
        true
    }

    /// E 键：把选中物体的轮廓变成可编辑的折线，选区换回能容下线宽的矩形。
    pub(super) fn outline_cut(&mut self) -> bool {
        let Some(rect) = self.cut().map(|c| c.bounds) else {
            return false;
        };
        let rings = std::mem::take(&mut self.smart.rings);
        if rings.is_empty() {
            return false;
        }
        self.smart.on = false;
        self.drop_smart();
        self.select_arrow_group_tool(ToolKind::Polyline);
        self.canvas.push_rings(rings);
        let pad = self.canvas.thickness.ceil() as i32 + 8;
        let room = PhysicalRect::from_ltrb(
            rect.x - pad,
            rect.y - pad,
            rect.right() + pad,
            rect.bottom() + pad,
        );
        self.selection = room.intersect(&self.desktop_bounds());
        true
    }

    /// 智能选区期间写在选区标签里的操作提示。
    pub(super) fn smart_hint(&self) -> Option<String> {
        if self.smart.busy {
            return Some(tr!("正在识别…", "Finding the object…").into());
        }
        if let Some(cut) = self.cut().filter(|_| self.smart.on) {
            let hint = tr!(
                "滚轮换层  ·  E 描边  ·  Q 退出",
                "Wheel: resize  ·  E: outline  ·  Q: exit"
            );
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
