//! 整窗扫描（UI Automation）：采集元素树，为点查询过粗的应用兜底。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use din_core::{PhysicalRect, SnapElement, SnapUpdate};
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::*;

use super::settle::{rescan_delay, tree_levels, SPARSE_NODES};
use super::{is_hung, is_snappable, ComGuard, Shared, State, MAX_DEPTH};

const MAX_NODES: usize = 1200;
/// 光标所在窗口最可能被截取，给足配额；其余窗口各自限时，避免重型窗口饿死后续窗口。
const CURSOR_WINDOW_BUDGET: Duration = Duration::from_millis(280);
const OTHER_WINDOW_BUDGET: Duration = Duration::from_millis(80);
/// 单次跨进程调用上限：`cancel` 无法打断进行中的 COM 调用，只能靠超时兜底。
const UIA_CALL_TIMEOUT_MS: u32 = 400;
const RESCAN_IDLE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub hwnd: isize,
    pub bounds: PhysicalRect,
    pub is_popup: bool,
    pub is_front: bool,
}

struct Scanner {
    automation: IUIAutomation,
    condition: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
}

impl Scanner {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let _ = automation.SetConnectionTimeout(UIA_CALL_TIMEOUT_MS);
            let _ = automation.SetTransactionTimeout(UIA_CALL_TIMEOUT_MS);
            let cache = automation.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            cache.AddProperty(UIA_IsOffscreenPropertyId)?;
            Ok(Self {
                condition: automation.ControlViewCondition()?,
                automation: automation.cast()?,
                cache,
            })
        }
    }

    /// 广度优先采集元素树；每个父节点只发起一次跨进程调用，步间可取消。
    fn scan(&self, target: &Target, budget: Duration, shared: &Shared) -> Vec<SnapElement> {
        struct Node {
            element: IUIAutomationElement,
            index: Option<usize>,
            rect: PhysicalRect,
            clip: PhysicalRect,
            depth: u8,
        }

        let mut out = Vec::new();
        let hwnd = HWND(target.hwnd as *mut _);
        let Ok(root) = (unsafe { self.automation.ElementFromHandle(hwnd) }) else {
            return out;
        };
        let deadline = Instant::now() + budget;
        let mut queue = VecDeque::from([Node {
            element: root,
            index: None,
            rect: target.bounds,
            clip: target.bounds,
            depth: 0,
        }]);

        while let Some(node) = queue.pop_front() {
            if shared.cancelled() || Instant::now() >= deadline {
                break;
            }
            let Ok(children) = (unsafe {
                node.element
                    .FindAllBuildCache(TreeScope_Children, &self.condition, &self.cache)
            }) else {
                continue;
            };
            // 窗口一旦移动，后续坐标不再可信；此前采到的仍与画面一致，予以保留。
            if !shared.in_place(target.hwnd) {
                break;
            }
            for i in 0..unsafe { children.Length() }.unwrap_or(0) {
                if out.len() >= MAX_NODES {
                    return out;
                }
                let Ok(element) = (unsafe { children.GetElement(i) }) else {
                    continue;
                };
                // 隐藏标签页会带着真实坐标上报离屏，必须跳过，否则会与当前页重叠。
                if unsafe { element.CachedIsOffscreen() }.is_ok_and(|b| b.as_bool()) {
                    continue;
                }
                let kind = unsafe { element.CachedControlType() }.unwrap_or_default();
                if kind == UIA_ThumbControlTypeId || kind == UIA_SeparatorControlTypeId {
                    continue;
                }
                let r = unsafe { element.CachedBoundingRectangle() }.unwrap_or(RECT::default());
                let raw = PhysicalRect::from_ltrb(r.left, r.top, r.right, r.bottom);

                let mut next = Node {
                    element,
                    index: node.index,
                    rect: node.rect,
                    clip: node.clip,
                    depth: node.depth + 1,
                };
                // 无尺寸的逻辑容器自身不可吸附，但其子元素可能有真实位置，沿用父级信息下钻。
                if !raw.is_empty() {
                    let Some(rect) = raw.intersect(&node.clip).filter(is_snappable) else {
                        continue;
                    };
                    // 与父级完全重合的包装层不单独成级。
                    if rect != node.rect {
                        out.push(SnapElement {
                            rect,
                            parent: node.index,
                        });
                        next.index = Some(out.len() - 1);
                        next.rect = rect;
                    }
                    if is_viewport(kind) {
                        next.clip = rect;
                    }
                }
                if next.depth < MAX_DEPTH {
                    queue.push_back(next);
                }
            }
        }
        out
    }
}

/// 会裁剪子内容的滚动视口类控件。
fn is_viewport(kind: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_DocumentControlTypeId,
        UIA_ListControlTypeId,
        UIA_TreeControlTypeId,
        UIA_DataGridControlTypeId,
        UIA_PaneControlTypeId,
    ]
    .contains(&kind)
}

pub(super) fn scan_windows(shared: &Shared, targets: &[Target]) {
    let _com = ComGuard::new();
    let Ok(scanner) = Scanner::new() else {
        return;
    };
    let mut seen: Vec<(Target, Vec<SnapElement>)> = Vec::new();
    for target in targets {
        if !target.is_popup {
            let mut state = shared.lock();
            if !state.popups_done {
                state.popups_done = true;
                shared.wake.notify_all();
            }
        }
        if shared.cancelled() {
            return;
        }
        if is_hung(target.hwnd) {
            continue;
        }
        let budget = if target.is_front || target.is_popup {
            CURSOR_WINDOW_BUDGET
        } else {
            OTHER_WINDOW_BUDGET
        };
        let elements = scanner.scan(target, budget, shared);
        note_scan(shared, target, &elements);
        publish_elements(shared, target.hwnd, &elements);
        if !target.is_popup {
            seen.push((*target, elements));
        }
    }

    let mut round = 0;
    while !shared.cancelled() {
        let at = shared.lock().at;
        let hovered = hovered_window(shared, &seen);
        let sparse = seen.iter().any(|(_, tree)| tree.len() < SPARSE_NODES);
        let delay = hovered.as_ref().map_or_else(
            || rescan_delay(round, sparse, true, Duration::ZERO),
            |h| rescan_delay(round, sparse, h.fine, h.since),
        );
        let Some(delay) = delay else {
            // 光标移到别的窗口后可能又有要补扫的，睡到它移动或会话结束。
            let idle = |state: &mut State| state.at == at && !shared.cancelled();
            drop(shared.wake.wait_while(shared.lock(), idle));
            // 光标每动一下都会唤醒，稍等再看，避免跟着鼠标空转。
            shared.pause(RESCAN_IDLE);
            continue;
        };
        shared.pause(delay);
        // 等待期间光标可能已换位置，或点查询已经认出元素。
        let hovered = hovered_window(shared, &seen).filter(|h| !h.fine);
        if let Some(h) = &hovered {
            if !seen.iter().any(|(t, _)| t.hwnd == h.target.hwnd) {
                seen.push((h.target, Vec::new()));
            }
        }
        for (target, tree) in &mut seen {
            let is_hovered = hovered
                .as_ref()
                .is_some_and(|h| h.target.hwnd == target.hwnd);
            if !is_hovered && (round >= 2 || tree.len() >= SPARSE_NODES) {
                continue;
            }
            if shared.cancelled() {
                return;
            }
            if is_hung(target.hwnd) {
                continue;
            }
            let budget = if is_hovered {
                CURSOR_WINDOW_BUDGET
            } else {
                OTHER_WINDOW_BUDGET
            };
            let elements = scanner.scan(target, budget, shared);
            let levels = note_scan(shared, target, &elements);
            if elements.len() > tree.len() || (is_hovered && levels > 0) {
                publish_elements(shared, target.hwnd, &elements);
                *tree = elements;
            }
        }
        round += 1;
    }
}

/// 光标当前所在的窗口。
struct Hovered {
    target: Target,
    /// 该处是否已认出元素（点查询或元素树任一即可）。
    fine: bool,
    /// 光标进入这个窗口多久了。
    since: Duration,
}

fn hovered_window(shared: &Shared, seen: &[(Target, Vec<SnapElement>)]) -> Option<Hovered> {
    let state = shared.lock();
    let at = state.at?;
    let tree = seen.iter().find(|(t, _)| t.hwnd == at.hwnd);
    Some(Hovered {
        target: Target {
            hwnd: at.hwnd,
            bounds: at.bounds,
            is_popup: false,
            is_front: true,
        },
        fine: state.fine || tree.is_some_and(|(_, e)| tree_levels(e, at.pt, &at.bounds) > 0),
        since: state.visits.last().map_or(Duration::ZERO, |v| v.elapsed()),
    })
}

/// 记下一次扫描的结果，返回光标处认出了几层（光标不在这个窗口时为 0）。
fn note_scan(shared: &Shared, target: &Target, elements: &[SnapElement]) -> usize {
    let mut state = shared.lock();
    let Some(at) = state.at.filter(|at| at.hwnd == target.hwnd) else {
        return 0;
    };
    if let Some(visit) = state.visits.last_mut() {
        visit.scans += 1;
        visit.nodes = visit.nodes.max(elements.len() as u32);
    }
    let levels = tree_levels(elements, at.pt, &at.bounds);
    state.settle(at, levels);
    levels
}

fn publish_elements(shared: &Shared, hwnd: isize, elements: &[SnapElement]) {
    if !elements.is_empty() && !shared.cancelled() {
        shared.publish(SnapUpdate::Elements {
            hwnd,
            elements: elements.to_vec(),
        });
    }
}
