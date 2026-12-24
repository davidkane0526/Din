//! 自动滚动线程与模拟滚轮。

use din_core::PhysicalRect;
use din_stitch::StitchDirection;
use din_ui_core::stitch::*;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, POINT, WPARAM};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, PostMessageW, SetCursorPos, WindowFromPoint, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
};

pub const AUTO_SCROLL_IDLE: Duration = Duration::from_millis(1400);
pub const AUTO_SCROLL_INITIAL_IDLE: Duration = Duration::from_millis(2800);

/// `SYNCHRONIZE | TIMER_MODIFY_STATE`，满足高精度等待计时器设置与等待的最小权限。
pub const WAITABLE_TIMER_ACCESS: u32 = 0x0010_0002;

/// Windows 高精度等待计时器（RAII 句柄），避免默认 15.6ms 系统时钟粒度导致 60Hz 滚动节拍抖动。
pub struct HighResWaitTimer {
    pub handle: Option<HANDLE>,
}

impl HighResWaitTimer {
    pub fn new() -> Self {
        let handle = unsafe {
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                WAITABLE_TIMER_ACCESS,
            )
            .ok()
        };
        Self { handle }
    }

    pub fn sleep(&self, dur: Duration) {
        if dur.is_zero() {
            return;
        }
        if let Some(h) = self.handle {
            let ticks_100ns = -((dur.as_nanos() / 100) as i64).max(1_000);
            unsafe {
                if SetWaitableTimer(h, &ticks_100ns, 0, None, None, false).is_ok() {
                    let _ = WaitForSingleObject(h, INFINITE);
                    return;
                }
            }
        }
        std::thread::sleep(dur);
    }
}

impl Drop for HighResWaitTimer {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

pub struct AutoScrollShared {
    pub running: AtomicBool,
    pub appended_seen: AtomicBool,
}

#[derive(Clone, Copy)]
pub struct AutoScrollTarget {
    pub rect: PhysicalRect,
    pub direction: StitchDirection,
    pub excluded: [isize; 5],
}

/// 独立后台 60Hz 自动滚动控制器：完全脱离 UI 线程的抓屏与拼接耗时，保证首帧起即稳定推流并支持 Win10 兜底。
pub struct AutoScrollController {
    pub shared: Option<Arc<AutoScrollShared>>,
    pub last_progress: Instant,
    pub has_appended: bool,
}

impl AutoScrollController {
    pub fn new(now: Instant) -> Self {
        Self {
            shared: None,
            last_progress: now,
            has_appended: false,
        }
    }

    pub fn is_active(&self) -> bool {
        self.shared.is_some()
    }

    pub fn start(&mut self, target: AutoScrollTarget, now: Instant) {
        self.stop();
        let shared = Arc::new(AutoScrollShared {
            running: AtomicBool::new(true),
            appended_seen: AtomicBool::new(false),
        });
        self.shared = Some(Arc::clone(&shared));
        self.last_progress = now;
        self.has_appended = false;

        din_core::background(move || {
            let timer = HighResWaitTimer::new();
            let mut driver = AutoScrollDriver::new(Instant::now());
            driver.start(Instant::now());
            let tick = Duration::from_millis(AUTO_SCROLL_TICK_MS);
            let mut next_deadline = Instant::now();

            while shared.running.load(Ordering::Acquire) {
                if shared.appended_seen.load(Ordering::Acquire) {
                    driver.note_appended();
                }
                let now = Instant::now();
                if let Some(cmd) = driver.next_wheel_step(now) {
                    if !shared.running.load(Ordering::Acquire) {
                        break;
                    }
                    match cmd {
                        ScrollCommand::PostMessage(delta) => {
                            if !post_smooth_wheel_scroll(
                                target.rect,
                                target.direction,
                                delta,
                                target.excluded,
                            ) {
                                driver.note_post_failed();
                            }
                        }
                        ScrollCommand::SendInput(delta) => {
                            send_input_wheel_scroll(target.rect, target.direction, delta, &timer);
                        }
                    }
                }

                next_deadline += tick;
                let after = Instant::now();
                if next_deadline <= after {
                    next_deadline = after;
                } else {
                    timer.sleep(next_deadline - after);
                }
            }
        });
    }

    pub fn stop(&mut self) {
        if let Some(shared) = self.shared.take() {
            shared.running.store(false, Ordering::Release);
        }
    }

    pub fn note_appended(&mut self, now: Instant) {
        self.last_progress = now;
        self.has_appended = true;
        if let Some(shared) = &self.shared {
            shared.appended_seen.store(true, Ordering::Release);
        }
    }

    pub fn is_idle_timeout(&self, now: Instant) -> bool {
        if !self.is_active() {
            return false;
        }
        let limit = if self.has_appended {
            AUTO_SCROLL_IDLE
        } else {
            AUTO_SCROLL_INITIAL_IDLE
        };
        now.saturating_duration_since(self.last_progress) >= limit
    }
}

impl Drop for AutoScrollController {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 直接向选区中心下的目标窗口投递平滑滚轮消息（纵向 `WM_MOUSEWHEEL` / 横向 `WM_MOUSEHWHEEL`），
/// 全程不移动系统鼠标指针，彻底消除光标闪烁；返回是否成功投递至非本应用的目标窗口。
pub fn post_smooth_wheel_scroll(
    rect: PhysicalRect,
    direction: StitchDirection,
    step_magnitude: i16,
    excluded_hwnds: [isize; 5],
) -> bool {
    let cx = rect.x + rect.width as i32 / 2;
    let cy = rect.y + rect.height as i32 / 2;
    unsafe {
        let target = WindowFromPoint(POINT { x: cx, y: cy });
        let raw = target.0 as isize;
        if target.0.is_null() || excluded_hwnds.contains(&raw) {
            return false;
        }
        let mag = step_magnitude.abs().max(1);
        let (msg, delta): (u32, i16) = match direction {
            StitchDirection::Vertical => (WM_MOUSEWHEEL, -mag),
            StitchDirection::Horizontal => (WM_MOUSEHWHEEL, mag),
        };
        let wparam = WPARAM(((delta as u16) as usize) << 16);
        let lparam = LPARAM((((cy as u16) as isize) << 16) | ((cx as u16) as isize));
        PostMessageW(target, msg, wparam, lparam).is_ok()
    }
}

/// 硬件级 `SendInput` 滚轮兜底：用于 Win10 UWP、资源管理器、微信/Qt、Firefox 等忽略 `PostMessageW` 的窗口。
///
/// 若当前光标位于选区之外（例如停在“停止滚动”按钮上），仅在发送滚轮的 15ms 内短暂移至选区中心再自动归位，
/// 既保证 `win32k` 将真实滚轮事件路由到选区下窗口，又不影响用户随时点击停止。
pub fn send_input_wheel_scroll(
    rect: PhysicalRect,
    direction: StitchDirection,
    step_magnitude: i16,
    timer: &HighResWaitTimer,
) {
    let cx = rect.x + rect.width as i32 / 2;
    let cy = rect.y + rect.height as i32 / 2;
    let mag = step_magnitude.abs().max(1);
    let (flag, delta): (_, i32) = match direction {
        StitchDirection::Vertical => (MOUSEEVENTF_WHEEL, -(mag as i32)),
        StitchDirection::Horizontal => (MOUSEEVENTF_HWHEEL, mag as i32),
    };

    unsafe {
        let mut saved = POINT::default();
        let has_saved = GetCursorPos(&mut saved).is_ok();
        let already_inside = has_saved
            && saved.x >= rect.x + 4
            && saved.x < rect.right() - 4
            && saved.y >= rect.y + 4
            && saved.y < rect.bottom() - 4;
        let moved = if !already_inside {
            SetCursorPos(cx, cy).is_ok()
        } else {
            false
        };

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: flag,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let _ = SendInput(&[input], size_of::<INPUT>() as i32);

        if moved && has_saved {
            timer.sleep(Duration::from_millis(15));
            let mut after = POINT::default();
            if GetCursorPos(&mut after).is_ok()
                && (after.x - cx).abs() <= 4
                && (after.y - cy).abs() <= 4
            {
                let _ = SetCursorPos(saved.x, saved.y);
            }
        }
    }
}
