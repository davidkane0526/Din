//! 标注里的描边工具：点一下物体，把它的边缘画成闭合折线；再点一下换到外面一层。

use din_core::{tr, CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::Cutout;

use super::smart::Task;
use super::CaptureSession;
use crate::canvas::{Annotation, Ring, ToolKind};

/// 轮廓：几圈首尾相接的顶点，和每段的弯曲控制点，桌面坐标。
type Rings = Vec<Ring>;

/// 画在什么范围里，按多大的屏幕缩放取顶点。
#[derive(Clone, Copy)]
pub(crate) struct Limit {
    pub(crate) clip: PhysicalRect,
    pub(crate) scale: f32,
}

/// 一次描边的结果。
pub(crate) struct Outline {
    pub(crate) rings: Rings,
    /// 物体盖住的地方，再点里面就换到外面一层。
    mask: Cutout,
    origin: PhysicalPoint,
}

/// 刚描好的一圈，还没被撤销或改动时，再点一次就换成外面一层。
pub(super) struct Trace {
    /// 点中的物体和它外面几层，由内到外。
    outlines: Vec<Outline>,
    level: usize,
    /// 在标注列表里从第几项开始。
    first: usize,
}

/// 描出一层物体的边缘，全在选区外面时返回 `None`。
pub(crate) fn outline(mut mask: Cutout, frame: PhysicalRect, limit: Limit) -> Option<Outline> {
    clip_to(&mut mask, frame, limit.clip);
    let rings = to_rings(&mask, frame, limit.scale);
    (!rings.is_empty()).then_some(Outline {
        rings,
        mask,
        origin: PhysicalPoint::new(frame.x, frame.y),
    })
}

impl Outline {
    pub(crate) fn contains(&self, pt: PhysicalPoint) -> bool {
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
    /// 上一次描的还原样留在标注最后，没有撤销、拖动过。
    fn trace_untouched(&self) -> bool {
        self.smart.trace.as_ref().is_some_and(|t| {
            let items = self.canvas.items.get(t.first..).unwrap_or_default();
            let rings = &t.outlines[t.level].rings;
            items.len() == rings.len()
                && items.iter().zip(rings).all(|(item, ring)| {
                    matches!(item, Annotation::Polyline { points, controls, .. }
                        if *points == ring.0 && *controls == ring.1)
                })
        })
    }

    pub(super) fn finish_trace(&mut self, outlines: Vec<Outline>) {
        if self.canvas.active_tool != Some(ToolKind::Trace) {
            return;
        }
        self.smart.missed = outlines.is_empty();
        if self.smart.missed {
            return;
        }
        self.restore_area();
        self.pad_cut();
        self.smart.trace = Some(Trace {
            outlines,
            level: 0,
            first: self.canvas.items.len(),
        });
        self.draw_trace();
        self.sync_keep();
    }

    fn draw_trace(&mut self) {
        if let Some(t) = &self.smart.trace {
            self.canvas.items.truncate(t.first);
            self.canvas.push_rings(t.outlines[t.level].rings.clone());
        }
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
        self.replace_cut(CapturedFrame {
            bounds: around,
            bgra,
            transparent: true,
        });
    }

    /// 描边工具点了一下：描出点中的物体；点在刚描好的物体里，就换成外面更大的一层。
    pub(super) fn trace_click(&mut self, pt: PhysicalPoint) {
        let screen = self.monitor_for(pt).map(|m| m.bounds);
        let clip = self.kept_area().or(self.selection);
        let (Some(clip), Some(screen)) = (clip, screen) else {
            return;
        };
        if self.trace_untouched() {
            let trace = self.smart.trace.as_mut();
            if let Some(t) = trace.filter(|t| t.outlines[t.level].contains(pt)) {
                let more = t.level + 1 < t.outlines.len();
                t.level += more as usize;
                self.smart.missed = !more;
                if more {
                    self.draw_trace();
                }
                return;
            }
        }
        let limit = Limit {
            clip,
            scale: self.screen_scale(),
        };
        self.ask_smart(screen, pt, Task::Trace(limit));
    }

    pub(super) fn trace_hint(&self) -> &'static str {
        match (self.smart.missed, self.trace_untouched()) {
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
        }
    }
}
