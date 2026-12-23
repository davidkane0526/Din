pub mod clipboard;
pub mod dpi;
pub mod elevation;
pub mod error;
mod exit;
pub mod hotkey;
pub mod instance;
mod language;
pub mod material;
pub mod memory;
pub mod monitor;
pub mod save;
pub mod snap;
pub mod tray;
mod user_settings;
pub mod window;

pub use clipboard::{
    read_clipboard_content, set_clipboard_owner, write_image_to_clipboard, write_text_to_clipboard,
    ClipboardContent,
};
pub use dpi::enable_per_monitor_v2;
pub use elevation::{
    has_elevated_handoff_arg, is_elevated, relaunch_as_admin, run_as_admin_and_wait,
    should_request_admin_on_startup, ELEVATED_HANDOFF_ARG,
};
pub use error::PlatformError;
pub use exit::exit_now;
pub use hotkey::{
    format_hotkey, is_capture_hotkey_id, parse_hotkey, HotKeyRegistration, ParsedHotKey,
    DEFAULT_CAPTURE_HOTKEY, DEFAULT_PIN_HOTKEY, DEFAULT_QUICK_COPY_HOTKEY,
    DEFAULT_SCREEN_DRAW_HOTKEY, DEFAULT_TOGGLE_PINS_HOTKEY, HOTKEY_CAPTURE_EXTRA_BASE_ID,
    HOTKEY_CAPTURE_ID, HOTKEY_PIN_ID, HOTKEY_QUICK_COPY_ID, HOTKEY_SCREEN_DRAW_ID,
    HOTKEY_TOGGLE_PINS_ID, MAX_EXTRA_CAPTURE_HOTKEYS,
};
pub use instance::SingleInstance;
pub use language::system_ui_is_chinese;
pub use material::{
    detach_thread_sessions, find_backdrop_host_hwnd, is_system_dark_mode, material_abi_version,
    material_host, material_last_error, material_ready, query_material_capabilities,
    DkmControlShapeV1, GlassFlags, GlassParams, MaterialBackend, MaterialCapabilities,
    MaterialFallbackReason, MaterialResult, MaterialSession, SurfaceRole,
};
pub use memory::{process_memory_usage, trim_working_set};
pub use monitor::enumerate_monitors;
pub use save::{
    local_datetime_stamp, pick_file_dialog, pick_folder_dialog, save_file_dialog,
    save_png_with_dialog,
};
pub use snap::SnapTracker;
pub use tray::{
    TrayIcon, TrayMenuState, CMD_CAPTURE, CMD_DISABLE_UPDATE_NOTIFY, CMD_EXIT, CMD_HISTORY,
    CMD_IGNORE_UPDATE, CMD_PIN_CLIPBOARD, CMD_RECENT_COLOR_BASE, CMD_RESTART_AS_ADMIN,
    CMD_RESTORE_PIN, CMD_SCREEN_DRAW, CMD_SETTINGS, CMD_TOGGLE_PINS, CMD_UNTHRU_PINS, CMD_UPDATE,
    WM_TRAY_ICON,
};
pub use user_settings::{apply_auto_start, read_custom_data_dir, write_custom_data_dir};
pub use window::enumerate_visible_windows;
