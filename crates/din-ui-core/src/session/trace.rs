//! 标注里的描边工具：把 [`crate::trace`] 找到的轮廓画成闭合折线。

use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect, Rgba};

use super::smart::Task;
use super::CaptureSession;
use crate::canvas::{Annotation, LineStyle, Ring, ToolKind};
use crate::trace::{Found, Limit, Line, Step};

impl Line for Annotation {
    fn follows(&self, ring: &Ring) -> bool {
        matches!(self, Self::Polyline { points, controls, .. }
            if *points == ring.0 && *controls == ring.1)
    }

    fn reshape(&mut self, ring: &Ring) {
        if let Self::Polyline {
            points, controls, ..
        } = self
        {
            (*points, *controls) = ring.clone();
        }
    }

    fn tint(&self) -> Option<Rgba> {
        self.color()
    }
}

impl CaptureSession {
    pub(super) fn trace_press(&mut self, pt: PhysicalPoint) {
        self.smart.tracer.press(pt);
    }

    /// 按住滑过时画出路径，松开前能看到选了哪些地方。
    pub(super) fn trace_drag(&mut self, pt: PhysicalPoint) {
        if !self.smart.tracer.drag(pt) {
            return;
        }
        self.canvas.draft = Some(Annotation::Pen {
            points: self.smart.tracer.path().to_vec(),
            color: Rgba {
                a: 0x70,
                ..self.canvas.color
            },
            thickness: 8.0 * self.screen_scale(),
            line_style: LineStyle::Solid,
        });
    }

    pub(super) fn trace_release(&mut self) {
        self.canvas.draft = None;
        self.smart.tracer.release(self.screen_scale());
        self.next_trace();
    }

    /// 开始算下一个。
    fn next_trace(&mut self) {
        if self.canvas.active_tool != Some(ToolKind::Trace) {
            self.smart.tracer.cancel();
        }
        let Some(path) = self.smart.tracer.next() else {
            return;
        };
        let clip = self.kept_area().or(self.selection);
        let screen = self.monitor_for(path[0]).map(|m| m.bounds);
        let (Some(clip), Some(screen)) = (clip, screen) else {
            return;
        };
        let limit = Limit {
            clip,
            scale: self.screen_scale(),
        };
        let from = path[0];
        self.ask_smart(screen, from, Task::Trace(path, limit));
        self.smart.tracer.running = self.smart_busy();
    }

    pub(super) fn finish_trace(&mut self, found: Found) {
        self.smart.tracer.running = false;
        if self.canvas.active_tool == Some(ToolKind::Trace) {
            if !found.outlines.is_empty() {
                self.restore_area();
                self.pad_cut();
            }
            let c = &mut self.canvas;
            let shown = |i: &usize| !c.hidden_colors[*i];
            let palette: Vec<Rgba> = (0..c.palette.len())
                .filter(shown)
                .map(|i| c.palette[i])
                .collect();
            let (thickness, line_style) = (c.thickness, c.line_style);
            let make = |ring: &Ring, color| Annotation::Polyline {
                points: ring.0.clone(),
                controls: ring.1.clone(),
                color,
                thickness,
                line_style,
            };
            let tracer = &mut self.smart.tracer;
            if let Some(at) = tracer.add(&mut c.items, found, c.color, &palette, make) {
                c.redo_stack.clear();
                c.last_drawn_index = Some(at);
            }
            self.sync_keep();
        }
        self.next_trace();
    }

    /// 滚轮换层。返回 `None` 表示没有正在调的描边。
    pub(super) fn trace_wheel(&mut self, delta: i32) -> Option<bool> {
        if self.canvas.active_tool != Some(ToolKind::Trace) {
            return None;
        }
        match self.smart.tracer.step(&mut self.canvas.items, delta > 0) {
            Step::Idle => return None,
            Step::Stay => {}
            Step::Moved(at) => {
                self.canvas.redo_stack.clear();
                self.canvas.last_drawn_index = Some(at);
            }
        }
        Some(true)
    }

    /// 选中了一圈，接下来的滚轮调它。
    pub(super) fn focus_trace(&mut self) {
        if let Some(i) = self.canvas.last_drawn_index {
            self.smart.tracer.focus(&self.canvas.items, i);
        }
    }

    /// 改样式只改到选中的一圈，同一次描的其他几圈（比如中间的洞）跟着改。
    pub(super) fn sync_trace_style(&mut self) {
        let items = &mut self.canvas.items;
        let at = self.smart.tracer.active(items);
        let main = self.canvas.last_drawn_index;
        let (Some(at), Some(main)) = (at, main) else {
            return;
        };
        if at.len() < 2 || !at.contains(&main) {
            return;
        }
        let style = items[main].clone();
        for item in &mut items[at] {
            if let Annotation::Polyline {
                points, controls, ..
            } = item
            {
                let ring = (std::mem::take(points), std::mem::take(controls));
                *item = style.clone();
                item.reshape(&ring);
            }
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

    pub(super) fn trace_hint(&self) -> &'static str {
        self.smart.tracer.hint(&self.canvas.items)
    }
}
