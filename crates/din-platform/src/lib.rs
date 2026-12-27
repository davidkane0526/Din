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
    handle_clipboard_message, read_clipboard_content, set_clipboard_owner,
    write_bitmap_with_lazy_png, write_image_to_clipboard, write_text_to_clipboard, ClipboardBitmap,
    ClipboardContent,
};
pub use dpi::enable_per_monitor_v2;
pub use elevation::{
    has_elevated_handoff_arg, is_elevated, relaunch_as_admin, run_as_admin_and_wait,
    should_request_admin_on_startup, ELEVATED_HANDOFF_ARG,
};
pub use error::PlatformError;
pub use exit::exit_now;
pub use hotkey::{hotkey_action, WindowHotkeys};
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
    local_datetime_stamp, local_time, pick_file_dialog, pick_folder_dialog, save_file_dialog,
    save_png_with_dialog,
};
pub use snap::{snap_reports, SnapTracker};
pub use tray::{taskbar_created_message, tray_retry_delay_ms, TrayIcon, WM_TRAY_ICON};
pub use user_settings::{apply_auto_start, read_custom_data_dir, write_custom_data_dir};
pub use window::enumerate_visible_windows;
