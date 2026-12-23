use din_core::{
    parse_hotkey, ParsedHotKey, DEFAULT_CAPTURE_HOTKEY, DEFAULT_PIN_HOTKEY,
    DEFAULT_QUICK_COPY_HOTKEY, DEFAULT_SCREEN_DRAW_HOTKEY, DEFAULT_TOGGLE_PINS_HOTKEY,
    MAX_EXTRA_CAPTURE_HOTKEYS,
};
use tracing::warn;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};

use crate::error::PlatformError;

pub const HOTKEY_CAPTURE_ID: i32 = 1;
pub const HOTKEY_PIN_ID: i32 = 2;
pub const HOTKEY_TOGGLE_PINS_ID: i32 = 3;
pub const HOTKEY_QUICK_COPY_ID: i32 = 4;
pub const HOTKEY_SCREEN_DRAW_ID: i32 = 5;
pub const HOTKEY_CAPTURE_EXTRA_BASE_ID: i32 = 100;
/// 判断给定 `WM_HOTKEY` ID 是否属于截图快捷键（主快捷键或附加自定义快捷键）。
pub const fn is_capture_hotkey_id(id: i32) -> bool {
    id == HOTKEY_CAPTURE_ID
        || (id >= HOTKEY_CAPTURE_EXTRA_BASE_ID
            && id < HOTKEY_CAPTURE_EXTRA_BASE_ID + MAX_EXTRA_CAPTURE_HOTKEYS as i32)
}

fn win32_modifiers(spec: &ParsedHotKey) -> HOT_KEY_MODIFIERS {
    let mut mods = MOD_NOREPEAT.0;
    if spec.ctrl {
        mods |= MOD_CONTROL.0;
    }
    if spec.alt {
        mods |= MOD_ALT.0;
    }
    if spec.shift {
        mods |= MOD_SHIFT.0;
    }
    HOT_KEY_MODIFIERS(mods)
}

pub struct HotKeyRegistration {
    hwnd: HWND,
    id: i32,
    label: String,
}

impl HotKeyRegistration {
    /// 注册全局截图快捷键（仅注册默认 `F1` 或用户自定义的单快捷键，不做备用回退）。
    pub fn register_capture(hwnd: HWND, preferred: &str) -> Result<Self, PlatformError> {
        Self::register_single(hwnd, HOTKEY_CAPTURE_ID, preferred, DEFAULT_CAPTURE_HOTKEY)
    }

    /// 注册第 `index` 个附加全局截图快捷键（不回退默认值）。
    pub fn register_capture_extra(
        hwnd: HWND,
        index: usize,
        spec: &str,
    ) -> Result<Self, PlatformError> {
        if index >= MAX_EXTRA_CAPTURE_HOTKEYS || spec.trim().is_empty() {
            return Err(PlatformError::HotkeyRegistrationFailed);
        }
        Self::register_spec(hwnd, HOTKEY_CAPTURE_EXTRA_BASE_ID + index as i32, spec)
    }

    /// 注册全局一键选区复制到剪贴板快捷键（默认 `F4` 或用户自定义快捷键）。
    pub fn register_quick_copy(hwnd: HWND, preferred: &str) -> Result<Self, PlatformError> {
        Self::register_single(
            hwnd,
            HOTKEY_QUICK_COPY_ID,
            preferred,
            DEFAULT_QUICK_COPY_HOTKEY,
        )
    }

    /// 注册全局剪贴板贴图快捷键（默认 `F3` 或用户自定义快捷键）。
    pub fn register_pin(hwnd: HWND, preferred: &str) -> Result<Self, PlatformError> {
        Self::register_single(hwnd, HOTKEY_PIN_ID, preferred, DEFAULT_PIN_HOTKEY)
    }

    /// 注册全局隐藏/显示全部贴图快捷键（默认 `Shift+F3` 或用户自定义快捷键）。
    pub fn register_toggle_pins(hwnd: HWND, preferred: &str) -> Result<Self, PlatformError> {
        Self::register_single(
            hwnd,
            HOTKEY_TOGGLE_PINS_ID,
            preferred,
            DEFAULT_TOGGLE_PINS_HOTKEY,
        )
    }

    /// 注册全局屏幕画笔（Epic Pen）模式快捷键（默认 `Shift+F1` 或用户自定义快捷键）。
    pub fn register_screen_draw(hwnd: HWND, preferred: &str) -> Result<Self, PlatformError> {
        Self::register_single(
            hwnd,
            HOTKEY_SCREEN_DRAW_ID,
            preferred,
            DEFAULT_SCREEN_DRAW_HOTKEY,
        )
    }

    fn register_single(
        hwnd: HWND,
        id: i32,
        preferred: &str,
        default_spec: &str,
    ) -> Result<Self, PlatformError> {
        let target = preferred.trim();
        let spec = if target.is_empty() {
            default_spec
        } else {
            target
        };
        Self::register_spec(hwnd, id, spec)
    }

    fn register_spec(hwnd: HWND, id: i32, spec: &str) -> Result<Self, PlatformError> {
        let Some(parsed) = parse_hotkey(spec) else {
            warn!("invalid hotkey '{spec}'");
            return Err(PlatformError::HotkeyRegistrationFailed);
        };
        let result = unsafe { RegisterHotKey(hwnd, id, win32_modifiers(&parsed), parsed.vk) };
        if result.is_ok() {
            return Ok(Self {
                hwnd,
                id,
                label: parsed.label,
            });
        }
        warn!("hotkey {} is occupied", parsed.label);
        Err(PlatformError::HotkeyRegistrationFailed)
    }

    pub const fn id(&self) -> i32 {
        self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

impl Drop for HotKeyRegistration {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(self.hwnd, self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_spec_to_win32_modifiers() {
        let p = parse_hotkey("shift+ctrl+a").unwrap();
        assert_eq!(
            win32_modifiers(&p),
            HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0)
        );
        assert_eq!(win32_modifiers(&parse_hotkey("f1").unwrap()), MOD_NOREPEAT);
    }

    #[test]
    fn recognizes_capture_hotkey_id_range() {
        assert!(is_capture_hotkey_id(HOTKEY_CAPTURE_ID));
        assert!(is_capture_hotkey_id(HOTKEY_CAPTURE_EXTRA_BASE_ID));
        assert!(is_capture_hotkey_id(
            HOTKEY_CAPTURE_EXTRA_BASE_ID + MAX_EXTRA_CAPTURE_HOTKEYS as i32 - 1
        ));
        assert!(!is_capture_hotkey_id(
            HOTKEY_CAPTURE_EXTRA_BASE_ID + MAX_EXTRA_CAPTURE_HOTKEYS as i32
        ));
        assert_eq!(DEFAULT_SCREEN_DRAW_HOTKEY, "Shift+F1");
        assert_eq!(
            parse_hotkey(DEFAULT_SCREEN_DRAW_HOTKEY).unwrap().label,
            "Shift+F1"
        );
        assert!(!is_capture_hotkey_id(HOTKEY_PIN_ID));
        assert!(!is_capture_hotkey_id(HOTKEY_TOGGLE_PINS_ID));
        assert!(!is_capture_hotkey_id(HOTKEY_SCREEN_DRAW_ID));
    }
}
