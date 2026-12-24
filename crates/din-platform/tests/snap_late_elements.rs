//! 模拟刚启动、过一会儿才有元素的窗口：光标停住不动，也要在元素出现后认出来。
#![cfg(windows)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use din_core::{PhysicalPoint, PhysicalRect, SnapUpdate, SnapWindow};
use din_platform::{snap_reports, SnapTracker};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// 元素出现得比旧版停止查询（335 毫秒）晚得多。
const READY_AFTER_MS: u32 = 1100;
const BUTTON: (i32, i32, i32, i32) = (200, 150, 120, 40);

unsafe extern "system" fn late_window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let _ = KillTimer(hwnd, wp.0);
            let (x, y, w, h) = BUTTON;
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("OK"),
                WS_CHILD | WS_VISIBLE,
                x,
                y,
                w,
                h,
                hwnd,
                None,
                None,
                None,
            )
            .expect("button");
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 在自己的线程里建一个没有子控件的窗口，稍后才加上按钮。返回窗口和它的位置。
fn open_late_window() -> (isize, RECT) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || unsafe {
        let instance = GetModuleHandleW(None).unwrap();
        let class = WNDCLASSW {
            lpfnWndProc: Some(late_window),
            hInstance: instance.into(),
            lpszClassName: w!("Din.Test.LateWindow"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("secret window title"),
            WS_POPUP,
            40,
            40,
            640,
            480,
            None,
            None,
            instance,
            None,
        )
        .expect("window");
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, 1, READY_AFTER_MS, None);
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).unwrap();
        tx.send((hwnd.0 as isize, rect)).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    });
    rx.recv().unwrap()
}

#[test]
fn still_cursor_gets_the_element_once_the_app_has_it() {
    let (hwnd, r) = open_late_window();
    let opened = Instant::now();
    let (x, y, w, h) = BUTTON;
    let button = PhysicalRect::new(r.left + x, r.top + y, w as u32, h as u32);
    let cursor = PhysicalPoint::new(button.x + 30, button.y + 20);
    let window = SnapWindow {
        hwnd,
        bounds: PhysicalRect::from_ltrb(r.left, r.top, r.right, r.bottom),
        elements: Vec::new(),
        is_popup: false,
    };

    let tracker = SnapTracker::start(&[window], cursor);
    let started = Instant::now();
    tracker.wait_initial();
    let first_frame = started.elapsed();

    let mut found = None;
    while found.is_none() && opened.elapsed() < Duration::from_secs(4) {
        for update in tracker.drain() {
            let hit = match update {
                SnapUpdate::Probe { chain, .. } => chain.contains(&button),
                SnapUpdate::Elements { elements, .. } => elements.iter().any(|e| e.rect == button),
            };
            if hit {
                found.get_or_insert(opened.elapsed());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(tracker);
    let found = found.expect("按钮出现后一直没有认出来");
    println!("button at {READY_AFTER_MS} ms, recognised at {found:?}, first frame {first_frame:?}");
    // 复查间隔 200 毫秒，另留出 CI 机器忙时的余量。
    assert!(
        found < Duration::from_millis(READY_AFTER_MS as u64 + 900),
        "{found:?}"
    );

    let report = snap_reports().pop().expect("没有留下识别记录");
    println!("{report:?}");
    assert!(report.app.ends_with(".exe") && !report.app.contains('\\'));
    assert!(report.found_ms.is_some_and(|ms| ms >= 900), "{report:?}");
    // 记录里不能有窗口标题和控件文字。
    let text = format!("{report:?}");
    assert!(!text.contains("secret") && !text.contains("OK"), "{text}");
    unsafe {
        let _ = PostMessageW(HWND(hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
