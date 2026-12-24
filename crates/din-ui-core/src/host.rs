//! 界面核心需要、但只能由各平台回答的少量系统查询。程序启动时注册一次。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub trait HostSystem: Sync {
    fn is_dark_mode(&self) -> bool;
    fn ui_is_chinese(&self) -> bool;
    /// 本地时间，格式为 `YYYY-MM-DD_HH-MM-SS`。
    fn local_datetime_stamp(&self) -> String;
    /// Unix 秒对应的本地时间，格式为 `YYYY-MM-DD HH:MM`；夏令时按那一天的规则算。
    fn local_time(&self, unix_secs: u64) -> String;
    /// 用户指定的数据目录。它必须先于配置文件确定，所以存在系统设置里。
    fn custom_data_dir(&self) -> Option<PathBuf>;
    fn set_custom_data_dir(&self, dir: Option<&Path>) -> std::io::Result<()>;
}

static HOST: OnceLock<&'static dyn HostSystem> = OnceLock::new();

/// 必须早于读取配置和主题；重复调用时以第一次为准。
pub fn install(host: &'static dyn HostSystem) {
    let _ = HOST.set(host);
}

struct Fallback;

/// 没有注册时（单元测试）的取值：浅色、英文、默认数据目录。
impl HostSystem for Fallback {
    fn is_dark_mode(&self) -> bool {
        false
    }

    fn ui_is_chinese(&self) -> bool {
        false
    }

    fn local_datetime_stamp(&self) -> String {
        "1970-01-01_00-00-00".into()
    }

    fn local_time(&self, _unix_secs: u64) -> String {
        "1970-01-01 00:00".into()
    }

    fn custom_data_dir(&self) -> Option<PathBuf> {
        None
    }

    fn set_custom_data_dir(&self, _dir: Option<&Path>) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

pub(crate) fn host() -> &'static dyn HostSystem {
    HOST.get().copied().unwrap_or(&Fallback)
}
