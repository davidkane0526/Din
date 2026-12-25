//! 描边的操作逻辑，截图标注和屏幕画笔共用，两边只负责截图和重画。
//!
//! - 点一下物体，描出它的边缘；接着点别的物体就再描一个，颜色自动换；
//! - 按住滑过几块，松开后并成一个，只描外面一圈；
//! - 描完滚滚轮换层，往上到外面更大的，往下到里面更小的，方向和截图选元素时一样；
//! - 再点描过的物体，回头调它的层。
//!
//! 流程：[`Tracer::press`] → [`Tracer::drag`] → [`Tracer::release`]，宿主用
//! [`Tracer::next`] 取出一次计算，后台跑 [`find`]，结果交给 [`Tracer::add`]。

mod find;
mod sweep;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::ops::Range;

use din_core::{tr, PhysicalPoint, Rgba};

pub(crate) use self::find::{find, Found, Limit};
use crate::canvas::Ring;

/// 画布上的一条线。描边靠它认出自己画的那几圈，再换形状或样式。
pub(crate) trait Line: Clone {
    fn follows(&self, ring: &Ring) -> bool;
    /// 换成另一圈，颜色和粗细不变。
    fn reshape(&mut self, ring: &Ring);
    fn tint(&self) -> Option<Rgba>;
}

/// 滚轮换层的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// 没有正在调的描边，滚轮可以另作他用。
    Idle,
    /// 到头了，或者新的一圈还没算完，画面不变。
    Stay,
    /// 换好了，最大的一圈在标注列表的第几项。
    Moved(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Miss {
    Nothing,
    Outer,
    Inner,
}

#[derive(Default)]
pub(crate) struct Tracer {
    path: Vec<PhysicalPoint>,
    /// 还没轮到算的，连着点几个物体时一个也不丢。
    waiting: VecDeque<Vec<PhysicalPoint>>,
    /// 后台正在算一个，由宿主在结果回来或作废时清掉。
    pub running: bool,
    traces: Vec<Found>,
    active: Option<usize>,
    miss: Option<Miss>,
}

/// 一次描边现在在标注列表的哪几项，是第几层。撤销会退回以前的层，所以每层都认；
/// 擦掉或手工改过就找不到了。
fn locate<I: Line>(items: &[I], found: &Found) -> Option<(Range<usize>, usize)> {
    let count = found.outlines.len();
    (0..count).find_map(|i| {
        let level = (found.level + i) % count;
        let rings = &found.outlines[level].rings;
        let same = |w: &[I]| w.iter().zip(rings).all(|(item, ring)| item.follows(ring));
        let at = items.windows(rings.len()).rposition(same)?;
        Some((at..at + rings.len(), level))
    })
}

/// 最大的一圈排第几。
fn largest(rings: &[Ring]) -> usize {
    (0..rings.len())
        .rev()
        .max_by_key(|&i| rings[i].0.len())
        .unwrap_or(0)
}

impl Tracer {
    pub fn press(&mut self, pt: PhysicalPoint) {
        self.path = vec![pt];
        self.miss = None;
    }

    /// 返回路径有没有变长。
    pub fn drag(&mut self, pt: PhysicalPoint) -> bool {
        let far = |p: &PhysicalPoint| (p.x - pt.x).abs().max((p.y - pt.y).abs()) >= 2;
        let more = self.path.last().is_some_and(far);
        if more {
            self.path.push(pt);
        }
        more
    }

    /// 正在滑过的路径，画出来让人看到选了哪里。
    pub fn path(&self) -> &[PhysicalPoint] {
        &self.path
    }

    /// 松开，排进队里。手抖出去一点仍算点选。
    pub fn release(&mut self, scale: f32) {
        let mut path = std::mem::take(&mut self.path);
        let Some(&from) = path.first() else {
            return;
        };
        // 高分屏也能短扫过相邻颜色。曾经滑出去再滑回原点仍然算拖动。
        let reach = (6.0 * scale).clamp(6.0, 8.0);
        if path.iter().all(|p| {
            let dx = (p.x - from.x) as f32;
            let dy = (p.y - from.y) as f32;
            dx * dx + dy * dy < reach * reach
        }) {
            path.truncate(1);
        }
        self.waiting.push_back(path);
    }

    /// 轮到算的下一个；上一个还没回来时先等着。
    pub fn next(&mut self) -> Option<Vec<PhysicalPoint>> {
        if self.running {
            return None;
        }
        self.waiting.pop_front()
    }

    /// 换了工具：没画出来的不要了，画好的也不再跟着滚轮变。
    pub fn cancel(&mut self) {
        self.path.clear();
        self.waiting.clear();
        self.active = None;
        self.miss = None;
    }

    /// 合入找到的物体，返回最大一圈在 `items` 的第几项。已经描过同样的就只选中它。
    pub fn add<I: Line>(
        &mut self,
        items: &mut Vec<I>,
        found: Found,
        color: Rgba,
        palette: &[Rgba],
        make: impl Fn(&Ring, Rgba) -> I,
    ) -> Option<usize> {
        self.miss = None;
        let Some(new) = found.outlines.get(found.level) else {
            self.miss = Some(Miss::Nothing);
            return None;
        };
        for (i, old) in self.traces.iter().enumerate() {
            let Some((at, level)) = locate(items, old) else {
                continue;
            };
            if old.outlines[level].same(new) {
                self.active = Some(i);
                return Some(at.start + largest(&old.outlines[level].rings));
            }
        }
        let color = self.pick_color(items, color, palette);
        let at = items.len() + largest(&new.rings);
        items.extend(new.rings.iter().map(|r| make(r, color)));
        self.active = Some(self.traces.len());
        self.traces.push(found);
        Some(at)
    }

    /// 从选着的颜色开始，挑一个别的描边用得最少的。黑白灰在桌面上容易看不见，不自动用。
    fn pick_color<I: Line>(&self, items: &[I], base: Rgba, palette: &[Rgba]) -> Rgba {
        let placed = self.traces.iter().filter_map(|t| locate(items, t));
        let taken: Vec<Rgba> = placed
            .filter_map(|(at, _)| items[at.start].tint())
            .collect();
        let vivid = |c: &Rgba| c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) >= 40;
        let from = palette.iter().position(|&c| c == base).map_or(0, |i| i + 1);
        let rest = palette.iter().cycle().skip(from).take(palette.len());
        let rest = rest.copied().filter(vivid);
        let count = |c: &Rgba| taken.iter().filter(|t| *t == c).count();
        std::iter::once(base)
            .chain(rest)
            .min_by_key(count)
            .unwrap_or(base)
    }

    /// 选中了第 `index` 项，滚轮改调它所在的描边。
    pub fn focus<I: Line>(&mut self, items: &[I], index: usize) {
        let has = |t: &Found| locate(items, t).is_some_and(|(at, _)| at.contains(&index));
        self.active = self.traces.iter().position(has);
        self.miss = None;
    }

    /// 正在调的描边是哪几项，改颜色和粗细时一起改。
    pub fn active<I: Line>(&self, items: &[I]) -> Option<Range<usize>> {
        Some(locate(items, &self.traces[self.active?])?.0)
    }

    /// 去掉描边以后剩下的，再找物体时不会把描的线也算进去。
    pub fn without<I: Line>(&self, items: &[I]) -> Vec<I> {
        let traced: Vec<Range<usize>> = self
            .traces
            .iter()
            .filter_map(|t| Some(locate(items, t)?.0))
            .collect();
        let own = |i: &usize| !traced.iter().any(|r| r.contains(i));
        (0..items.len())
            .filter(own)
            .map(|i| items[i].clone())
            .collect()
    }

    /// 滚轮换层，`outward` 是往外。
    pub fn step<I: Line>(&mut self, items: &mut Vec<I>, outward: bool) -> Step {
        // 刚点完就滚，要调的是还没算出来的那一圈，不能动上一圈。
        if self.running || !self.waiting.is_empty() {
            return Step::Stay;
        }
        let Some(t) = self.active.map(|i| &mut self.traces[i]) else {
            return Step::Idle;
        };
        let Some((at, level)) = locate(items, t) else {
            return Step::Idle;
        };
        let (next, end) = match outward {
            true => (level + 1, Miss::Outer),
            false => (level.wrapping_sub(1), Miss::Inner),
        };
        let Some(line) = t.outlines.get(next) else {
            self.miss = Some(end);
            return Step::Stay;
        };
        let style = items[at.start].clone();
        let lines = line.rings.iter().map(|ring| {
            let mut item = style.clone();
            item.reshape(ring);
            item
        });
        let main = at.start + largest(&line.rings);
        items.splice(at, lines);
        t.level = next;
        self.miss = None;
        Step::Moved(main)
    }

    /// 刚才没找到或换到头了，要告诉用户的话。
    pub fn miss(&self) -> Option<&'static str> {
        Some(match self.miss? {
            Miss::Nothing => tr!(
                "这里没有找到物体，换个地方点",
                "No object here, try another spot"
            ),
            Miss::Outer => tr!("外面没有更大的物体了", "Nothing larger around it"),
            Miss::Inner => tr!("里面没有更小的物体了", "Nothing smaller inside"),
        })
    }

    /// 接下来能做什么。
    pub fn hint<I: Line>(&self, items: &[I]) -> &'static str {
        self.miss().unwrap_or(match self.active(items) {
            Some(_) => tr!(
                "滚轮换层，点别处再描一个",
                "Scroll to change layer, click to add another"
            ),
            None => tr!(
                "点一下描出边缘，按住滑过几块合成一个",
                "Click to outline, drag across parts to merge them"
            ),
        })
    }
}
