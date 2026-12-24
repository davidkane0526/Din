//! WinHTTP 实现，自动沿用系统代理。

use std::ffi::c_void;

use din_core::{trf, HttpClient, HttpError, HttpRequest, HttpResponse};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

use super::parse_url;

pub(super) struct WinHttp;

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, call: &'static str) -> Result<Self, HttpError> {
        if raw.is_null() {
            return Err(HttpError::Setup(call));
        }
        Ok(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

impl HttpClient for WinHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        let (https, host, port, path) = parse_url(request.url)?;
        unsafe {
            let session = Handle::new(
                WinHttpOpen(
                    w!("Din/1.0"),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                ),
                "WinHttpOpen",
            )?;
            if let Some(t) = request.timeouts {
                let _ = WinHttpSetTimeouts(session.0, t.resolve, t.connect, t.send, t.receive);
            }
            let connect = Handle::new(
                WinHttpConnect(session.0, &HSTRING::from(host), port, 0),
                "WinHttpConnect",
            )?;
            let verb = if request.body.is_some() {
                w!("POST")
            } else {
                w!("GET")
            };
            let flags = if https {
                WINHTTP_FLAG_SECURE
            } else {
                Default::default()
            };
            let req = Handle::new(
                WinHttpOpenRequest(
                    connect.0,
                    verb,
                    &HSTRING::from(path),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    flags,
                ),
                "WinHttpOpenRequest",
            )?;

            if !request.headers.is_empty() {
                let mut text = String::new();
                for (name, value) in &request.headers {
                    text.push_str(name);
                    text.push_str(": ");
                    text.push_str(value);
                    text.push_str("\r\n");
                }
                let text = HSTRING::from(text);
                let _ = WinHttpAddRequestHeaders(req.0, text.as_wide(), WINHTTP_ADDREQ_FLAG_ADD);
            }

            let len = request.body.map_or(0, |b| b.len() as u32);
            let body = request.body.map(|b| b.as_ptr().cast());
            if WinHttpSendRequest(req.0, None, body, len, len, 0).is_err()
                || WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err()
            {
                let code = GetLastError().0;
                return Err(HttpError::Network(trf!(
                    "WinHTTP 错误码 {code}",
                    "WinHTTP error {code}"
                )));
            }

            let mut status = 0u32;
            let mut status_size = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut status_size,
                std::ptr::null_mut(),
            );
            Ok(HttpResponse {
                status,
                body: String::from_utf8_lossy(&read_body(&req)).into_owned(),
            })
        }
    }
}

/// 读到出错或结束为止；中途断开时返回已收到的部分，由调用方按内容判断。
unsafe fn read_body(req: &Handle) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut avail = 0u32;
        if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() || avail == 0 {
            break;
        }
        let mut chunk = vec![0u8; avail as usize];
        let mut read = 0u32;
        if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), avail, &mut read).is_err() || read == 0
        {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    out
}
