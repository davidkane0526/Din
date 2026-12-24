//! 贴图的保存与重启后恢复。

use super::actions::enable_click_through;
use super::{pin_states, spawn_pin, CLICK_THROUGH_HWNDS};
use crate::host::Screen;
use din_core::{PhysicalRect, ScreenCapture};
use din_ui_core::archive;
use din_ui_core::pin::{image_size, PinLook};
use din_ui_core::pin_store::{self, SavedPin};
use din_ui_core::placement::keep_on_screen;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::error;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindowVisible, ShowWindow, SW_HIDE,
};

thread_local! {
    /// 设置里的「重启后恢复贴图」；启动时读到设置之前为空，此时不碰存档。
    static ENABLED: Cell<Option<bool>> = const { Cell::new(None) };
    static LAST_ID: Cell<u64> = const { Cell::new(0) };
    /// 上次存下的内容，没有变化就不再写盘。
    static LAST: RefCell<Option<(PathBuf, Vec<SavedPin>)>> = const { RefCell::new(None) };
}

/// 最近一次提交的保存；排在它前面、还没开始的都不用做了。
static NEWEST: AtomicU64 = AtomicU64::new(0);

pub fn set_restore_enabled(on: bool) {
    ENABLED.with(|e| e.set(Some(on)));
}

fn new_image_id() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let id = now.max(LAST_ID.with(Cell::get) + 1);
    LAST_ID.with(|last| last.set(id));
    id
}

/// 把当前还开着的贴图存下来，写盘在后台完成；关掉这项设置后改为清空存档。
///
/// 退出、关机和关闭贴图时调用，平时每分钟一次，意外退出也只丢最近一分钟的改动。
pub fn save_open_pins() {
    if let Some(on) = ENABLED.with(Cell::get) {
        save_to(pin_store::default_dir(), on);
    }
}

fn save_to(dir: PathBuf, enabled: bool) {
    let mut pins = Vec::new();
    let mut images = Vec::new();
    if enabled {
        for (hwnd, state) in unsafe { pin_states() } {
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
                continue;
            }
            if state.image_id == 0 {
                state.image_id = new_image_id();
            }
            if !pin_store::image_path(&dir, state.image_id).is_file() {
                images.push((state.image_id, state.frame.clone()));
            }
            let m = state.metrics();
            pins.push(SavedPin {
                image: state.image_id,
                origin: din_core::PhysicalPoint::new(
                    rc.left + m.img_offset_x(),
                    rc.top + m.img_offset_y(),
                ),
                scale: state.scale,
                opacity: state.opacity,
                collapsed: state.collapsed,
                topmost: state.topmost,
                click_through: CLICK_THROUGH_HWNDS.with(|v| v.borrow().contains(&hwnd)),
                hidden: !unsafe { IsWindowVisible(hwnd) }.as_bool(),
            });
        }
    }
    let now = (dir, pins);
    if images.is_empty() && LAST.with(|l| l.borrow().as_ref() == Some(&now)) {
        return;
    }
    LAST.with(|l| *l.borrow_mut() = Some(now.clone()));
    let turn = NEWEST.fetch_add(1, Ordering::Relaxed) + 1;
    archive::run(
        move || {
            if NEWEST.load(Ordering::Relaxed) != turn {
                return Ok(());
            }
            pin_store::save(&now.0, &now.1, &images)
        },
        |err| error!("failed to save open pins: {err}"),
    );
}

/// 启动时把上次还开着的贴图摆回原处；原来的屏幕不在了，就挪到看得见的地方。
pub fn restore_pins() {
    if ENABLED.with(Cell::get) == Some(true) {
        restore_from(&pin_store::default_dir());
    }
}

fn restore_from(dir: &Path) {
    let saved = pin_store::load(dir);
    if saved.is_empty() {
        return;
    }
    let screens: Vec<PhysicalRect> = Screen
        .monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| m.bounds)
        .collect();
    for (pin, mut frame) in saved {
        let (w, h) = image_size(&frame, pin.scale, pin.collapsed);
        let shown = PhysicalRect::new(pin.origin.x, pin.origin.y, w as u32, h as u32);
        let at = keep_on_screen(shown, &screens);
        (frame.bounds.x, frame.bounds.y) = (at.x, at.y);
        let look = PinLook {
            image_id: pin.image,
            scale: pin.scale,
            opacity: pin.opacity,
            collapsed: pin.collapsed,
            topmost: pin.topmost,
        };
        let hwnd = match spawn_pin(frame, look) {
            Ok(hwnd) => hwnd,
            Err(err) => {
                error!("failed to restore pin: {err}");
                continue;
            }
        };
        if pin.click_through {
            for (_, state) in unsafe { pin_states() }.filter(|(h, _)| *h == hwnd) {
                unsafe { enable_click_through(hwnd, state) };
            }
        }
        if pin.hidden {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pin::{active_pin_count, toggle_all_pins_visibility};
    use din_core::CapturedFrame;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

    /// 看得见的一切：窗口位置大小，以及缩放、透明度等状态。
    fn looks() -> Vec<String> {
        unsafe { pin_states() }
            .map(|(hwnd, s)| {
                let mut rc = RECT::default();
                unsafe { GetWindowRect(hwnd, &mut rc).unwrap() };
                format!(
                    "{rc:?} {} {} {} {} {} {} {}",
                    s.scale,
                    s.opacity,
                    s.collapsed,
                    s.topmost,
                    CLICK_THROUGH_HWNDS.with(|v| v.borrow().contains(&hwnd)),
                    unsafe { IsWindowVisible(hwnd) }.as_bool(),
                    s.frame.bgra.iter().map(|&b| u64::from(b)).sum::<u64>(),
                )
            })
            .collect()
    }

    fn close(hwnds: Vec<HWND>) {
        for hwnd in hwnds {
            unsafe { DestroyWindow(hwnd).unwrap() };
        }
    }

    fn open_pins() -> Vec<HWND> {
        unsafe { pin_states() }.map(|(hwnd, _)| hwnd).collect()
    }

    /// 截图时贴图是一个独立的窗口，范围只有图片本身；隐藏的、鼠标穿透的不算。
    #[test]
    fn visible_pins_are_capture_targets() {
        let desktop = PhysicalRect::new(0, 0, 800, 600);
        let bounds = PhysicalRect::new(60, 70, 220, 130);
        let frame = CapturedFrame::new(bounds, vec![200; 220 * 130 * 4]).unwrap();
        let listed = || {
            let mut windows = Screen.windows(desktop);
            crate::pin::mark_pins(&mut windows);
            let is_pin = |w: &&din_core::SnapWindow| w.hwnd == 0;
            windows
                .iter()
                .filter(is_pin)
                .map(|w| w.bounds)
                .collect::<Vec<_>>()
        };
        crate::pin::spawn_pin_window(frame).unwrap();
        assert_eq!(listed(), [bounds]);
        toggle_all_pins_visibility();
        assert!(listed().is_empty());
        close(open_pins());
    }

    /// 5 张不同样子的贴图，存下、全部关掉再恢复，位置和样子都一样；关掉的不再出现。
    #[test]
    fn pins_look_the_same_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("din_pin_restart_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..5u8 {
            let k = i32::from(i);
            let bounds = PhysicalRect::new(40 + k * 60, 50 + k * 40, 200 + 10 * u32::from(i), 120);
            let pixel = [i * 40, 90, 200 - i * 30, 255];
            let frame =
                CapturedFrame::new(bounds, pixel.repeat((bounds.width * 120) as usize)).unwrap();
            let look = PinLook {
                image_id: 0,
                scale: [1.0, 0.5, 1.331, 0.9, 2.0][i as usize],
                opacity: [255, 180, 80, 230, 51][i as usize],
                collapsed: i == 3,
                topmost: i != 1,
            };
            let hwnd = spawn_pin(frame, look).unwrap();
            if i == 2 {
                for (_, state) in unsafe { pin_states() }.filter(|(h, _)| *h == hwnd) {
                    unsafe { enable_click_through(hwnd, state) };
                }
            }
        }
        let before = looks();
        assert_eq!(before.len(), 5);
        save_to(dir.clone(), true);
        archive::wait_idle();
        close(open_pins());
        assert_eq!(active_pin_count(), 0);

        restore_from(&dir);
        assert_eq!(looks(), before);

        // 关掉第一张，其余隐藏后再重启一次。
        close(vec![open_pins()[0]]);
        toggle_all_pins_visibility();
        let before = looks();
        save_to(dir.clone(), true);
        archive::wait_idle();
        close(open_pins());
        restore_from(&dir);
        assert_eq!(looks(), before);
        assert_eq!(before.len(), 4);

        // 关掉这项设置后，图片不再留在磁盘上。
        save_to(dir.clone(), false);
        archive::wait_idle();
        let left = std::fs::read_dir(&dir).unwrap().flatten();
        assert!(left.map(|f| f.file_name()).all(|n| n == "index.tsv"));
        close(open_pins());
        let _ = std::fs::remove_dir_all(dir);
    }
}
