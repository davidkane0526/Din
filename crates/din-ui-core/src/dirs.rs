//! 各平台的默认数据目录与图片目录。没有这些约定的平台（如 Android）由宿主指定数据目录。

use std::path::PathBuf;

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// 应用数据的上级目录。
pub fn data_root() -> Option<PathBuf> {
    if cfg!(windows) {
        env_dir("APPDATA")
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        Some(env_dir("HOME")?.join("Library/Application Support"))
    } else {
        env_dir("XDG_DATA_HOME").or_else(|| Some(env_dir("HOME")?.join(".local/share")))
    }
}

pub fn pictures() -> Option<PathBuf> {
    let home = env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(home.join("Pictures"))
}
