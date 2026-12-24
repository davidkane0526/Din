//! 更新用的 HTTPS 请求。

use super::{MAX_EXE_SIZE, MIN_EXE_SIZE};
use crate::sha256::Sha256;
use din_core::{tr, trf};
use din_ui_core::settings::{DownloadProgress, CURRENT_VERSION};
use din_ui_core::update::parse_https_url;
use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};

pub struct HttpResponse {
    pub status: u32,
    pub location: Option<String>,
    pub body: String,
}

// ---------------------------------------------------------------------------
// WinHTTP 底层封装
// ---------------------------------------------------------------------------

pub fn is_redirect_status(status: u32) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

pub struct WinHttpHandle(pub *mut c_void);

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
pub struct OpenedRequest {
    pub req: WinHttpHandle,
    pub _conn: WinHttpHandle,
    pub _session: WinHttpHandle,
    pub status: u32,
}

pub fn open_request(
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

pub fn https_get(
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

pub fn https_get_url(url: &str, timeout_ms: i32) -> Result<HttpResponse, String> {
    let (host, port, path) =
        parse_https_url(url).ok_or(tr!("非法的下载地址", "Invalid download address"))?;
    https_get(&host, port, &path, None, true, timeout_ms)
}

/// 流式下载到文件并同步计算 SHA-256，返回小写十六进制摘要。
pub fn download_to_file(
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

pub unsafe fn query_header_string(req: *mut c_void, info_level: u32) -> Option<String> {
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

pub unsafe fn read_response_body(req: *mut c_void) -> String {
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
