use std::path::{Path, PathBuf};

use din_ui_core::host::HostSystem;

/// 用 Win32 与注册表回答界面核心的系统查询。
pub struct WindowsHost;

impl HostSystem for WindowsHost {
    fn is_dark_mode(&self) -> bool {
        din_platform::is_system_dark_mode()
    }

    fn ui_is_chinese(&self) -> bool {
        din_platform::system_ui_is_chinese()
    }

    fn local_datetime_stamp(&self) -> String {
        din_platform::local_datetime_stamp()
    }

    fn custom_data_dir(&self) -> Option<PathBuf> {
        din_platform::read_custom_data_dir()
    }

    fn set_custom_data_dir(&self, dir: Option<&Path>) -> std::io::Result<()> {
        din_platform::write_custom_data_dir(dir)
    }
}
