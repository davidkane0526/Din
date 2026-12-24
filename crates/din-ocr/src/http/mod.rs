//! 网络请求：地址解析，以及取得本平台的 [`HttpClient`]。

#[cfg(windows)]
mod winhttp;

use din_core::{tr, HttpClient, HttpError};

/// 本平台自带网络栈的实现。
#[cfg(windows)]
pub(crate) fn system_client() -> &'static dyn HttpClient {
    &winhttp::WinHttp
}

/// 其他平台还没有实现；引擎可以用 `with_http` 换成自己的。
#[cfg(not(windows))]
pub(crate) fn system_client() -> &'static dyn HttpClient {
    struct Missing;
    impl HttpClient for Missing {
        fn send(&self, _: &din_core::HttpRequest) -> Result<din_core::HttpResponse, HttpError> {
            Err(HttpError::Setup("HTTP"))
        }
    }
    &Missing
}

pub(crate) fn is_local_endpoint(url: &str) -> bool {
    let Ok((_, host, _, _)) = parse_url(url.trim()) else {
        return false;
    };
    let h = host.trim_matches(['[', ']']).to_ascii_lowercase();
    h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "0.0.0.0"
}

/// 拆成（是否 https，主机，端口，含查询串的路径）。
pub(crate) fn parse_url(url: &str) -> Result<(bool, String, u16, String), HttpError> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(HttpError::InvalidUrl(
            tr!(
                "Endpoint 必须以 http:// 或 https:// 开头",
                "The endpoint must start with http:// or https://"
            )
            .into(),
        ));
    };
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if host_port.starts_with('[') {
        if let Some(end_bracket) = host_port.find(']') {
            let h = &host_port[..=end_bracket];
            let rem = &host_port[end_bracket + 1..];
            if let Some(p) = rem.strip_prefix(':') {
                (
                    h.to_string(),
                    p.parse::<u16>().map_err(|_| {
                        HttpError::InvalidUrl(tr!("无效端口号", "Invalid port number").into())
                    })?,
                )
            } else {
                (h.to_string(), if https { 443 } else { 80 })
            }
        } else {
            return Err(HttpError::InvalidUrl(
                tr!("无效的 IPv6 主机地址", "Invalid IPv6 host address").into(),
            ));
        }
    } else {
        match host_port.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>().map_err(|_| {
                    HttpError::InvalidUrl(tr!("无效端口号", "Invalid port number").into())
                })?,
            ),
            None => (host_port.to_string(), if https { 443 } else { 80 }),
        }
    };
    if host.is_empty() {
        return Err(HttpError::InvalidUrl(
            tr!("Endpoint 缺少主机名", "The endpoint has no host name").into(),
        ));
    }
    Ok((https, host, port, path.to_string()))
}
