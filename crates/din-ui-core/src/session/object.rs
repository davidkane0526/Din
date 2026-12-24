//! 画面里的物体也当作吸附候选：没有界面元素可认的地方（图片、画布、自绘界面）照样能选中。
//!
//! 鼠标停在哪片颜色上就从哪里往外找，先给出最里面的一层，再在后台补外面几层。
//! 同一片颜色只找一次，鼠标在上面移动时不再计算。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use din_core::{CapturedFrame, PhysicalPoint, PhysicalRect};
use din_segment::{Region, Selector, View};

use super::smart::Task;
use super::snap::{area, encloses, nearly_same};
use super::{CaptureSession, DragMode};

/// 记住最近几片，来回移动时不用重算。物体要留着画面和中间结果，4K 下几十 MB，不能多；
/// 背景只记盖住了哪里。
const KEEP: usize = 2;
const KEEP_BACKDROPS: usize = 3;
/// 往外最多再找几层。
const WIDER: usize = 2;

/// 画面，和在里面选中的东西。
pub(super) type Source = (Arc<CapturedFrame>, Selector);

/// 找到的一片。
pub(super) struct Finding {
    selector: Selector,
    region: Region,
    /// 外框，以及边界够不够明确。整片背景没有外框。
    rect: Option<(PhysicalRect, bool)>,
}

pub(super) struct Object {
    pub(super) id: u32,
    /// 在哪块画面里找到的。
    area: PhysicalRect,
    /// 借给后台时为空，整片背景也不留。
    pub(super) source: Option<Source>,
    /// 从哪一点找到的。点在字上时认出的是整个按钮，这一点并不在按钮的底色里。
    from: PhysicalPoint,
    region: Region,
    /// 由内到外，整片背景没有。
    rects: Vec<(PhysicalRect, bool)>,
    /// 外面几层已经找过。
    widened: bool,
}

#[derive(Default)]
pub(super) struct Hover {
    objects: Vec<Object>,
    last_id: u32,
    /// 正在后台做的查找：叫停的开关、起点，以及是不是在补外面几层。
    running: Option<(Arc<AtomicBool>, PhysicalPoint)>,
    /// 这一点上什么也没找到，不再反复找。
    missed: Option<PhysicalPoint>,
    /// 后台还回来以后接着去背景。
    pub(super) cut_next: bool,
}

impl Hover {
    pub(super) fn stop(&self) {
        if let Some((stop, _)) = &self.running {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn start(&mut self, at: PhysicalPoint) -> Arc<AtomicBool> {
        let stop = Arc::<AtomicBool>::default();
        self.running = Some((Arc::clone(&stop), at));
        stop
    }
}

impl Hover {
    /// 后台用完还回来；那一片可能已经不记着了。
    pub(super) fn give_back(&mut self, id: u32, source: Source) -> Option<&mut Object> {
        let object = self.objects.iter_mut().find(|o| o.id == id)?;
        object.source = Some(source);
        Some(object)
    }
}

impl Object {
    fn holds(&self, pt: PhysicalPoint) -> bool {
        let (b, region) = (self.area, &self.region);
        let inside =
            b.contains(pt) && region.contains((pt.x - b.x) as usize, (pt.y - b.y) as usize);
        inside || pt == self.from
    }
}

pub(super) fn rect_of(s: &Selector, view: View, frame: PhysicalRect) -> PhysicalRect {
    let b = s.bounds(view);
    PhysicalRect::new(
        frame.x + b.x0 as i32,
        frame.y + b.y0 as i32,
        (b.x1 - b.x0) as u32,
        (b.y1 - b.y0) as u32,
    )
}

pub(super) fn finding(selector: Selector, view: View, frame: PhysicalRect) -> Finding {
    Finding {
        region: selector.region(view),
        rect: (!selector.is_backdrop())
            .then(|| (rect_of(&selector, view, frame), selector.is_clear())),
        selector,
    }
}

/// 往外找几层，到整片背景为止。
pub(super) fn widen(
    s: &mut Selector,
    view: View,
    frame: PhysicalRect,
) -> Vec<(PhysicalRect, bool)> {
    let mut rects = Vec::new();
    while rects.len() < WIDER && s.grow(view) {
        if s.is_backdrop() {
            s.shrink(view);
            break;
        }
        rects.push((rect_of(s, view, frame), s.is_clear()));
    }
    rects
}

impl CaptureSession {
    /// 光标下该找物体的画面范围：所在窗口，没有窗口时是整块显示器。
    fn object_area(&self) -> Option<PhysicalRect> {
        let off = self.snap_window_only || self.pin_image_bounds.is_some();
        if self.selection.is_some() || self.drag != DragMode::Idle || off {
            return None;
        }
        let window = self.snap_window_at(self.cursor).map(|w| w.bounds);
        window.or_else(|| self.monitor_for(self.cursor).map(|m| m.bounds))
    }

    /// 光标所在的那一片，得是在同一个窗口的画面里找到的。
    fn object_at(&self, pt: PhysicalPoint, area: PhysicalRect) -> Option<usize> {
        let area = area.intersect(&self.desktop_bounds())?;
        let objects = &self.smart.hover.objects;
        objects.iter().position(|o| o.area == area && o.holds(pt))
    }

    /// 这一点上可选的物体。还没轮到算这一点时，先沿用框住它的那个，
    /// 免得划过卡片里的文字时高亮来回跳。
    fn object_around(&self, pt: PhysicalPoint) -> Option<&Object> {
        if self.snap_window_only {
            return None;
        }
        let window = self.snap_window_at(pt).map(|w| w.bounds);
        let area = window.or_else(|| self.monitor_for(pt).map(|m| m.bounds))?;
        let objects = &self.smart.hover.objects;
        if let Some(i) = self.object_at(pt, area) {
            return Some(&objects[i]);
        }
        let area = area.intersect(&self.desktop_bounds())?;
        let around = |o: &&Object| o.area == area && o.rects.iter().any(|(r, _)| r.contains(pt));
        objects.iter().find(around)
    }

    /// 悬停时接下来要算的。后台一次只做一件，光标离开了就叫停，等它停下再开始新的。
    pub(super) fn next_hover_task(&mut self) -> Option<(Arc<CapturedFrame>, Task)> {
        let area = self.object_area()?;
        let found = self.object_at(self.cursor, area);
        if let Some((_, from)) = &self.smart.hover.running {
            // 颜色和起点一样，多半还在同一片上，让它算完。
            let color = |pt| self.snapshot.pixel_at_global(pt);
            if found.is_none() && color(*from) != color(self.cursor) {
                self.smart.hover.stop();
            }
            return None;
        }
        if let Some(i) = found {
            let object = &mut self.smart.hover.objects[i];
            if object.widened || object.rects.is_empty() {
                return None;
            }
            let (frame, selector) = object.source.take()?;
            return Some((frame, Task::Widen(object.id, selector)));
        }
        if self.smart.hover.missed == Some(self.cursor) {
            return None;
        }
        let frame = self.smart_frame(area)?;
        Some((frame, Task::Find(self.cursor)))
    }

    pub(super) fn finish_find(
        &mut self,
        finding: Option<Finding>,
        frame: Arc<CapturedFrame>,
        stopped: bool,
    ) {
        let Some((_, from)) = self.smart.hover.running.take() else {
            return;
        };
        if stopped {
            return;
        }
        let Some(f) = finding else {
            self.smart.hover.missed = Some(from);
            return;
        };
        let hover = &mut self.smart.hover;
        hover.last_id += 1;
        let backdrop = f.rect.is_none();
        let mut room = if backdrop { KEEP_BACKDROPS } else { KEEP };
        hover.objects.retain(|o| {
            let same_kind = o.rects.is_empty() == backdrop;
            room -= same_kind as usize;
            !same_kind || room > 0
        });
        hover.objects.insert(
            0,
            Object {
                id: hover.last_id,
                area: frame.bounds,
                from,
                source: (!backdrop).then_some((frame, f.selector)),
                region: f.region,
                rects: f.rect.into_iter().collect(),
                widened: false,
            },
        );
        self.refresh_hover();
    }

    pub(super) fn finish_widen(
        &mut self,
        id: u32,
        source: Source,
        rects: Vec<(PhysicalRect, bool)>,
        stopped: bool,
    ) {
        self.smart.hover.running = None;
        if let Some(object) = self.smart.hover.give_back(id, source) {
            for r in rects {
                if !object.rects.contains(&r) {
                    object.rects.push(r);
                }
            }
            object.widened = !stopped;
        }
        self.refresh_hover();
    }

    fn refresh_hover(&mut self) {
        if self.selection.is_none() && self.drag == DragMode::Idle {
            self.hovered_snap = self.find_snap_rect(self.cursor);
        }
    }

    /// 把物体插进由内到外的元素链，返回新链和默认选中的那一层。
    /// 只插在真正套得进去的位置，已有的元素一个不少。
    pub(super) fn with_objects(
        &self,
        mut chain: Vec<PhysicalRect>,
        pt: PhysicalPoint,
        tol: i32,
    ) -> (Vec<PhysicalRect>, Option<usize>) {
        let scale = self.screen_scale();
        let px = |v: f32| (v * scale) as u32;
        let object = self.object_around(pt);
        // 小控件（按钮、一行字）里的图标不抢默认；大块的内容区、图片里才轮到物体。
        // 只认得出窗口本身时，窗口再小也算。
        let innermost = chain.first().copied();
        let large = |r: PhysicalRect| r.width >= px(240.0) && r.height >= px(160.0);
        let roomy = chain.len() < 2 || innermost.is_some_and(large);
        let mut default = innermost;
        for &(rect, clear) in object.iter().flat_map(|o| &o.rects) {
            if !rect.contains(pt) {
                continue;
            }
            let at = chain.partition_point(|r| area(r) <= area(&rect));
            let inside = at.checked_sub(1).map(|i| chain[i]);
            let outside = chain.get(at).copied();
            let same = |r: &PhysicalRect| nearly_same(r, &rect, tol);
            let fits = inside.is_none_or(|r| encloses(&rect, &r, tol) && !same(&r))
                && outside.is_none_or(|r| encloses(&r, &rect, tol) && !same(&r));
            if !fits {
                continue;
            }
            chain.insert(at, rect);
            let big = rect.width >= px(24.0) && rect.height >= px(24.0);
            let within = innermost.is_none_or(|r| area(&rect) < area(&r));
            if roomy && clear && big && within && default == innermost {
                default = Some(rect);
            }
        }
        let default = chain.iter().position(|r| Some(*r) == default);
        (chain, default)
    }

    /// 外框和 `rect` 差不多的物体，以及它自己的外框。
    pub(super) fn object_level(&self, rect: PhysicalRect) -> Option<(usize, PhysicalRect)> {
        let tol = (3.0 * self.screen_scale()).round() as i32;
        self.smart
            .hover
            .objects
            .iter()
            .enumerate()
            .find_map(|(i, o)| {
                let mut rects = o.rects.iter().map(|(r, _)| *r);
                Some((i, rects.find(|r| nearly_same(r, &rect, tol))?))
            })
    }

    pub(super) fn object_like(
        &mut self,
        rect: PhysicalRect,
    ) -> Option<(&mut Object, PhysicalRect)> {
        let (i, level) = self.object_level(rect)?;
        Some((self.smart.hover.objects.get_mut(i)?, level))
    }
}
