//! 系统查询。真实平台在这里读取系统主题、语言与本地时间。

use std::io;
use std::path::{Path, PathBuf};

use din_ui_core::host::HostSystem;

pub struct DemoHost;

impl HostSystem for DemoHost {
    fn is_dark_mode(&self) -> bool {
        false
    }

    fn ui_is_chinese(&self) -> bool {
        true
    }

    fn local_datetime_stamp(&self) -> String {
        "2026-01-01_12-00-00".into()
    }

    fn local_time(&self, _unix_secs: u64) -> String {
        "2026-01-01 12:00".into()
    }

    fn custom_data_dir(&self) -> Option<PathBuf> {
        Some(std::env::temp_dir().join("din-demo"))
    }

    fn set_custom_data_dir(&self, _: Option<&Path>) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
