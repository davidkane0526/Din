//! 截图吸附的元素采集：两个后台线程分工，均不阻塞截图热键与 UI 线程。
//!
//! - **点查询线程**：对光标所在窗口调用 MSAA `accHitTest`。它直接询问指定窗口，既不会命中
//!   Din 自己的全屏蒙层，也由目标应用自行裁决重叠元素的前后关系，通常只需几毫秒。
//! - **扫描线程**：用 UI Automation 逐父节点批量采集元素树，为点查询过粗的应用兜底，
//!   并赶在蒙层抢占前台之前采完菜单等失焦即消失的弹出窗口。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use din_core::{insert_by_key, PhysicalPoint, PhysicalRect};
use windows::core::{IUnknown, Interface, VARIANT};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsHungAppWindow, IsWindowVisible, PostMessageW, OBJID_CLIENT,
};

use crate::window::{SnapElement, SnapWindow};

const MAX_WINDOWS: usize = 8;
const MAX_NODES: usize = 1200;
const MAX_DEPTH: u8 = 28;
const MIN_SIDE: u32 = 12;
/// 光标所在窗口最可能被截取，给足配额；其余窗口各自限时，避免重型窗口饿死后续窗口。
const CURSOR_WINDOW_BUDGET: Duration = Duration::from_millis(280);
const OTHER_WINDOW_BUDGET: Duration = Duration::from_millis(80);
/// 单次跨进程调用上限：`cancel` 无法打断进行中的 COM 调用，只能靠超时兜底。
const UIA_CALL_TIMEOUT_MS: u32 = 400;
/// Chromium 首次被查询时才开始构建无障碍树，节点过少说明尚未就绪，稍后重扫。
const SPARSE_NODES: usize = 40;
const RESCAN_DELAYS: [Duration; 2] = [Duration::from_millis(150), Duration::from_millis(300)];
/// Chromium 的 `accHitTest` 先返回近似值，真实命中异步算好后留给下一次调用，
/// 因此光标停稳后需按此间隔复查数次。
const PROBE_RECHECKS: [Duration; 4] = [
    Duration::from_millis(15),
    Duration::from_millis(40),
    Duration::from_millis(80),
    Duration::from_millis(200),
];
/// 首帧前的等待上限，自 `start` 起算；采集与截屏并行，通常截屏结束时已无需再等。
const INITIAL_WAIT: Duration = Duration::from_millis(15);
/// 菜单一旦消失就再也采不到，仅在确有弹出窗口时放宽首帧等待。
const POPUP_WAIT: Duration = Duration::from_millis(80);

/// 蒙层抢走前台后依然留在原位的“弹出窗口”。真正的菜单此时已经消失，留下来的只是样式
/// 相似的常驻窗口（任务栏、Chromium 工具窗口等），以后不必再为它们推迟首帧。
static LINGERING: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn lingering() -> MutexGuard<'static, Vec<isize>> {
    LINGERING.lock().unwrap_or_else(|e| e.into_inner())
}

/// 后台线程产出的增量结果，按 `hwnd` 关联窗口，不依赖列表下标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapUpdate {
    /// 某个窗口的完整元素树。
    Elements {
        hwnd: isize,
        elements: Vec<SnapElement>,
    },
    /// 某点下由内到外的元素链（不含顶层窗口自身）。
    Probe {
        hwnd: isize,
        chain: Vec<PhysicalRect>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Query {
    hwnd: isize,
    bounds: PhysicalRect,
    pt: PhysicalPoint,
}

#[derive(Default)]
struct State {
    query: Option<Query>,
    updates: Vec<SnapUpdate>,
    notify: Option<(isize, u32)>,
    probed: bool,
    popups_done: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    cancel: AtomicBool,
    /// 截屏时刻各窗口的位置，用于识别之后移动或隐藏的窗口。
    origins: Vec<(isize, RECT)>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// 窗口是否仍停在截屏时的位置。画面已冻结而元素坐标是实时读取的：
    /// 失焦后滑出或收起的面板会报出移动后的坐标，与画面错位，必须弃用。
    fn in_place(&self, hwnd: isize) -> bool {
        self.origins
            .iter()
            .any(|&(h, origin)| h == hwnd && window_rect(hwnd) == Some(origin))
    }

    fn publish(&self, update: SnapUpdate) {
        let mut state = self.lock();
        state.updates.push(update);
        // 队列非空时已有一条未处理的通知，不重复投递。
        if state.updates.len() == 1 {
            state.post_notify();
        }
    }

    /// 可被取消提前唤醒的等待。
    fn pause(&self, delay: Duration) {
        let _ = self
            .wake
            .wait_timeout_while(self.lock(), delay, |_| !self.cancelled());
    }
}

impl State {
    fn post_notify(&self) {
        if let Some((hwnd, msg)) = self.notify {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// 一次截图会话的元素采集器；释放时通知后台线程退出。
pub struct SnapTracker {
    shared: Arc<Shared>,
    started: Instant,
    /// 本次按弹出窗口等待过的窗口，会话结束时用来核对它们是否真的消失了。
    popups: Vec<isize>,
}

impl SnapTracker {
    /// 启动后台采集。应在截屏之前调用：与截屏并行可省去首帧等待，
    /// 菜单等弹出窗口也才来得及在蒙层抢占前台之前采完。
    pub fn start(windows: &[SnapWindow], cursor: PhysicalPoint) -> Self {
        let started = Instant::now();
        let shared = Arc::new(Shared {
            origins: windows
                .iter()
                .filter_map(|w| Some((w.hwnd, window_rect(w.hwnd)?)))
                .collect(),
            ..Default::default()
        });
        let front = windows.iter().find(|w| w.bounds.contains(cursor));
        {
            let mut state = shared.lock();
            state.query = front.map(|w| Query {
                hwnd: w.hwnd,
                bounds: w.bounds,
                pt: cursor,
            });
            state.probed = front.is_none();
        }

        let mut known = lingering();
        known.retain(|&h| windows.iter().any(|w| w.hwnd == h));
        // 弹出窗口最先，其次光标所在窗口，其余保持 Z 轴顺序。
        let mut targets = Vec::new();
        for w in windows {
            let target = Target {
                hwnd: w.hwnd,
                bounds: w.bounds,
                is_popup: w.is_popup && !known.contains(&w.hwnd),
                is_front: front.is_some_and(|f| f.hwnd == w.hwnd),
            };
            insert_by_key(&mut targets, target, |t| (!t.is_popup, !t.is_front));
        }
        drop(known);
        targets.truncate(MAX_WINDOWS);
        let popups = targets.iter().filter(|t| t.is_popup).map(|t| t.hwnd);
        let popups = popups.collect();

        if !windows.is_empty() {
            let probe = Arc::clone(&shared);
            std::thread::spawn(move || probe_loop(&probe));
            let scan = Arc::clone(&shared);
            std::thread::spawn(move || {
                scan_windows(&scan, &targets);
                // UIA 初始化失败等提前返回路径也不能让主线程空等。
                scan.lock().popups_done = true;
                scan.wake.notify_all();
            });
        }
        Self {
            shared,
            started,
            popups,
        }
    }

    /// 短暂等待首个点查询与弹出窗口采集；超时直接返回，迟到的结果仍会经通知送达。
    pub fn wait_initial(&self) {
        let has_popup = !self.popups.is_empty();
        let limit = if has_popup { POPUP_WAIT } else { INITIAL_WAIT };
        let remaining = limit.saturating_sub(self.started.elapsed());
        let _ = self
            .shared
            .wake
            .wait_timeout_while(self.shared.lock(), remaining, |s| {
                !s.probed || (has_popup && !s.popups_done)
            });
    }

    /// 设置结果就绪时要投递的窗口消息；已有积压结果时立即补发一次。
    pub fn set_notify(&self, hwnd: HWND, msg: u32) {
        let mut state = self.shared.lock();
        state.notify = Some((hwnd.0 as isize, msg));
        if !state.updates.is_empty() {
            state.post_notify();
        }
    }

    /// 请求查询某点；只保留最新请求，鼠标高速移动时不会积压。
    pub fn query(&self, hwnd: isize, bounds: PhysicalRect, pt: PhysicalPoint) {
        self.shared.lock().query = Some(Query { hwnd, bounds, pt });
        self.shared.wake.notify_all();
    }

    /// 取走目前已完成的全部结果。
    pub fn drain(&self) -> Vec<SnapUpdate> {
        std::mem::take(&mut self.shared.lock().updates)
    }
}

impl Drop for SnapTracker {
    fn drop(&mut self) {
        let stayed = self.popups.iter().filter(|&&h| self.shared.in_place(h));
        lingering().extend(stayed);
        // 持锁置位，避免工作线程在检查与等待之间错过唤醒。
        let _state = self.shared.lock();
        self.shared.cancel.store(true, Ordering::Relaxed);
        self.shared.wake.notify_all();
    }
}

struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// 可见窗口的当前位置；已隐藏或销毁时返回 `None`。
fn window_rect(hwnd: isize) -> Option<RECT> {
    let hwnd = HWND(hwnd as *mut _);
    let mut rect = RECT::default();
    unsafe {
        (IsWindowVisible(hwnd).as_bool() && GetWindowRect(hwnd, &mut rect).is_ok()).then_some(rect)
    }
}

fn is_hung(hwnd: isize) -> bool {
    unsafe { IsHungAppWindow(HWND(hwnd as *mut _)) }.as_bool()
}

// ---------------------------------------------------------------------------
// 点查询（MSAA）
// ---------------------------------------------------------------------------

fn probe_loop(shared: &Shared) {
    let _com = ComGuard::new();
    let mut last: Option<(Query, Vec<PhysicalRect>)> = None;
    let mut recheck = 0;
    loop {
        let mut state = shared.lock();
        while state.query.is_none() && !shared.cancelled() {
            let Some(&delay) = PROBE_RECHECKS.get(recheck) else {
                state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            let (guard, timeout) = shared
                .wake
                .wait_timeout(state, delay)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            if timeout.timed_out() {
                break;
            }
        }
        if shared.cancelled() {
            return;
        }
        let fresh = state.query.take();
        drop(state);

        recheck = if fresh.is_some() { 0 } else { recheck + 1 };
        let Some(query) = fresh.or(last.as_ref().map(|(q, _)| *q)) else {
            continue;
        };
        let mut chain = Vec::new();
        if shared.in_place(query.hwnd) && !is_hung(query.hwnd) {
            chain = probe_point(query.hwnd, query.bounds, query.pt);
            // 查询期间窗口可能刚好开始移动，读完再核对一次。
            if !shared.in_place(query.hwnd) {
                chain.clear();
            }
        }
        let changed = last
            .as_ref()
            .is_none_or(|(q, c)| q.hwnd != query.hwnd || *c != chain);
        if changed && !chain.is_empty() && !shared.cancelled() {
            shared.publish(SnapUpdate::Probe {
                hwnd: query.hwnd,
                chain: chain.clone(),
            });
        }
        last = Some((query, chain));
        shared.lock().probed = true;
        shared.wake.notify_all();
    }
}

/// 从 `hwnd` 客户区逐层 `accHitTest` 到最深元素，再沿 `accParent` 回溯出由内到外的矩形链。
fn probe_point(hwnd: isize, bounds: PhysicalRect, pt: PhysicalPoint) -> Vec<PhysicalRect> {
    let mut chain = Vec::new();
    let mut raw = std::ptr::null_mut();
    let ok = unsafe {
        AccessibleObjectFromWindow(
            HWND(hwnd as *mut _),
            OBJID_CLIENT.0 as u32,
            &IAccessible::IID,
            &mut raw,
        )
    };
    if ok.is_err() || raw.is_null() {
        return chain;
    }
    let mut node = unsafe { IAccessible::from_raw(raw) };
    let mut child = 0i32;
    for _ in 0..MAX_DEPTH {
        let Ok(hit) = (unsafe { node.accHitTest(pt.x, pt.y) }) else {
            break;
        };
        match hit_target(&hit) {
            Hit::Object(next) if next != node => node = next,
            Hit::Child(id) => {
                child = id;
                break;
            }
            _ => break,
        }
    }

    if child != 0 {
        push_clipped(&mut chain, acc_rect(&node, child), bounds, pt);
    }
    for _ in 0..MAX_DEPTH {
        let rect = acc_rect(&node, 0);
        // 滚动视口类容器会遮掉超出部分，内层矩形需按它收缩，避免选区越过标题栏或侧边栏。
        if let Some(view) = rect.filter(|_| clips_children(&node)) {
            for inner in &mut chain {
                *inner = inner.intersect(&view).unwrap_or(*inner);
            }
        }
        push_clipped(&mut chain, rect, bounds, pt);
        let parent = unsafe { node.accParent() }.and_then(|p| p.cast::<IAccessible>());
        match parent {
            // 走到覆盖整个窗口的节点即可停止，再往上是窗口框架与桌面。
            Ok(p) if rect.is_none_or(|r| r.intersect(&bounds) != Some(bounds)) => node = p,
            _ => break,
        }
    }
    chain
}

enum Hit {
    Object(IAccessible),
    Child(i32),
    None,
}

fn hit_target(value: &VARIANT) -> Hit {
    const VT_I4: u16 = 3;
    const VT_DISPATCH: u16 = 9;
    // SAFETY: 仅在 vt 标明类型后读取联合体对应字段；对象经 cast 自增引用，不接管原所有权。
    unsafe {
        let inner = &value.as_raw().Anonymous.Anonymous;
        match inner.vt {
            VT_I4 => Hit::Child(inner.Anonymous.lVal),
            VT_DISPATCH => IUnknown::from_raw_borrowed(&inner.Anonymous.pdispVal)
                .and_then(|u| u.cast().ok())
                .map_or(Hit::None, Hit::Object),
            _ => Hit::None,
        }
    }
}

fn acc_rect(node: &IAccessible, child: i32) -> Option<PhysicalRect> {
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    unsafe { node.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(child)) }.ok()?;
    (w > 0 && h > 0).then(|| PhysicalRect::new(x, y, w as u32, h as u32))
}

fn clips_children(node: &IAccessible) -> bool {
    let role = unsafe { node.get_accRole(&VARIANT::from(0)) }
        .ok()
        .and_then(|v| i32::try_from(&v).ok())
        .unwrap_or(0) as u32;
    matches!(
        role,
        ROLE_SYSTEM_DOCUMENT
            | ROLE_SYSTEM_LIST
            | ROLE_SYSTEM_OUTLINE
            | ROLE_SYSTEM_TABLE
            | ROLE_SYSTEM_PANE
            | ROLE_SYSTEM_CLIENT
    )
}

fn push_clipped(
    chain: &mut Vec<PhysicalRect>,
    rect: Option<PhysicalRect>,
    bounds: PhysicalRect,
    pt: PhysicalPoint,
) {
    if let Some(r) = rect.and_then(|r| r.intersect(&bounds)) {
        if r.contains(pt) && is_snappable(&r) && r != bounds && chain.last() != Some(&r) {
            chain.push(r);
        }
    }
}

fn is_snappable(r: &PhysicalRect) -> bool {
    r.width >= MIN_SIDE && r.height >= MIN_SIDE
}

// ---------------------------------------------------------------------------
// 整窗扫描（UI Automation）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Target {
    hwnd: isize,
    bounds: PhysicalRect,
    is_popup: bool,
    is_front: bool,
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

fn scan_windows(shared: &Shared, targets: &[Target]) {
    let _com = ComGuard::new();
    let Ok(scanner) = Scanner::new() else {
        return;
    };
    let mut sparse = Vec::new();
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
        if elements.len() < SPARSE_NODES && !target.is_popup {
            sparse.push((*target, elements.len()));
        }
        publish_elements(shared, target.hwnd, elements);
    }

    for delay in RESCAN_DELAYS {
        if sparse.is_empty() {
            return;
        }
        shared.pause(delay);
        for (target, count) in &mut sparse {
            if shared.cancelled() {
                return;
            }
            let elements = scanner.scan(target, OTHER_WINDOW_BUDGET, shared);
            if elements.len() > *count {
                *count = elements.len();
                publish_elements(shared, target.hwnd, elements);
            }
        }
        sparse.retain(|(_, count)| *count < SPARSE_NODES);
    }
}

fn publish_elements(shared: &Shared, hwnd: isize, elements: Vec<SnapElement>) {
    if !elements.is_empty() && !shared.cancelled() {
        shared.publish(SnapUpdate::Elements { hwnd, elements });
    }
}
