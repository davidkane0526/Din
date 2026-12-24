//! 面板、菜单和悬浮窗打开时等玻璃特效编译好再出现。
//!
//! DWM 在材质挂载之后才异步编译玻璃特效（几十毫秒，第一次更久），编译完之前玻璃是空的。
//! 马上显示窗口，就会看到底色先出来、材质后补上的一次闪烁。这里先用 `DWMWA_CLOAK` 把面板和
//! 背后的玻璃隐去：窗口照常显示、绘制和获得焦点，DWM 也照常合成，只是不上屏；等玻璃就绪再
//! 让两个窗口同时出现。

use std::cell::RefCell;
use std::time::{Duration, Instant};

use din_platform::{material_host, material_ready};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_CLOAKED,
    DWM_CLOAKED_APP, DWM_CLOAKED_INHERITED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindow, IsIconic, IsWindow, IsWindowVisible, KillTimer, SetTimer, SetWindowLongPtrW,
    SetWindowPos, GWLP_HWNDPARENT, GW_HWNDNEXT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE,
};

const TIMER_ID: usize = 0x4449_4E46; // "DINF"
const POLL_MS: u32 = 10;
/// 特效一直编译不完时也要把窗口显示出来。从消息循环第一次轮询算起：打开窗口本身就可能占住
/// 主线程几百毫秒，算进来会在玻璃就绪之前就超时。
const LIMIT: Duration = Duration::from_millis(600);

/// 取消隐去后最多等几帧。
const MAX_FLUSHES: u32 = 6;

const SETTLE_TIMER_ID: usize = 0x4449_4E47; // "DING"
const SETTLE_MS: u32 = 50;
/// 出现之后再核对玻璃这么多次（约 1 秒）。
const SETTLE_CHECKS: u32 = 20;

struct Pending {
    window: HWND,
    glass: Option<HWND>,
    until: Option<Instant>,
}

/// 已经出现、还在核对玻璃有没有一起出现的窗口。
struct Settling {
    window: HWND,
    glass: HWND,
    left: u32,
}

thread_local! {
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
    static SETTLING: RefCell<Vec<Settling>> = const { RefCell::new(Vec::new()) };
}

/// 隐去还没显示的窗口及其玻璃，玻璃就绪后自动出现。隐去失败时窗口照旧直接显示。
pub(crate) fn hide_until_ready(window: HWND) {
    let glass = material_host(window);
    if !cloak(window, true) {
        return;
    }
    let glass = glass.filter(|&g| cloak(g, true));
    PENDING.with(|p| {
        p.borrow_mut().push(Pending {
            window,
            glass,
            until: None,
        })
    });
    if unsafe { SetTimer(window, TIMER_ID, POLL_MS, Some(poll)) } == 0 {
        reveal(window);
    }
}

/// 窗口是否还隐着、在等玻璃就绪。
pub(crate) fn is_waiting(window: HWND) -> bool {
    PENDING.with(|p| p.borrow().iter().any(|e| e.window == window))
}

unsafe extern "system" fn poll(window: HWND, _msg: u32, _id: usize, _time: u32) {
    let waiting = PENDING.with(|p| {
        let now = Instant::now();
        p.borrow_mut()
            .iter_mut()
            .find(|e| e.window == window)
            .is_some_and(|e| now < *e.until.get_or_insert(now + LIMIT))
    });
    if !waiting || material_ready(window) {
        let _ = KillTimer(window, TIMER_ID);
        reveal(window);
    }
}

fn reveal(window: HWND) {
    let entry = PENDING.with(|p| {
        let mut list = p.borrow_mut();
        // 顺便清掉还没出现就被关掉的窗口。
        list.retain(|e| unsafe { IsWindow(e.window) }.as_bool());
        let at = list.iter().position(|e| e.window == window)?;
        Some(list.remove(at))
    });
    let Some(entry) = entry else {
        return;
    };
    let glass = entry.glass.filter(|&g| unsafe { IsWindow(g) }.as_bool());
    unsafe {
        // 先后取消隐去两个窗口，仍可能落在两帧里。从属窗口跟着所有者一起隐去和出现，所以让玻璃
        // 临时从属于面板，只改面板一次，两者就在同一帧出现。面板自己的所有者不能动，否则任务栏
        // 按钮会消失。DwmFlush 保证窗口关系和隐去状态的先后顺序。
        if let Some(glass) = glass {
            SetWindowLongPtrW(glass, GWLP_HWNDPARENT, window.0 as isize);
            cloak(glass, false);
        }
        let _ = DwmFlush();
        cloak(window, false);
        if let Some(glass) = glass {
            // 玻璃的隐去状态是跟着面板继承来的，要等 DWM 真正取消之后才能解除从属，
            // 否则它会一直隐着。DWM 忙时这几帧可能不够，由后面的核对兜底。
            for _ in 0..MAX_FLUSHES {
                let _ = DwmFlush();
                if !is_cloaked(glass) {
                    break;
                }
            }
            SetWindowLongPtrW(glass, GWLP_HWNDPARENT, 0);
            settle_later(window, glass);
        }
    }
}

/// 解除从属时如果面板的隐去还没真正取消，玻璃会留在隐去状态，窗口就一直没有材质；
/// 这时对玻璃再取消一次隐去即可恢复。
fn settle_later(window: HWND, glass: HWND) {
    uncloak_if_stuck(glass);
    SETTLING.with(|s| {
        let mut list = s.borrow_mut();
        list.retain(|e| e.window != window && unsafe { IsWindow(e.window) }.as_bool());
        list.push(Settling {
            window,
            glass,
            left: SETTLE_CHECKS,
        });
    });
    unsafe { SetTimer(window, SETTLE_TIMER_ID, SETTLE_MS, Some(settle)) };
}

unsafe extern "system" fn settle(window: HWND, _msg: u32, _id: usize, _time: u32) {
    // 重新隐去等待期间不能动玻璃，出现后会重新开始核对。
    let glass = SETTLING.with(|s| {
        let mut list = s.borrow_mut();
        let at = list.iter().position(|e| e.window == window)?;
        list[at].left -= 1;
        let glass = list[at].glass;
        if list[at].left == 0 || is_waiting(window) || !IsWindow(glass).as_bool() {
            list.remove(at);
            let _ = KillTimer(window, SETTLE_TIMER_ID);
        }
        (!is_waiting(window) && IsWindow(glass).as_bool()).then_some(glass)
    });
    if let Some(glass) = glass {
        uncloak_if_stuck(glass);
        if restack_if_covered(window, glass) {
            tracing::warn!("玻璃窗口没有紧贴在面板后面，重新排列");
        }
    }
}

fn uncloak_if_stuck(glass: HWND) {
    if is_cloaked(glass) {
        tracing::warn!("玻璃窗口仍处于隐去状态，重新取消");
        cloak(glass, false);
    }
}

/// 玻璃必须紧贴在面板后面，中间隔了别的窗口就看不到了。返回是否重新排列过。
pub(crate) fn restack_if_covered(window: HWND, glass: HWND) -> bool {
    unsafe {
        // 面板或玻璃是有意收起的，不去动它。
        if !IsWindowVisible(window).as_bool()
            || IsIconic(window).as_bool()
            || !IsWindowVisible(glass).as_bool()
            || GetWindow(window, GW_HWNDNEXT).is_ok_and(|next| next == glass)
        {
            return false;
        }
        SetWindowPos(
            glass,
            window,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
        .is_ok()
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut state = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut state as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    }
    .is_ok()
        // 系统自己的隐去（如窗口在另一个虚拟桌面）不归这里管。
        && state & (DWM_CLOAKED_APP | DWM_CLOAKED_INHERITED) != 0
}

fn cloak(hwnd: HWND, on: bool) -> bool {
    let value = BOOL::from(on);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            (&value as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_TOPMOST, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    /// 用普通窗口顶替玻璃：真玻璃的合成器在测试线程退出时析构会死锁。
    #[test]
    fn glass_returns_behind_panel_after_overlay_is_raised() {
        let create = |owner: HWND| unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Din Test"),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                8,
                8,
                owner,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let raise = |hwnd: HWND| unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags).unwrap();
        };
        let overlay = create(HWND::default());
        let glass = create(HWND::default());
        let panel = create(overlay);
        let is_below = |upper: HWND, lower: HWND| unsafe {
            let mut cur = upper;
            while let Ok(next) = GetWindow(cur, GW_HWNDNEXT) {
                if next == lower {
                    return true;
                }
                cur = next;
            }
            false
        };

        restack_if_covered(panel, glass);
        assert!(is_below(glass, overlay));

        raise(overlay);
        assert!(is_below(panel, overlay));
        assert!(is_below(overlay, glass), "遮罩提到最前应把玻璃压到后面");

        assert!(restack_if_covered(panel, glass));
        assert!(is_below(panel, glass) && is_below(glass, overlay));

        unsafe {
            let _ = DestroyWindow(glass);
            let _ = DestroyWindow(overlay);
        }
    }
}
