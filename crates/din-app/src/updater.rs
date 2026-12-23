//! 在线更新：GitHub 版本检测 + 应用内一键热更新（下载 → SHA-256 校验 → 原子替换 → 自动重启）。

use din_core::{tr, trf};
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};

use crate::sha256::{parse_sha256_text, Sha256};

pub use din_ui_core::settings::{DownloadProgress, CURRENT_VERSION};
use din_ui_core::update::{
    asset_url, extract_json_string, extract_tag_from_redirect_location, is_newer_version,
    is_safe_tag, location_points_to_releases_list, parse_https_url, release_page_url, ASSET_NAME,
    CHECKSUM_ASSET_NAME, GITHUB_HOST, GITHUB_REPO,
};
pub use din_ui_core::update::{
    cached_available_update, set_cached_available_update, sync_cached_from_check_result,
    UpdateCheckResult,
};

/// 热更新后新进程的启动参数：等待旧进程释放单实例锁后再接管。
pub const AFTER_UPDATE_ARG: &str = "--after-update";

const GITHUB_API_HOST: &str = "api.github.com";
const MIN_EXE_SIZE: u64 = 64 * 1024;
const MAX_EXE_SIZE: u64 = 256 * 1024 * 1024;

static INSTALL_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
enum ProbeOutcome {
    Found { tag: String, url: String },
    NoRelease,
    Unavailable(String),
}

struct HttpResponse {
    status: u32,
    location: Option<String>,
    body: String,
}

// ---------------------------------------------------------------------------
// 版本检测
// ---------------------------------------------------------------------------

/// 检查 GitHub 上的最新版本。
pub fn check_latest_release() -> UpdateCheckResult {
    let current = CURRENT_VERSION.to_string();
    match probe_github_latest() {
        ProbeOutcome::Found { tag, url } if is_newer_version(CURRENT_VERSION, &tag) => {
            UpdateCheckResult::UpdateAvailable {
                current,
                latest: tag,
                url,
            }
        }
        ProbeOutcome::Found { .. } => UpdateCheckResult::UpToDate { current },
        ProbeOutcome::NoRelease => UpdateCheckResult::NoReleasePublished { current },
        ProbeOutcome::Unavailable(err) => UpdateCheckResult::Failed(err),
    }
}

fn probe_github_latest() -> ProbeOutcome {
    // 1. 网页 302 重定向（无匿名 60 次/小时 API 限流）
    let redirect_path = format!("/{GITHUB_REPO}/releases/latest");
    match https_get(GITHUB_HOST, 443, &redirect_path, None, false, 7_000) {
        Ok(resp) if is_redirect_status(resp.status) => {
            if let Some(loc) = resp.location.as_deref() {
                if let Some(tag) = extract_tag_from_redirect_location(loc) {
                    if is_safe_tag(&tag) {
                        let url = release_page_url(&tag);
                        return ProbeOutcome::Found { tag, url };
                    }
                }
                if location_points_to_releases_list(loc) {
                    return ProbeOutcome::NoRelease;
                }
            }
        }
        Ok(resp) if resp.status == 404 => return ProbeOutcome::NoRelease,
        Ok(_) | Err(_) => {}
    }

    // 2. REST API 兜底
    let api_path = format!("/repos/{GITHUB_REPO}/releases/latest");
    match https_get(
        GITHUB_API_HOST,
        443,
        &api_path,
        Some("Accept: application/vnd.github+json\r\n"),
        true,
        7_000,
    ) {
        Ok(resp) if resp.status == 200 => match extract_json_string(&resp.body, "tag_name") {
            Some(tag) if is_safe_tag(&tag) => {
                let url = release_page_url(&tag);
                ProbeOutcome::Found { tag, url }
            }
            _ => ProbeOutcome::Unavailable(
                tr!("GitHub 响应格式异常", "Unexpected response from GitHub").to_string(),
            ),
        },
        Ok(resp) if resp.status == 404 => ProbeOutcome::NoRelease,
        Ok(resp) if resp.status == 403 => ProbeOutcome::Unavailable(
            tr!(
                "GitHub API 匿名限流 (HTTP 403)",
                "GitHub API rate limit reached (HTTP 403)"
            )
            .to_string(),
        ),
        Ok(resp) => ProbeOutcome::Unavailable(trf!(
            "GitHub 返回 HTTP {}",
            "GitHub returned HTTP {}",
            resp.status
        )),
        Err(err) => ProbeOutcome::Unavailable(trf!(
            "GitHub 连接失败 ({err})",
            "Couldn't connect to GitHub ({err})"
        )),
    }
}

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

fn download_and_install_inner(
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
fn download_verified(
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

fn sibling_path(exe: &Path, tag: &str) -> Result<PathBuf, String> {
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
fn install_staged(exe: &Path, staged: &Path) -> Result<(), String> {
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

// ---------------------------------------------------------------------------
// WinHTTP 底层封装
// ---------------------------------------------------------------------------

fn is_redirect_status(status: u32) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// 已收到响应头的请求。字段按 请求 → 连接 → 会话 顺序声明，保证按此顺序释放。
struct OpenedRequest {
    req: WinHttpHandle,
    _conn: WinHttpHandle,
    _session: WinHttpHandle,
    status: u32,
}

fn open_request(
    host: &str,
    port: u16,
    path: &str,
    extra_headers: Option<&str>,
    follow_redirects: bool,
    timeout_ms: i32,
) -> Result<OpenedRequest, String> {
    unsafe {
        let ua = HSTRING::from(format!("Din/{CURRENT_VERSION}"));
        let mut session = WinHttpOpen(
            &ua,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            // Windows 8.1 之前不支持自动代理，回退旧模式
            session = WinHttpOpen(
                &ua,
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
        }
        let session = WinHttpHandle(session);
        if session.0.is_null() {
            return Err(tr!(
                "初始化 WinHTTP 会话失败",
                "Couldn't start a WinHTTP session"
            )
            .into());
        }
        let _ = WinHttpSetTimeouts(
            session.0,
            timeout_ms,
            timeout_ms,
            timeout_ms,
            timeout_ms.saturating_add(2_000),
        );

        let host_w = HSTRING::from(host);
        let conn = WinHttpHandle(WinHttpConnect(session.0, &host_w, port, 0));
        if conn.0.is_null() {
            return Err(trf!("无法连接 {host}", "Couldn't connect to {host}"));
        }

        let verb = HSTRING::from("GET");
        let path_w = HSTRING::from(path);
        let req = WinHttpHandle(WinHttpOpenRequest(
            conn.0,
            &verb,
            &path_w,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(tr!("创建 HTTPS 请求失败", "Couldn't create the HTTPS request").into());
        }

        if !follow_redirects {
            let disable_redirects: u32 = WINHTTP_DISABLE_REDIRECTS;
            let _ = WinHttpSetOption(
                Some(req.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disable_redirects.to_ne_bytes()),
            );
        }

        let headers_w = extra_headers.map(HSTRING::from);
        let sent = WinHttpSendRequest(
            req.0,
            headers_w.as_ref().map(|h| h.as_wide()),
            None,
            0,
            0,
            0,
        );
        if sent.is_err() || WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
            return Err(tr!(
                "请求超时或网络不可达",
                "The request timed out or the network is unreachable"
            )
            .into());
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        );

        Ok(OpenedRequest {
            req,
            _conn: conn,
            _session: session,
            status,
        })
    }
}

fn https_get(
    host: &str,
    port: u16,
    path: &str,
    extra_headers: Option<&str>,
    follow_redirects: bool,
    timeout_ms: i32,
) -> Result<HttpResponse, String> {
    let opened = open_request(
        host,
        port,
        path,
        extra_headers,
        follow_redirects,
        timeout_ms,
    )?;
    let redirected = is_redirect_status(opened.status);
    unsafe {
        let location = if redirected {
            query_header_string(opened.req.0, WINHTTP_QUERY_LOCATION)
        } else {
            None
        };
        let body = if !follow_redirects && redirected {
            String::new()
        } else {
            read_response_body(opened.req.0)
        };
        Ok(HttpResponse {
            status: opened.status,
            location,
            body,
        })
    }
}

fn https_get_url(url: &str, timeout_ms: i32) -> Result<HttpResponse, String> {
    let (host, port, path) =
        parse_https_url(url).ok_or(tr!("非法的下载地址", "Invalid download address"))?;
    https_get(&host, port, &path, None, true, timeout_ms)
}

/// 流式下载到文件并同步计算 SHA-256，返回小写十六进制摘要。
fn download_to_file(
    url: &str,
    dest: &Path,
    progress: &mut dyn FnMut(DownloadProgress),
) -> Result<String, String> {
    let (host, port, path) =
        parse_https_url(url).ok_or(tr!("非法的下载地址", "Invalid download address"))?;
    let opened = open_request(&host, port, &path, None, true, 30_000)?;
    match opened.status {
        200 => {}
        404 => {
            return Err(tr!(
                "该版本未提供 din.exe 安装包",
                "This version has no din.exe download"
            )
            .into())
        }
        code => return Err(trf!("下载失败 HTTP {code}", "Download failed: HTTP {code}")),
    }

    let total = unsafe { query_header_string(opened.req.0, WINHTTP_QUERY_CONTENT_LENGTH) }
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&n| n > 0);
    if let Some(n) = total {
        if n > MAX_EXE_SIZE {
            return Err(tr!("安装包体积异常", "Unexpected download size").into());
        }
    }

    let mut file = File::create(dest).map_err(|e| {
        trf!(
            "无法写入程序目录，可能无写入权限 ({e})",
            "Couldn't write to the program folder. You may not have permission. ({e})"
        )
    })?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    let mut header = [0u8; 2];
    let mut header_len = 0usize;
    let mut buf = vec![0u8; 64 * 1024];

    progress(DownloadProgress { received, total });
    loop {
        let mut avail: u32 = 0;
        unsafe {
            if WinHttpQueryDataAvailable(opened.req.0, &mut avail).is_err() {
                return Err(tr!(
                    "下载中断，请检查网络后重试",
                    "The download was interrupted. Check your network and try again."
                )
                .into());
            }
        }
        if avail == 0 {
            break;
        }
        let want = (avail as usize).min(buf.len());
        let mut read: u32 = 0;
        unsafe {
            if WinHttpReadData(
                opened.req.0,
                buf.as_mut_ptr() as *mut c_void,
                want as u32,
                &mut read,
            )
            .is_err()
            {
                return Err(tr!(
                    "下载中断，请检查网络后重试",
                    "The download was interrupted. Check your network and try again."
                )
                .into());
            }
        }
        if read == 0 {
            break;
        }
        let chunk = &buf[..read as usize];
        let take = (2 - header_len).min(chunk.len());
        header[header_len..header_len + take].copy_from_slice(&chunk[..take]);
        header_len += take;
        hasher.update(chunk);
        file.write_all(chunk)
            .map_err(|e| trf!("写入安装包失败 ({e})", "Couldn't write the download ({e})"))?;
        received += read as u64;
        if received > MAX_EXE_SIZE {
            return Err(tr!("安装包体积异常", "Unexpected download size").into());
        }
        progress(DownloadProgress { received, total });
    }

    file.flush()
        .map_err(|e| trf!("写入安装包失败 ({e})", "Couldn't write the download ({e})"))?;
    file.sync_all()
        .map_err(|e| trf!("保存安装包失败 ({e})", "Couldn't save the download ({e})"))?;
    drop(file);

    if let Some(n) = total {
        if received != n {
            return Err(trf!(
                "下载不完整（{received}/{n} 字节）",
                "Incomplete download ({received}/{n} bytes)"
            ));
        }
    }
    if received < MIN_EXE_SIZE || &header[..header_len] != b"MZ" {
        return Err(tr!(
            "下载内容不是有效的 Windows 程序",
            "The download isn't a valid Windows program"
        )
        .into());
    }
    Ok(hasher.finalize_hex())
}

unsafe fn query_header_string(req: *mut c_void, info_level: u32) -> Option<String> {
    let mut byte_len: u32 = 0;
    let _ = WinHttpQueryHeaders(
        req,
        info_level,
        PCWSTR::null(),
        None,
        &mut byte_len,
        std::ptr::null_mut(),
    );
    if byte_len == 0 || byte_len > 16 * 1024 {
        return None;
    }
    let word_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_len];
    if WinHttpQueryHeaders(
        req,
        info_level,
        PCWSTR::null(),
        Some(buf.as_mut_ptr() as *mut c_void),
        &mut byte_len,
        std::ptr::null_mut(),
    )
    .is_ok()
    {
        let chars = (byte_len as usize) / 2;
        let slice = &buf[..chars.min(buf.len())];
        let trimmed = slice
            .iter()
            .position(|&c| c == 0)
            .map(|end| &slice[..end])
            .unwrap_or(slice);
        let s = String::from_utf16_lossy(trimmed).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

unsafe fn read_response_body(req: *mut c_void) -> String {
    let mut body = Vec::new();
    loop {
        let mut avail: u32 = 0;
        if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 {
            break;
        }
        let mut chunk = vec![0u8; avail as usize];
        let mut read: u32 = 0;
        if WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read).is_err()
            || read == 0
        {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if body.len() > 512 * 1024 {
            break;
        }
    }
    String::from_utf8_lossy(&body).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_paths_follow_exe_name() {
        let exe = Path::new(r"D:\Tools\Din\din.exe");
        assert_eq!(
            sibling_path(exe, "new").unwrap(),
            PathBuf::from(r"D:\Tools\Din\din.new.exe")
        );
        assert_eq!(
            sibling_path(exe, "old").unwrap(),
            PathBuf::from(r"D:\Tools\Din\din.old.exe")
        );
    }
}
