//! 录屏键鼠实时提示的状态机与 Windows 低级全局钩子（`WH_KEYBOARD_LL` / `WH_MOUSE_LL`）。
//!
//! 职责边界：
//! - 通过低级钩子实时捕获瞬时按键与鼠标点击（解决旧版 `WM_TIMER` 轮询大量漏键问题）；
//! - 维护防连发重复状态、单独修饰键轻点识别、连续相同按键折叠计数（`×2`/`×3`）及点击波纹队列；
//! - 提供线程安全的只读快照 [`HudSnapshot`] 供实时屏幕浮窗与后台录屏编码线程共用。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use din_core::{PhysicalPoint, PhysicalRect};
use din_ui_core::record::hud::{ClickButton, HudSnapshot, InputHudInner};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// 线程安全的键鼠 HUD 共享总线，连接低级钩子、实时屏幕浮窗与后台录制线程。
pub(super) struct InputHudShared {
    enabled: AtomicBool,
    inner: Mutex<InputHudInner>,
}

impl InputHudShared {
    pub(super) fn new(rect: PhysicalRect, enabled: bool) -> Arc<Self> {
        Arc::new(Self {
            enabled: AtomicBool::new(enabled),
            inner: Mutex::new(InputHudInner::new(rect)),
        })
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.reset();
        }
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub(super) fn reset(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.reset();
        }
    }

    /// 更新录屏工具栏与弹层的屏幕矩形，避免点击工具栏按钮误触发录屏区域内的鼠标波纹。
    pub(super) fn set_excluded_rects(&self, bar: PhysicalRect, popup: PhysicalRect) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.excluded_rects = [bar, popup];
        }
    }

    pub(super) fn snapshot(&self, now: Instant) -> HudSnapshot {
        if !self.is_enabled() {
            return HudSnapshot::default();
        }
        let Ok(mut inner) = self.inner.lock() else {
            return HudSnapshot::default();
        };
        inner.prune_expired(now);
        HudSnapshot {
            ripples: inner.ripples.clone(),
            keys: inner.keys.iter().cloned().collect(),
        }
    }

    fn modifier_flags(&self, inner: &InputHudInner) -> (bool, bool, bool, bool) {
        unsafe {
            let ctrl = inner.held_keys[VK_LCONTROL.0 as usize]
                || inner.held_keys[VK_RCONTROL.0 as usize]
                || GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = inner.held_keys[VK_LMENU.0 as usize]
                || inner.held_keys[VK_RMENU.0 as usize]
                || GetAsyncKeyState(VK_MENU.0 as i32) < 0;
            let shift = inner.held_keys[VK_LSHIFT.0 as usize]
                || inner.held_keys[VK_RSHIFT.0 as usize]
                || GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
            let win = inner.held_keys[VK_LWIN.0 as usize]
                || inner.held_keys[VK_RWIN.0 as usize]
                || GetAsyncKeyState(VK_LWIN.0 as i32) < 0
                || GetAsyncKeyState(VK_RWIN.0 as i32) < 0;
            (ctrl, alt, shift, win)
        }
    }
}

static ACTIVE_HUD_SINK: OnceLock<Mutex<Option<Weak<InputHudShared>>>> = OnceLock::new();

/// RAII 低级键盘 + 鼠标全局钩子守卫（随录屏会话自动安装与卸载）。
pub(super) struct LowLevelInputHook {
    kbd_hook: HHOOK,
    mouse_hook: HHOOK,
}

impl LowLevelInputHook {
    pub(super) fn install(shared: &Arc<InputHudShared>) -> Self {
        let slot = ACTIVE_HUD_SINK.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(Arc::downgrade(shared));
        }

        let kbd_hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0) }
                .unwrap_or_default();
        let mouse_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0) }
            .unwrap_or_default();

        Self {
            kbd_hook,
            mouse_hook,
        }
    }
}

impl Drop for LowLevelInputHook {
    fn drop(&mut self) {
        unsafe {
            if !self.kbd_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(self.kbd_hook);
            }
            if !self.mouse_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(self.mouse_hook);
            }
        }
        if let Some(slot) = ACTIVE_HUD_SINK.get() {
            if let Ok(mut guard) = slot.lock() {
                *guard = None;
            }
        }
    }
}

fn with_active_hud(f: impl FnOnce(&Arc<InputHudShared>)) {
    let Some(slot) = ACTIVE_HUD_SINK.get() else {
        return;
    };
    let shared = slot
        .try_lock()
        .ok()
        .and_then(|guard| guard.as_ref().and_then(Weak::upgrade));
    if let Some(s) = shared {
        if s.is_enabled() {
            f(&s);
        }
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let msg = wparam.0 as u32;
        if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP) {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let vk = kb.vkCode as u16;
            with_active_hud(|shared| {
                if let Ok(mut inner) = shared.inner.try_lock() {
                    let now = Instant::now();
                    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                        let (ctrl, alt, shift, win) = shared.modifier_flags(&inner);
                        inner.on_key_down(vk, ctrl, alt, shift, win, now);
                    } else {
                        inner.on_key_up(vk, now);
                    }
                }
            });
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let button = match wparam.0 as u32 {
            WM_LBUTTONDOWN => Some(ClickButton::Left),
            WM_RBUTTONDOWN => Some(ClickButton::Right),
            WM_MBUTTONDOWN => Some(ClickButton::Middle),
            _ => None,
        };
        if let Some(btn) = button {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let pt = PhysicalPoint::new(ms.pt.x, ms.pt.y);
            with_active_hud(|shared| {
                if let Ok(mut inner) = shared.inner.try_lock() {
                    inner.on_mouse_click(pt, btn, Instant::now());
                }
            });
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}
