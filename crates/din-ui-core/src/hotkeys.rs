//! 按配置绑定全部全局快捷键，并给出设置中心与托盘要显示的文字。

use din_core::{
    tr, trf, HotkeyAction, HotkeyBackend, DEFAULT_CAPTURE_HOTKEY, DEFAULT_PIN_HOTKEY,
    DEFAULT_QUICK_COPY_HOTKEY, DEFAULT_SCREEN_DRAW_HOTKEY, DEFAULT_TOGGLE_PINS_HOTKEY,
    MAX_EXTRA_CAPTURE_HOTKEYS,
};

use crate::config::AppConfig;
use crate::settings::ActiveHotkeys;

pub struct Hotkeys<B: HotkeyBackend> {
    backend: B,
    /// 配置里的每个快捷键及其显示文字，`None` 为绑定失败。
    bound: Vec<(HotkeyAction, Option<String>)>,
}

impl<B: HotkeyBackend> Hotkeys<B> {
    pub const fn new(backend: B) -> Self {
        Self {
            backend,
            bound: Vec::new(),
        }
    }

    /// 释放旧快捷键并按配置重新绑定，返回是否全部成功。
    pub fn rebind(&mut self, config: &AppConfig) -> bool {
        self.unbind_all();
        let or_default = |spec: &str, default: &str| {
            let spec = spec.trim();
            if spec.is_empty() { default } else { spec }.to_string()
        };
        let mut specs = vec![(
            HotkeyAction::Capture,
            or_default(&config.hotkey_capture, DEFAULT_CAPTURE_HOTKEY),
        )];
        // 附加截图键没有默认值，留空或超出数量即视为失败。
        for (i, spec) in config.hotkey_capture_extra.iter().enumerate() {
            let spec = if i < MAX_EXTRA_CAPTURE_HOTKEYS {
                spec.trim()
            } else {
                ""
            };
            specs.push((HotkeyAction::CaptureExtra(i), spec.to_string()));
        }
        specs.extend([
            (
                HotkeyAction::QuickCopy,
                or_default(&config.hotkey_quick_copy, DEFAULT_QUICK_COPY_HOTKEY),
            ),
            (
                HotkeyAction::Pin,
                or_default(&config.hotkey_pin, DEFAULT_PIN_HOTKEY),
            ),
            (
                HotkeyAction::TogglePins,
                or_default(&config.hotkey_toggle_pins, DEFAULT_TOGGLE_PINS_HOTKEY),
            ),
            (
                HotkeyAction::ScreenDraw,
                or_default(&config.hotkey_screen_draw, DEFAULT_SCREEN_DRAW_HOTKEY),
            ),
        ]);
        for (action, spec) in specs {
            let label = if spec.is_empty() {
                None
            } else {
                self.backend.register(action, &spec)
            };
            self.bound.push((action, label));
        }
        self.bound.iter().all(|(_, label)| label.is_some())
    }

    fn unbind_all(&mut self) {
        for (action, label) in self.bound.drain(..) {
            if label.is_some() {
                self.backend.unregister(action);
            }
        }
    }

    pub fn label(&self, action: HotkeyAction) -> Option<&str> {
        self.bound
            .iter()
            .find(|(a, _)| *a == action)
            .and_then(|(_, label)| label.as_deref())
    }

    pub fn active(&self) -> ActiveHotkeys {
        let label = |action| self.label(action).map(str::to_string);
        ActiveHotkeys {
            capture: label(HotkeyAction::Capture)
                .unwrap_or_else(|| tr!("未绑定", "Not set").into()),
            capture_extra: self
                .bound
                .iter()
                .filter(|(a, _)| matches!(a, HotkeyAction::CaptureExtra(_)))
                .map(|(_, label)| label.clone())
                .collect(),
            quick_copy: label(HotkeyAction::QuickCopy),
            pin: label(HotkeyAction::Pin),
            toggle_pins: label(HotkeyAction::TogglePins),
            screen_draw: label(HotkeyAction::ScreenDraw),
        }
    }

    /// 全部截图快捷键的简短写法。
    pub fn capture_summary(&self) -> String {
        let labels: Vec<&str> = self
            .bound
            .iter()
            .filter(|(a, _)| matches!(a, HotkeyAction::Capture | HotkeyAction::CaptureExtra(_)))
            .filter_map(|(_, label)| label.as_deref())
            .collect();
        match labels.as_slice() {
            [] => tr!("未绑定", "Not set").to_string(),
            [only] => (*only).to_string(),
            [first, second] => format!("{first} / {second}"),
            [first, rest @ ..] => format!("{first} (+{})", rest.len()),
        }
    }

    /// 托盘提示文字，`update` 为可用的新版本。
    pub fn tray_tooltip(&self, update: Option<&str>) -> String {
        let cap = self.capture_summary();
        let base = match self.label(HotkeyAction::Pin) {
            Some(p) => format!("Din ({cap} / {p})"),
            None => format!("Din ({cap})"),
        };
        match update {
            Some(latest) => trf!("{base} · 有新版本 {latest}", "{base} · {latest} available"),
            None => base,
        }
    }
}

impl<B: HotkeyBackend> Drop for Hotkeys<B> {
    fn drop(&mut self) {
        self.unbind_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// 只记录占用情况的后端，`F9` 视为已被其他程序占用。
    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Vec<HotkeyAction>>>);

    impl HotkeyBackend for Fake {
        fn register(&self, action: HotkeyAction, spec: &str) -> Option<String> {
            if spec == "F9" {
                return None;
            }
            self.0.borrow_mut().push(action);
            Some(spec.to_string())
        }

        fn unregister(&self, action: HotkeyAction) {
            self.0.borrow_mut().retain(|a| *a != action);
        }
    }

    #[test]
    fn rebinds_reports_conflicts_and_releases_on_drop() {
        let fake = Fake::default();
        let mut keys = Hotkeys::new(fake.clone());
        let mut config = AppConfig {
            hotkey_capture: String::new(),
            hotkey_capture_extra: vec!["F6".into(), "F7".into()],
            ..AppConfig::default()
        };
        assert!(keys.rebind(&config));
        assert_eq!(keys.label(HotkeyAction::Capture), Some("F1"));
        assert_eq!(keys.capture_summary(), "F1 (+2)");
        assert_eq!(fake.0.borrow().len(), 7);

        // 占用与留空都算失败，其余快捷键照常可用，旧的不会残留。
        config.hotkey_pin = "F9".into();
        config.hotkey_capture_extra = vec![String::new()];
        assert!(!keys.rebind(&config));
        assert_eq!(keys.active().pin, None);
        assert_eq!(keys.active().capture_extra, vec![None]);
        assert_eq!(keys.tray_tooltip(None), "Din (F1)");
        assert_eq!(fake.0.borrow().len(), 4);

        drop(keys);
        assert!(fake.0.borrow().is_empty());
    }
}
