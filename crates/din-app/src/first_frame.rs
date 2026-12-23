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
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, KillTimer, SetTimer, SetWindowLongPtrW, GWLP_HWNDPARENT,
};

const TIMER_ID: usize = 0x4449_4E46; // "DINF"
const POLL_MS: u32 = 10;
/// 特效一直编译不完时也要把窗口显示出来。
const LIMIT: Duration = Duration::from_millis(600);

struct Pending {
    window: HWND,
    glass: Option<HWND>,
    until: Instant,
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
            until: Instant::now() + LIMIT,
        })
    });
    if unsafe { SetTimer(window, TIMER_ID, POLL_MS, Some(poll)) } == 0 {
        reveal(window);
    }
}

unsafe extern "system" fn poll(window: HWND, _msg: u32, _id: usize, _time: u32) {
    let waiting = PENDING.with(|p| {
        p.borrow()
            .iter()
            .any(|e| e.window == window && Instant::now() < e.until)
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
            let _ = DwmFlush();
            SetWindowLongPtrW(glass, GWLP_HWNDPARENT, 0);
        }
    }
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
