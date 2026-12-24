//! 元素吸附的纯匹配逻辑：合并点查询链与窗口元素树，生成由内到外的候选层级。

use din_core::{insert_by_key, PhysicalPoint, PhysicalRect};
use din_core::{is_coarse_hit, SnapElement, SnapUpdate, SnapWindow};

use super::{CaptureSession, DragMode};

/// 滚轮选定层级后，光标在此距离（物理像素）内的抖动不会让选区跳回最内层。
const PICK_JITTER_PX: i32 = 6;

/// 最近一次点查询得到的元素链（由内到外，不含顶层窗口）。
#[derive(Debug, Default)]
pub struct ProbeChain {
    hwnd: isize,
    rects: Vec<PhysicalRect>,
}

/// 滚轮手动选定的层级。记录矩形而非序号，后台增量结果到达后不会跳到别的元素。
#[derive(Debug, Clone, Copy)]
pub struct SnapPick {
    rect: PhysicalRect,
    anchor: PhysicalPoint,
}

pub(super) fn area(r: &PhysicalRect) -> u64 {
    r.width as u64 * r.height as u64
}

/// 四边差值均不超过 `tol` 才算同一层。不比较面积占比：标题栏通常只占整窗 3% 左右，
/// 按占比折叠会让用户选不到「不含标题栏的内容区」。
pub(super) fn nearly_same(a: &PhysicalRect, b: &PhysicalRect, tol: i32) -> bool {
    (a.x - b.x).abs() <= tol
        && (a.y - b.y).abs() <= tol
        && (a.right() - b.right()).abs() <= tol
        && (a.bottom() - b.bottom()).abs() <= tol
}

pub(super) fn encloses(outer: &PhysicalRect, inner: &PhysicalRect, tol: i32) -> bool {
    inner.x >= outer.x - tol
        && inner.y >= outer.y - tol
        && inner.right() <= outer.right() + tol
        && inner.bottom() <= outer.bottom() + tol
}

/// 自顶向下逐层命中：每层在包含该点的兄弟节点中取面积最小者。
/// 不做全局最深或最小比较，否则对话框下方的深层元素会压过对话框本身。
fn deepest_element(elements: &[SnapElement], pt: PhysicalPoint) -> Option<usize> {
    // 子节点下标总大于父节点，从父节点之后找即可。
    let hits = |parent: Option<usize>| {
        elements
            .iter()
            .enumerate()
            .skip(parent.map_or(0, |i| i + 1))
            .filter(move |(_, e)| e.parent == parent && e.rect.contains(pt))
    };
    let mut current = None;
    while let Some(smallest) = hits(current).map(|(_, e)| area(&e.rect)).min() {
        // 浏览器常在内容区上叠一层几乎同大的空装饰层，尺寸相近时优先能继续下钻的分支。
        current = hits(current)
            .filter(|(_, e)| area(&e.rect) * 9 <= smallest * 10)
            .min_by_key(|(i, e)| (hits(Some(*i)).next().is_none(), area(&e.rect)))
            .map(|(i, _)| i);
    }
    current
}

fn tree_chain(elements: &[SnapElement], pt: PhysicalPoint) -> Vec<PhysicalRect> {
    std::iter::successors(deepest_element(elements, pt), |&i| elements[i].parent)
        .map(|i| elements[i].rect)
        .collect()
}

/// 折叠视觉上无差别的相邻层级，并保证结果逐级向外包含、以整窗收尾。
fn collapse(
    chain: impl IntoIterator<Item = PhysicalRect>,
    window: PhysicalRect,
    tol: i32,
) -> Vec<PhysicalRect> {
    let mut out: Vec<PhysicalRect> = Vec::new();
    for r in chain {
        if nearly_same(&r, &window, tol) {
            continue;
        }
        let keep = out.last().is_none_or(|last| {
            encloses(&r, last, tol) && area(&r) > area(last) && !nearly_same(&r, last, tol)
        });
        if keep {
            out.push(r);
        }
    }
    out.push(window);
    out
}

impl CaptureSession {
    pub(super) fn snap_window_at(&self, pt: PhysicalPoint) -> Option<&SnapWindow> {
        self.snap_windows.iter().find(|w| w.bounds.contains(pt))
    }

    /// 需要后台点查询的窗口；已有选区、正在拖拽或仅检测窗口时无需查询。
    pub fn snap_query_target(&self) -> Option<(isize, PhysicalRect)> {
        if self.selection.is_some() || !matches!(self.drag, DragMode::Idle) || self.snap_window_only
        {
            return None;
        }
        let window = self.snap_window_at(self.cursor)?;
        (window.hwnd != 0).then_some((window.hwnd, window.bounds))
    }

    /// 光标下由内到外的界面元素，最后一项恒为顶层窗口。
    pub(super) fn snap_candidates(&self, pt: PhysicalPoint) -> Vec<PhysicalRect> {
        let Some(win) = self.snap_window_at(pt) else {
            return Vec::new();
        };
        if self.snap_window_only {
            return vec![win.bounds];
        }
        let scale = self
            .monitors
            .iter()
            .find(|m| m.bounds.contains(pt))
            .map_or(1.0, |m| m.scale_factor());
        let tol = (3.0 * scale).round() as i32;

        // 查询结果晚于鼠标到达，仅当光标仍在其最内层元素里才有效。
        let probe = (self.snap_probe.hwnd == win.hwnd)
            .then_some(&self.snap_probe.rects)
            .filter(|rects| rects.first().is_some_and(|r| r.contains(pt)));
        let Some(probe) = probe else {
            return collapse(tree_chain(&win.elements, pt), win.bounds, tol);
        };
        // 命中过粗时改用元素树的更细结果。
        if !is_coarse_hit(&probe[0], &win.bounds) {
            return collapse(probe.iter().copied(), win.bounds, tol);
        }
        let mut merged = Vec::new();
        for r in tree_chain(&win.elements, pt).iter().chain(probe) {
            insert_by_key(&mut merged, *r, area);
        }
        collapse(merged, win.bounds, tol)
    }

    pub(super) fn find_snap_rect(&self, pt: PhysicalPoint) -> Option<PhysicalRect> {
        if let Some(pick) = self.snap_pick {
            return Some(pick.rect);
        }
        self.snap_candidates(pt).first().copied()
    }

    /// 高亮这一块，光标不离开就不变。
    pub(super) fn snap_to(&mut self, rect: PhysicalRect) {
        self.snap_pick = Some(SnapPick {
            rect,
            anchor: self.cursor,
        });
        self.hovered_snap = Some(rect);
    }

    /// 不再指定哪一层，回到光标下最小的元素。
    pub(super) fn snap_out(&mut self) {
        self.snap_pick = None;
        self.hovered_snap = self.find_snap_rect(self.cursor);
    }

    /// 光标移动后刷新悬停吸附区域；微小抖动保留滚轮选定的层级。
    pub(super) fn hover_snap(&mut self, pt: PhysicalPoint) {
        if self.keep_object(pt) {
            return;
        }
        self.snap_pick = self.snap_pick.filter(|p| {
            p.rect.contains(pt)
                && (pt.x - p.anchor.x).abs() <= PICK_JITTER_PX
                && (pt.y - p.anchor.y).abs() <= PICK_JITTER_PX
        });
        self.hovered_snap = self.find_snap_rect(pt);
    }

    /// 合入后台采集结果，返回悬停区域是否因此改变（决定是否需要重绘）。
    pub fn apply_snap_updates(&mut self, updates: Vec<SnapUpdate>) -> bool {
        for update in updates {
            match update {
                SnapUpdate::Elements { hwnd, elements } => {
                    if let Some(w) = self.snap_windows.iter_mut().find(|w| w.hwnd == hwnd) {
                        w.elements = elements;
                    }
                }
                SnapUpdate::Probe { hwnd, chain } => {
                    self.snap_probe = ProbeChain { hwnd, rects: chain };
                }
            }
        }
        if self.selection.is_some() || !matches!(self.drag, DragMode::Idle) {
            return false;
        }
        let before = self.hovered_snap;
        self.hovered_snap = self.find_snap_rect(self.cursor);
        self.hovered_snap != before
    }

    /// 滚轮切换当前光标下的上层（更大）或下层（更小）UI 元素吸附区域；
    /// 已经是最小的元素还要往里，就在画面里找物体。
    pub fn cycle_snap_level(&mut self, delta: i32) -> bool {
        if self.selection.is_some() || !matches!(self.drag, DragMode::Idle) || self.snap_window_only
        {
            return false;
        }
        // 元素和已经找到的物体按大小排成一串，一格一格走；一样大时按形状的排前面。
        let objects = self.found_here().iter().zip(0..);
        let mut steps: Vec<_> = objects.map(|(o, i)| (o.bounds, Some(i))).collect();
        let searched = !steps.is_empty();
        for r in self.snap_candidates(self.cursor) {
            let at = steps.iter().position(|(o, _)| area(o) > area(&r));
            steps.insert(at.unwrap_or(steps.len()), (r, None));
        }
        let level = self.object().and(self.smart.level);
        let Some(current) = self.hovered_snap else {
            return delta < 0 && self.search_object();
        };
        // 当前矩形可能已被新结果替换，退而取第一个不小于它的层级作为起点。
        let at = (steps.iter().position(|s| *s == (current, level)))
            .or_else(|| steps.iter().position(|(r, _)| area(r) >= area(&current)))
            .unwrap_or(steps.len());
        let next = match at.checked_add_signed(delta.signum() as isize) {
            Some(next) if next < steps.len() => next,
            Some(_) if level.is_some() => {
                self.smart.level = None;
                self.snap_out();
                return true;
            }
            Some(_) => return false,
            // 刚找过，更小的只有这些。
            None if searched => {
                let told = std::mem::replace(&mut self.smart.missed, level.is_none());
                return level.is_none() && !told;
            }
            None => return self.search_object(),
        };
        self.smart.missed = false;
        match steps[next] {
            (_, Some(object)) => self.pick_object(object),
            (rect, None) => {
                self.smart.level = None;
                self.snap_to(rect);
            }
        }
        true
    }

    /// Tab 切换「仅检测顶层窗口」与「检测窗口内 UI 元素」模式。
    pub fn toggle_snap_mode(&mut self) -> bool {
        if self.selection.is_some() {
            return false;
        }
        self.snap_window_only = !self.snap_window_only;
        self.drop_smart();
        self.snap_out();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use din_core::{CapturedFrame, MonitorInfo};

    const WIN: PhysicalRect = PhysicalRect::new(0, 0, 1000, 800);

    fn el(rect: PhysicalRect, parent: Option<usize>) -> SnapElement {
        SnapElement { rect, parent }
    }

    fn session(elements: Vec<SnapElement>) -> CaptureSession {
        let bounds = PhysicalRect::new(0, 0, 1000, 800);
        let monitor = MonitorInfo {
            id: 0,
            name: "T".into(),
            bounds,
            dpi: 96,
            is_primary: true,
        };
        CaptureSession::new(
            CapturedFrame::new(bounds, vec![0; 1000 * 800 * 4]).unwrap(),
            vec![monitor],
            vec![SnapWindow {
                hwnd: 7,
                bounds: WIN,
                elements,
                is_popup: false,
            }],
            PhysicalPoint::new(150, 150),
        )
    }

    fn probe(chain: &[PhysicalRect]) -> Vec<SnapUpdate> {
        vec![SnapUpdate::Probe {
            hwnd: 7,
            chain: chain.to_vec(),
        }]
    }

    #[test]
    fn wheel_follows_parents_and_skips_overlapping_stranger() {
        let a = PhysicalRect::new(50, 50, 500, 500);
        let b = PhysicalRect::new(100, 100, 100, 100);
        // C 与 B 重叠且面积介于 B、A 之间，但不是 B 的祖先。
        let c = PhysicalRect::new(140, 60, 200, 200);
        let mut s = session(vec![el(a, None), el(b, Some(0)), el(c, Some(0))]);
        assert_eq!(s.hovered_snap, Some(b));
        assert!(s.cycle_snap_level(1));
        assert_eq!(s.hovered_snap, Some(a));
        assert!(s.cycle_snap_level(1));
        assert_eq!(s.hovered_snap, Some(WIN));
        assert!(!s.cycle_snap_level(1));
    }

    #[test]
    fn dialog_wins_over_deep_element_beneath_it() {
        let page = PhysicalRect::new(0, 40, 1000, 760);
        let card = PhysicalRect::new(100, 100, 200, 200);
        let button = PhysicalRect::new(140, 140, 40, 40);
        let dialog = PhysicalRect::new(90, 90, 600, 500);
        let s = session(vec![
            el(page, None),
            el(dialog, None),
            el(card, Some(0)),
            el(button, Some(2)),
        ]);
        assert_eq!(s.hovered_snap, Some(dialog));
    }

    #[test]
    fn empty_decoration_layer_does_not_hide_content() {
        let decoration = PhysicalRect::new(1, 0, 998, 799);
        let content = PhysicalRect::new(1, 0, 999, 800);
        let card = PhysicalRect::new(100, 100, 200, 200);
        let s = session(vec![
            el(decoration, None),
            el(content, None),
            el(card, Some(1)),
        ]);
        assert_eq!(s.hovered_snap, Some(card));
    }

    #[test]
    fn content_without_title_bar_stays_selectable() {
        // 内容区占整窗 96%，按面积占比折叠会丢失这一层。
        let content = PhysicalRect::new(0, 32, 1000, 768);
        let s = session(vec![el(content, None)]);
        assert_eq!(
            s.snap_candidates(PhysicalPoint::new(150, 150)),
            vec![content, WIN]
        );
    }

    #[test]
    fn hairline_wrappers_collapse_into_one_level() {
        let inner = PhysicalRect::new(100, 100, 200, 200);
        let wrap = PhysicalRect::new(98, 98, 204, 204);
        let s = session(vec![el(wrap, None), el(inner, Some(0))]);
        assert_eq!(
            s.snap_candidates(PhysicalPoint::new(150, 150)),
            vec![inner, WIN]
        );
    }

    #[test]
    fn fine_probe_overrides_tree_and_coarse_probe_defers_to_it() {
        let tree = PhysicalRect::new(100, 100, 100, 100);
        let fine = PhysicalRect::new(120, 120, 300, 200);
        let mut s = session(vec![el(tree, None)]);
        assert!(s.apply_snap_updates(probe(&[fine])));
        assert_eq!(s.hovered_snap, Some(fine));

        let coarse = PhysicalRect::new(0, 40, 1000, 760);
        assert!(s.apply_snap_updates(probe(&[coarse])));
        assert_eq!(
            s.snap_candidates(PhysicalPoint::new(150, 150)),
            vec![tree, coarse, WIN]
        );
        // 光标移出查询结果的最内层后不再沿用旧链。
        s.apply_snap_updates(probe(&[fine]));
        s.on_mouse_move(PhysicalPoint::new(900, 700));
        assert_eq!(s.hovered_snap, Some(WIN));
    }

    #[test]
    fn picked_level_survives_jitter_and_late_updates() {
        let a = PhysicalRect::new(50, 50, 500, 500);
        let b = PhysicalRect::new(100, 100, 100, 100);
        let mut s = session(vec![el(a, None), el(b, Some(0))]);
        assert!(s.cycle_snap_level(1));
        s.on_mouse_move(PhysicalPoint::new(152, 151));
        assert_eq!(s.hovered_snap, Some(a));

        let tiny = PhysicalRect::new(145, 145, 20, 20);
        s.apply_snap_updates(vec![SnapUpdate::Elements {
            hwnd: 7,
            elements: vec![el(a, None), el(b, Some(0)), el(tiny, Some(1))],
        }]);
        assert_eq!(s.hovered_snap, Some(a));

        s.on_mouse_move(PhysicalPoint::new(160, 160));
        assert_eq!(s.hovered_snap, Some(tiny));
    }

    #[test]
    fn update_for_unknown_window_is_ignored() {
        let mut s = session(Vec::new());
        let changed = s.apply_snap_updates(vec![SnapUpdate::Elements {
            hwnd: 99,
            elements: vec![el(PhysicalRect::new(100, 100, 100, 100), None)],
        }]);
        assert!(!changed);
        assert_eq!(s.hovered_snap, Some(WIN));
    }
}
