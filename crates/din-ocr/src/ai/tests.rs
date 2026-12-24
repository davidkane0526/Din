use std::sync::Mutex;

use din_core::OcrEngine;

use super::*;

#[test]
fn normalizes_protocol_endpoints() {
    assert_eq!(
        normalize_endpoint(AiApiProtocol::OpenAi, "https://example.com/v1"),
        "https://example.com/v1/chat/completions"
    );
    assert_eq!(
        normalize_endpoint(AiApiProtocol::Ollama, "http://127.0.0.1:11434"),
        "http://127.0.0.1:11434/api/chat"
    );
    assert_eq!(
        normalize_endpoint(AiApiProtocol::Anthropic, "https://api.anthropic.com"),
        "https://api.anthropic.com/v1/messages"
    );
}

#[test]
fn parses_openai_ollama_and_anthropic_responses() {
    let openai = r#"{"choices":[{"message":{"reasoning_content":"think","content":"第一行\n\u4e2d\u6587\uD83D\uDE00"}}]}"#;
    assert_eq!(
        parse_ai_response_content(AiApiProtocol::OpenAi, openai).as_deref(),
        Some("第一行\n中文😀")
    );

    let ollama = r#"{"message":{"role":"assistant","content":"Ollama Text"}}"#;
    assert_eq!(
        parse_ai_response_content(AiApiProtocol::Ollama, ollama).as_deref(),
        Some("Ollama Text")
    );

    let anthropic = r#"{"content":[{"type":"text","text":"Claude Text"}]}"#;
    assert_eq!(
        parse_ai_response_content(AiApiProtocol::Anthropic, anthropic).as_deref(),
        Some("Claude Text")
    );
}

#[test]
fn ollama_available_without_api_key() {
    let engine = AiVisionOcrEngine::new(AiVisionOcrConfig {
        protocol: AiApiProtocol::Ollama,
        endpoint: "http://127.0.0.1:11434".into(),
        api_key: String::new(),
        model: "qwen2.5vl".into(),
        ..AiVisionOcrConfig::default()
    });
    assert!(engine.is_available());
}

type Sent = (String, Vec<(String, String)>, Option<Vec<u8>>);

/// 记下请求并返回固定响应。
struct FakeHttp {
    sent: Mutex<Vec<Sent>>,
    reply: Result<HttpResponse, HttpError>,
}

impl FakeHttp {
    fn leak(reply: Result<HttpResponse, HttpError>) -> &'static Self {
        Box::leak(Box::new(Self {
            sent: Mutex::new(Vec::new()),
            reply,
        }))
    }
}

impl HttpClient for FakeHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        self.sent.lock().unwrap().push((
            request.url.to_string(),
            request
                .headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            request.body.map(<[u8]>::to_vec),
        ));
        self.reply.clone()
    }
}

fn engine(protocol: AiApiProtocol, http: &'static FakeHttp) -> AiVisionOcrEngine {
    AiVisionOcrEngine::with_http(
        AiVisionOcrConfig {
            protocol,
            endpoint: "https://example.com/v1".into(),
            api_key: " key ".into(),
            model: "m".into(),
            ..AiVisionOcrConfig::default()
        },
        http,
    )
}

#[test]
fn each_protocol_sends_its_own_auth_headers() {
    let reply = Ok(HttpResponse {
        status: 200,
        body: r#"{"choices":[{"message":{"content":" OK "}}],"content":"OK"}"#.into(),
    });
    let http = FakeHttp::leak(reply);
    for protocol in [AiApiProtocol::OpenAi, AiApiProtocol::Anthropic] {
        assert_eq!(engine(protocol, http).test_connection().unwrap(), "OK");
    }
    let sent = http.sent.lock().unwrap();
    let has = |i: usize, k: &str, v: &str| sent[i].1.iter().any(|h| h.0 == k && h.1 == v);
    assert_eq!(sent[0].0, "https://example.com/v1/chat/completions");
    assert!(has(0, "Authorization", "Bearer key"));
    assert_eq!(sent[1].0, "https://example.com/v1/messages");
    assert!(has(1, "x-api-key", "key") && has(1, "anthropic-version", "2023-06-01"));
    assert!(sent.iter().all(|s| s.2.is_some()));
}

#[test]
fn http_and_network_failures_keep_their_reason() {
    let denied = FakeHttp::leak(Ok(HttpResponse {
        status: 401,
        body: r#"{"error":{"message":"bad key"}}"#.into(),
    }));
    let err = engine(AiApiProtocol::OpenAi, denied).test_connection();
    assert!(err.unwrap_err().to_string().contains("bad key"));

    let offline = FakeHttp::leak(Err(HttpError::Network("code 12007".into())));
    let err = engine(AiApiProtocol::OpenAi, offline).test_connection();
    assert!(err.unwrap_err().to_string().contains("code 12007"));
}
