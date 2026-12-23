//! 吸附诊断：打印光标（或指定坐标）处的元素链、各窗口元素数与耗时，不进入 `din.exe`。
//!
//! 用法：`cargo run -p din-platform --example snap_dump -- [x y] [hwnd]`
//! 省略坐标时等待 3 秒后读取当前光标，便于先打开菜单；指定 `hwnd` 时只查该窗口（可被遮挡）。

use std::time::{Duration, Instant};

use din_core::{virtual_bounds, PhysicalPoint};
use din_platform::{
    enable_per_monitor_v2, enumerate_monitors, enumerate_visible_windows, SnapTracker,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

fn main() {
    enable_per_monitor_v2();
    let args: Vec<i64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let pt = if let [x, y, ..] = args[..] {
        PhysicalPoint::new(x as i32, y as i32)
    } else {
        std::thread::sleep(Duration::from_secs(3));
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.expect("GetCursorPos");
        PhysicalPoint::new(p.x, p.y)
    };

    let monitors = enumerate_monitors().expect("monitors");
    let mut windows = enumerate_visible_windows(virtual_bounds(&monitors).expect("bounds"));
    if let Some(&hwnd) = args.get(2) {
        windows.retain(|w| w.hwnd == hwnd as isize);
    }
    for w in &windows {
        println!("window {} {:?} popup={}", w.hwnd, w.bounds, w.is_popup);
    }

    let started = Instant::now();
    let tracker = SnapTracker::start(&windows, pt);
    tracker.wait_initial();
    println!("first frame wait: {:?}", started.elapsed());
    while started.elapsed() < Duration::from_millis(1500) {
        for update in tracker.drain() {
            let at = started.elapsed().as_millis();
            match update {
                din_core::SnapUpdate::Elements { hwnd, elements } => {
                    println!("[{at:>4}ms] tree  {hwnd}: {} elements", elements.len());
                    for e in elements.iter().filter(|e| e.rect.contains(pt)) {
                        println!("          {:?}", e.rect);
                    }
                }
                din_core::SnapUpdate::Probe { hwnd, chain } => {
                    println!("[{at:>4}ms] probe {hwnd} at {pt:?}");
                    for r in chain {
                        println!("          {r:?}");
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
