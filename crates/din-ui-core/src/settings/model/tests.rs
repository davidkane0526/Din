use super::super::*;
use super::{HotkeyInput, SettingsModel, UpdateEvent};
use crate::update::UpdateCheckResult;
#[test]
fn hotkey_recording_waits_for_a_main_key_and_rejects_conflicts() {
    let mut m = SettingsModel::new(AppConfig::default(), ActiveHotkeys::default(), 1.0);
    assert_eq!(
        m.record_hotkey(0x41, true, false, false),
        HotkeyInput::Pending
    );
    m.recording_hotkey = Some(HotkeyTarget::Capture);
    assert_eq!(
        m.record_hotkey(0x11, true, false, false),
        HotkeyInput::Pending
    );
    assert!(matches!(
        m.record_hotkey(0x41, false, false, false),
        HotkeyInput::Rejected {
            auto_hide: false,
            ..
        }
    ));
    assert_eq!(
        m.record_hotkey(0x4B, true, true, true),
        HotkeyInput::Assigned
    );
    assert_eq!(m.recording_hotkey, None);
    assert_eq!(m.config.hotkey_capture, "Ctrl+Alt+Shift+K");

    m.recording_hotkey = Some(HotkeyTarget::QuickCopy);
    assert!(matches!(
        m.record_hotkey(0x4B, true, true, true),
        HotkeyInput::Rejected {
            auto_hide: true,
            ..
        }
    ));
    assert_eq!(
        m.record_hotkey(0x1B, false, false, false),
        HotkeyInput::Cancelled
    );
}

#[test]
fn update_events_drive_the_status_line() {
    let mut m = SettingsModel::new(AppConfig::default(), ActiveHotkeys::default(), 1.0);
    m.update_checking = true;
    m.on_update_event(UpdateEvent::AutoInstalling {
        latest: "v9.0.0".into(),
        url: "u".into(),
    });
    assert!(!m.update_checking && m.update_installing);
    assert_eq!(m.update_available.as_deref(), Some("v9.0.0"));
    m.on_update_event(UpdateEvent::Installed(Err("x".into())));
    assert!(matches!(&m.update_status, Some((false, _, None))));
    m.on_update_event(UpdateEvent::Checked(UpdateCheckResult::UpToDate {
        current: "1".into(),
    }));
    assert_eq!(m.update_available, None);
}
