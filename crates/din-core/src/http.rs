//! 网络请求接口。各平台用系统自带的网络栈实现，这样能直接沿用系统代理与证书。

use std::fmt;

/// 各阶段的超时，单位毫秒。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpTimeouts {
    pub resolve: i32,
    pub connect: i32,
    pub send: i32,
    pub receive: i32,
}

#[derive(Debug, Clone)]
pub struct HttpRequest<'a> {
    /// 完整地址，只接受 `http://` 与 `https://`。
    pub url: &'a str,
    pub headers: Vec<(&'a str, String)>,
    /// 有内容时发 POST，否则发 GET。
    pub body: Option<&'a [u8]>,
    /// `None` 使用系统默认值。
    pub timeouts: Option<HttpTimeouts>,
}

impl<'a> HttpRequest<'a> {
    pub fn get(url: &'a str) -> Self {
        Self {
            url,
            headers: Vec::new(),
            body: None,
            timeouts: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u32,
    pub body: String,
}

/// 只说明停在哪一步；给用户看的文字由调用方决定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// 地址不合法，附原因。
    InvalidUrl(String),
    /// 没能建立请求，附失败的系统调用名。
    Setup(&'static str),
    /// 发送或接收失败，附系统错误说明。
    Network(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(reason) | Self::Network(reason) => f.write_str(reason),
            Self::Setup(call) => f.write_str(call),
        }
    }
}

/// 阻塞式网络请求，由后台线程调用。
pub trait HttpClient: Send + Sync {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError>;
}
