//! 免 Key 的在线翻译。

use din_core::{
    tr, HttpClient, HttpRequest, TranslateError, TranslateRequest, Translator, TranslatorKind,
};

use super::auto_target_lang;
use crate::ai::{JsonVal, MiniJson};
use crate::http::system_client;

/// 免 Key 在线翻译实现。
#[derive(Clone, Copy)]
pub struct FreeWebTranslator {
    http: &'static dyn HttpClient,
}

impl FreeWebTranslator {
    pub fn with_http(http: &'static dyn HttpClient) -> Self {
        Self { http }
    }
}

impl Default for FreeWebTranslator {
    fn default() -> Self {
        Self::with_http(system_client())
    }
}

impl Translator for FreeWebTranslator {
    fn kind(&self) -> TranslatorKind {
        TranslatorKind::FreeWeb
    }

    fn name(&self) -> &'static str {
        tr!("在线免 Key 翻译", "Online translation (no key)")
    }

    fn is_available(&self) -> bool {
        true
    }

    fn translate(&self, req: &TranslateRequest) -> Result<String, TranslateError> {
        if req.text.trim().is_empty() {
            return Ok(String::new());
        }
        let target = if req.target_lang.is_empty() || req.target_lang == "auto" {
            auto_target_lang(&req.text)
        } else {
            req.target_lang.as_str()
        };
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl={}&tl={}&dt=t&q={}",
            url_encode(&req.source_lang),
            url_encode(target),
            url_encode(&req.text)
        );
        let response = self.http.send(&HttpRequest::get(&url)).map_err(|_| {
            TranslateError::Failed(
                tr!(
                    "网络请求失败，请检查网络连接或代理设置",
                    "Network request failed. Check your connection or proxy settings."
                )
                .into(),
            )
        })?;
        parse_gtx_response(&response.body).ok_or_else(|| {
            TranslateError::Failed(
                tr!(
                    "解析翻译响应格式失败",
                    "Couldn't read the translation response"
                )
                .into(),
            )
        })
    }
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0F) as usize] as char);
            }
        }
    }
    out
}

pub const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// 从 `[[["译文","原文",...],...],...]` 结构中拼出全部译文分片。
fn parse_gtx_response(json: &str) -> Option<String> {
    let root = MiniJson::new(json).parse_value()?;
    let out: String = root
        .as_array()?
        .first()?
        .as_array()?
        .iter()
        .filter_map(|piece| piece.as_array()?.first().and_then(JsonVal::as_str))
        .collect();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtx_pieces_join_and_skip_transliteration() {
        let json = r#"[[["Hello ","你好",null,3],["\ud83d\ude00 [ok]","x"],[null,null,"ni hao"]],null,"zh-CN"]"#;
        assert_eq!(parse_gtx_response(json).as_deref(), Some("Hello 😀 [ok]"));
        assert_eq!(parse_gtx_response("<html>"), None);
        assert_eq!(parse_gtx_response("[null]"), None);
    }
}
