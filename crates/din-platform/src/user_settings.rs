//! 存放在注册表里的少量用户设置：自定义数据目录与开机自启。
//!
//! 其余配置都在 `config.toml` 里；数据目录必须先于配置文件确定，开机自启由系统读取，只能放在这里。

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "Din";
const DATA_DIR_REG_SUBKEY: PCWSTR = w!("Software\\Din");
const DATA_DIR_REG_VALUE: PCWSTR = w!("DataDir");

/// 读取用户在设置里指定的数据目录；没有设置过时返回 `None`。
pub fn read_custom_data_dir() -> Option<PathBuf> {
    unsafe {
        let mut bytes: u32 = 0;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            DATA_DIR_REG_SUBKEY,
            DATA_DIR_REG_VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        );
        if status != ERROR_SUCCESS || bytes < 2 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut actual_bytes = (buf.len() * 2) as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            DATA_DIR_REG_SUBKEY,
            DATA_DIR_REG_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut actual_bytes),
        );
        if status != ERROR_SUCCESS {
            return None;
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let val = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
        (!val.is_empty()).then(|| PathBuf::from(val))
    }
}

/// 记住自定义数据目录；`None` 表示恢复默认并删除记录。
pub fn write_custom_data_dir(path: Option<&Path>) -> std::io::Result<()> {
    unsafe {
        match path {
            Some(dir) => {
                let mut hkey = HKEY::default();
                let status = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    DATA_DIR_REG_SUBKEY,
                    0,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                );
                if status != ERROR_SUCCESS {
                    return Err(std::io::Error::other(format!(
                        "RegCreateKeyExW failed: {:?}",
                        status
                    )));
                }
                let wide: Vec<u16> = dir
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
                let set_status = RegSetValueExW(hkey, DATA_DIR_REG_VALUE, 0, REG_SZ, Some(bytes));
                let _ = RegCloseKey(hkey);
                if set_status != ERROR_SUCCESS {
                    return Err(std::io::Error::other(format!(
                        "RegSetValueExW failed: {:?}",
                        set_status
                    )));
                }
            }
            None => {
                let mut hkey = HKEY::default();
                let open_status = RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    DATA_DIR_REG_SUBKEY,
                    0,
                    KEY_SET_VALUE,
                    &mut hkey,
                );
                if open_status == ERROR_FILE_NOT_FOUND || open_status == ERROR_PATH_NOT_FOUND {
                    return Ok(());
                }
                if open_status != ERROR_SUCCESS {
                    return Err(std::io::Error::other(format!(
                        "RegOpenKeyExW failed: {:?}",
                        open_status
                    )));
                }
                let del_status = RegDeleteValueW(hkey, DATA_DIR_REG_VALUE);
                let _ = RegCloseKey(hkey);
                if del_status != ERROR_SUCCESS
                    && del_status != ERROR_FILE_NOT_FOUND
                    && del_status != ERROR_PATH_NOT_FOUND
                {
                    return Err(std::io::Error::other(format!(
                        "RegDeleteValueW failed: {:?}",
                        del_status
                    )));
                }
            }
        }
    }
    Ok(())
}

/// 同步 Windows 当前用户开机自启注册表项。
pub fn apply_auto_start(enabled: bool) -> std::io::Result<()> {
    if enabled {
        let exe = std::env::current_exe()?;
        let exe_str = format!("\"{}\"", exe.display());
        let status = Command::new("reg")
            .args([
                "add",
                RUN_REG_KEY,
                "/v",
                RUN_VALUE_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &exe_str,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other("reg add failed"));
        }
    } else {
        let _ = Command::new("reg")
            .args(["delete", RUN_REG_KEY, "/v", RUN_VALUE_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    Ok(())
}
