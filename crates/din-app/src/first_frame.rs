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
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, KillTimer, SetTimer, SetWindowLongPtrW, GWLP_HWNDPARENT,
};

const TIMER_ID: usize = 0x4449_4E46; // "DINF"
const POLL_MS: u32 = 10;
/// 特效一直编译不完时也要把窗口显示出来。从消息循环第一次轮询算起：打开窗口本身就可能占住
/// 主线程几百毫秒，算进来会在玻璃就绪之前就超时。
const LIMIT: Duration = Duration::from_millis(600);

/// 取消隐去后最多等几帧。
const MAX_FLUSHES: u32 = 6;

struct Pending {
    window: HWND,
    glass: Option<HWND>,
    until: Option<Instant>,
}

thread_local! {
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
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
            // 否则它会一直隐着，直到面板下一次被激活。
            for _ in 0..MAX_FLUSHES {
                let _ = DwmFlush();
                if !is_cloaked(glass) {
                    break;
                }
            }
            SetWindowLongPtrW(glass, GWLP_HWNDPARENT, 0);
        }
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
        && state != 0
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
