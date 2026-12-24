//! 校验、替换与清理程序文件。

use super::http::{download_to_file, https_get_url};
use super::AFTER_UPDATE_ARG;
use crate::sha256::parse_sha256_text;
use din_core::{tr, trf};
use din_ui_core::settings::DownloadProgress;
use din_ui_core::update::{asset_url, is_safe_tag, ASSET_NAME, CHECKSUM_ASSET_NAME};
use std::fs::{self};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

pub static INSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// 一键热更新：下载 → SHA-256 校验 → 原子替换 → 重启
// ---------------------------------------------------------------------------

/// 下载并校验指定版本，启动替换脚本。调用方需尽快退出当前进程，
/// 脚本等待单实例句柄释放后替换文件并重启。
pub fn download_and_install(
    tag: &str,
    progress: &mut dyn FnMut(DownloadProgress),
) -> Result<(), String> {
    if !is_safe_tag(tag) {
        return Err(tr!("版本标签格式非法", "Invalid version tag").into());
    }
    if INSTALL_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        return Err(tr!("已有更新任务正在进行", "An update is already in progress").into());
    }
    let result = download_and_install_inner(tag, progress);
    if result.is_err() {
        INSTALL_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
    result
}

pub fn download_and_install_inner(
    tag: &str,
    progress: &mut dyn FnMut(DownloadProgress),
) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| {
        trf!(
            "无法定位当前程序路径 ({e})",
            "Couldn't find the program's path ({e})"
        )
    })?;
    let staged = sibling_path(&exe, "new")?;

    if let Err(err) = download_verified(tag, &staged, progress) {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }

    install_staged(&exe, &staged)
}

/// 从 GitHub Releases 下载安装包到 `dest`，并以发布方提供的 `.sha256` 校验完整性。
pub fn download_verified(
    tag: &str,
    dest: &Path,
    progress: &mut dyn FnMut(DownloadProgress),
) -> Result<(), String> {
    // 1. 先取校验文件（体积极小），缺失则拒绝更新，杜绝未校验的二进制落盘替换
    let sum_url = asset_url(tag, CHECKSUM_ASSET_NAME);
    let expected = {
        let resp = https_get_url(&sum_url, 10_000)?;
        match resp.status {
            200 => parse_sha256_text(&resp.body).ok_or(tr!(
                "校验文件格式异常",
                "The checksum file has an unexpected format"
            ))?,
            404 => {
                return Err(tr!(
                    "该版本未提供 SHA-256 校验文件",
                    "This version has no SHA-256 checksum file"
                )
                .into())
            }
            code => {
                return Err(trf!(
                    "获取校验文件失败 HTTP {code}",
                    "Couldn't get the checksum file: HTTP {code}"
                ))
            }
        }
    };

    // 2. 流式下载并边下边算 SHA-256
    let exe_url = asset_url(tag, ASSET_NAME);
    let actual = download_to_file(&exe_url, dest, progress)?;

    // 3. 摘要比对（防运营商劫持、CDN 脏缓存、断流残包）
    if actual != expected {
        return Err(tr!(
            "SHA-256 校验失败，安装包可能被篡改或下载不完整",
            "SHA-256 check failed. The download may be incomplete or altered."
        )
        .into());
    }
    Ok(())
}

pub fn sibling_path(exe: &Path, tag: &str) -> Result<PathBuf, String> {
    let dir = exe.parent().ok_or(tr!(
        "无法定位程序所在目录",
        "Couldn't find the program's folder"
    ))?;
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "din".into());
    Ok(dir.join(format!("{stem}.{tag}.exe")))
}

/// 通过同目录短脚本等待旧进程退出，再替换可执行文件并启动新版本。
pub fn install_staged(exe: &Path, staged: &Path) -> Result<(), String> {
    let mut old = sibling_path(exe, "old")?;
    if old.exists() && fs::remove_file(&old).is_err() {
        old = sibling_path(exe, &format!("old-{}", std::process::id()))?;
    }

    let script = exe.with_extension("update.ps1");
    let script_text = format!(
        r#"$ErrorActionPreference = 'Stop'
$exe = '{}'
$staged = '{}'
$old = '{}'
$parentProcess = Get-Process -Id {} -ErrorAction SilentlyContinue
if ($parentProcess -and -not $parentProcess.WaitForExit(30000)) {{ throw 'Din did not exit in time' }}
$backedUp = $false
try {{
  if (Test-Path -LiteralPath $exe) {{ Move-Item -LiteralPath $exe -Destination $old -Force; $backedUp = $true }}
  Move-Item -LiteralPath $staged -Destination $exe -Force
  Start-Process -FilePath $exe -ArgumentList '{}' -WorkingDirectory (Split-Path -Parent $exe) -WindowStyle Hidden
  Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
}} catch {{
  if ($backedUp) {{
    Remove-Item -LiteralPath $exe -Force -ErrorAction SilentlyContinue
    Move-Item -LiteralPath $old -Destination $exe -Force
    Start-Process -FilePath $exe -WorkingDirectory (Split-Path -Parent $exe) -WindowStyle Hidden
  }}
  throw
}} finally {{ Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue }}
"#,
        exe.to_string_lossy().replace('\'', "''"),
        staged.to_string_lossy().replace('\'', "''"),
        old.to_string_lossy().replace('\'', "''"),
        std::process::id(),
        AFTER_UPDATE_ARG
    );
    fs::write(&script, format!("\u{feff}{script_text}")).map_err(|e| {
        trf!(
            "无法创建更新脚本 ({e})",
            "Couldn't create the update script ({e})"
        )
    })?;
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script);
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000).spawn().map_err(|e| {
        let _ = fs::remove_file(&script);
        trf!(
            "无法启动更新替换程序 ({e})",
            "Couldn't start the updater ({e})"
        )
    })?;
    Ok(())
}

/// 启动时清理上次热更新残留的 `.old.exe`（文件可能仍被占用，后台短暂重试）。
pub fn cleanup_stale_update_files() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent().map(Path::to_path_buf) else {
        return;
    };
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "din".into());

    std::thread::spawn(move || {
        let old_prefix = format!("{stem}.old");
        for _ in 0..20 {
            let Ok(entries) = fs::read_dir(&dir) else {
                return;
            };
            let mut pending = false;
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let stale = name == format!("{old_prefix}.exe")
                    || (name
                        .strip_prefix(&format!("{old_prefix}-"))
                        .and_then(|s| s.strip_suffix(".exe"))
                        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())));
                if stale && fs::remove_file(entry.path()).is_err() {
                    pending = true;
                }
            }
            if !pending {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}
