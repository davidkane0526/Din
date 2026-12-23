use din_core::{
    parse_hotkey, HotkeyAction, HotkeyBackend, ParsedHotKey, MAX_EXTRA_CAPTURE_HOTKEYS,
};
use tracing::warn;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};

const CAPTURE_EXTRA_BASE_ID: i32 = 100;

fn hotkey_id(action: HotkeyAction) -> i32 {
    match action {
        HotkeyAction::Capture => 1,
        HotkeyAction::Pin => 2,
        HotkeyAction::TogglePins => 3,
        HotkeyAction::QuickCopy => 4,
        HotkeyAction::ScreenDraw => 5,
        HotkeyAction::CaptureExtra(i) => CAPTURE_EXTRA_BASE_ID + i as i32,
    }
}

/// 把 `WM_HOTKEY` 的编号换回操作，不是本模块注册的返回 `None`。
pub fn hotkey_action(id: i32) -> Option<HotkeyAction> {
    Some(match id {
        1 => HotkeyAction::Capture,
        2 => HotkeyAction::Pin,
        3 => HotkeyAction::TogglePins,
        4 => HotkeyAction::QuickCopy,
        5 => HotkeyAction::ScreenDraw,
        _ => {
            let extra = usize::try_from(id - CAPTURE_EXTRA_BASE_ID).ok()?;
            if extra >= MAX_EXTRA_CAPTURE_HOTKEYS {
                return None;
            }
            HotkeyAction::CaptureExtra(extra)
        }
    })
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

/// 向指定窗口投递 `WM_HOTKEY` 的全局快捷键。
pub struct WindowHotkeys(pub HWND);

impl HotkeyBackend for WindowHotkeys {
    fn register(&self, action: HotkeyAction, spec: &str) -> Option<String> {
        let Some(parsed) = parse_hotkey(spec) else {
            warn!("invalid hotkey '{spec}'");
            return None;
        };
        let id = hotkey_id(action);
        let result = unsafe { RegisterHotKey(self.0, id, win32_modifiers(&parsed), parsed.vk) };
        if result.is_err() {
            warn!(?action, "hotkey {} is occupied", parsed.label);
            return None;
        }
        Some(parsed.label)
    }

    fn unregister(&self, action: HotkeyAction) {
        unsafe {
            let _ = UnregisterHotKey(self.0, hotkey_id(action));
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
    fn hotkey_ids_round_trip() {
        use HotkeyAction::*;
        let last = CaptureExtra(MAX_EXTRA_CAPTURE_HOTKEYS - 1);
        for action in [
            Capture,
            QuickCopy,
            Pin,
            TogglePins,
            ScreenDraw,
            CaptureExtra(0),
            last,
        ] {
            assert_eq!(hotkey_action(hotkey_id(action)), Some(action));
        }
        assert_eq!(hotkey_action(hotkey_id(last) + 1), None);
        assert_eq!(hotkey_action(0), None);
        // Esc 等临时快捷键用的编号不能被误认。
        assert_eq!(hotkey_action(0x5100), None);
    }
}
