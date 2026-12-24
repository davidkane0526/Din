//! 临时占用全局 Esc 键。

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, VK_ESCAPE,
};

/// 临时全局 Esc 热键守卫（附带轮询兜底），析构时自动注销，确保任意焦点下均可按 Esc 退出。
pub(crate) struct GlobalEscGuard {
    pub hwnd: HWND,
    pub hotkey_id: i32,
    pub registered: bool,
    pub was_down: bool,
}

impl GlobalEscGuard {
    pub(crate) fn register(hwnd: HWND, hotkey_id: i32) -> Self {
        let registered = unsafe {
            RegisterHotKey(hwnd, hotkey_id, HOT_KEY_MODIFIERS(0), VK_ESCAPE.0 as u32).is_ok()
        };
        let was_down = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 };
        Self {
            hwnd,
            hotkey_id,
            registered,
            was_down,
        }
    }

    pub(crate) fn is_hotkey_registered(&self) -> bool {
        self.registered
    }

    /// 仅在系统热键注册失败时作为兜底检测 Esc 按下边沿。
    pub(crate) fn poll_fallback_pressed(&mut self) -> bool {
        if self.registered {
            return false;
        }
        let down = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 };
        let pressed = down && !self.was_down;
        self.was_down = down;
        pressed
    }
}

impl Drop for GlobalEscGuard {
    fn drop(&mut self) {
        if self.registered {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, self.hotkey_id);
            }
        }
    }
}
