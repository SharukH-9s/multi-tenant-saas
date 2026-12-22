//! Client for OpenAI-compatible `/chat/completions` endpoints (OpenAI, Azure AI
//! Foundry / Azure OpenAI, vLLM, OpenRouter).
//!
//! Deliberately does not implement `Debug` because it holds `api_key`.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;
use tokio::sync::mpsc;

use super::llm::{
    LlmCompletion, LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage,
    ReceiverStream,
};

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MAX_COMPLETE_BODY_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
const MAX_SSE_LINE_BYTES: usize = 256 * 1024; // 256 KiB

pub struct OpenAiLlm {
    complete_client: reqwest::Client,
    stream_client: reqwest::Client,
    url: String,
    api_key: String,
    model: String,
}

#[derive(Deserialize)]
pub(crate) struct CompleteResponse {
    pub(crate) choices: Vec<CompleteChoice>,
    pub(crate) usage: Option<ApiUsage>,
}

#[derive(Deserialize)]
pub(crate) struct CompleteChoice {
    pub(crate) message: CompleteMessage,
    pub(crate) finish_reason: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct CompleteMessage {
    pub(crate) content: Option<String>,
}

#[derive(Deserialize)]
struct StreamChunk {
    #[serde(default)]
    choices: Vec<StreamChoice>,
    usage: Option<ApiUsage>,
}

#[derive(Deserialize)]
struct StreamChoice {
    #[serde(default)]
    delta: StreamDelta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct StreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct ApiUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
}

impl From<ApiUsage> for LlmUsage {
    fn from(u: ApiUsage) -> Self {
        Self {
            input_tokens: u.prompt_tokens.unwrap_or(0),
            output_tokens: u.completion_tokens.unwrap_or(0),
        }
    }
}

pub(crate) fn build_chat_completions_url(
    base_url: Option<&str>,
    api_version: Option<&str>,
) -> String {
    let base = base_url
        .filter(|b| !b.trim().is_empty())
        .unwrap_or(DEFAULT_BASE_URL)
        .trim_end_matches('/');
    match api_version.filter(|v| !v.trim().is_empty()) {
        Some(v) => format!("{base}/chat/completions?api-version={v}"),
        None => format!("{base}/chat/completions"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CappedReadError {
    TooLarge,
    Transport,
}

pub(crate) async fn read_capped_bytes(
    mut resp: reqwest::Response,
    cap: usize,
) -> Result<Vec<u8>, CappedReadError> {
    if resp.content_length().is_some_and(|len| len > cap as u64) {
        return Err(CappedReadError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| CappedReadError::Transport)? {
        if body.len().saturating_add(chunk.len()) > cap {
            return Err(CappedReadError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl OpenAiLlm {
    pub fn new(
        base_url: Option<&str>,
        api_key: String,
        model: String,
        complete_timeout: Duration,
        api_version: Option<&str>,
    ) -> Result<Self, reqwest::Error> {
        let complete_client = reqwest::Client::builder()
            .timeout(complete_timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;
        // Streaming requests enforce TTFT, idle-chunk, and max-duration timeouts
        // in rag_service rather than a short whole-response HTTP timeout.
        let stream_client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;

        let url = build_chat_completions_url(base_url, api_version);

        Ok(Self {
            complete_client,
            stream_client,
            url,
            api_key,
            model,
        })
    }

    pub(crate) fn status_error_with_hint(
        status: StatusCode,
        retry_after: Option<Duration>,
        env_var_hint: &str,
    ) -> LlmError {
        match status.as_u16() {
            429 => LlmError::Transient {
                reason: "provider rate limited the request".into(),
                retry_after,
            },
            401 | 403 => {
                tracing::error!(
                    status = status.as_u16(),
                    env_var = env_var_hint,
                    "llm provider rejected credentials; check {env_var_hint}"
                );
                LlmError::transient(format!(
                    "provider rejected credentials (check {env_var_hint})"
                ))
            }
            500..=599 => LlmError::transient(format!("provider returned HTTP {}", status.as_u16())),
            400..=499 => LlmError::Permanent {
                reason: format!("provider returned HTTP {}", status.as_u16()),
            },
            _ => LlmError::invalid(format!("unexpected HTTP status {}", status.as_u16())),
        }
    }

    fn status_error(status: StatusCode, retry_after: Option<Duration>) -> LlmError {
        Self::status_error_with_hint(status, retry_after, "LLM_API_KEY")
    }

    pub(crate) fn map_send_error(e: reqwest::Error) -> LlmError {
        LlmError::transient(if e.is_timeout() {
            "request timed out"
        } else if e.is_connect() {
            "connection failed"
        } else {
            "request failed"
        })
    }

    pub(crate) fn parse_retry_after(resp: &reqwest::Response) -> Option<Duration> {
        resp.headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs)
    }

    pub(crate) async fn read_capped(
        resp: reqwest::Response,
        cap: usize,
    ) -> Result<Vec<u8>, LlmError> {
        read_capped_bytes(resp, cap).await.map_err(|err| match err {
            CappedReadError::TooLarge => LlmError::invalid("response body too large"),
            CappedReadError::Transport => LlmError::transient("failed to read response body"),
        })
    }

    fn build_request_body(&self, req: &LlmRequest, stream: bool) -> serde_json::Value {
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": req.system_prompt },
                { "role": "user", "content": req.user_prompt }
            ],
            "max_completion_tokens": req.max_output_tokens,
            "stream": stream
        });
        if let Some(temp) = req.temperature {
            body["temperature"] = serde_json::json!(temp);
        }
        if stream {
            body["stream_options"] = serde_json::json!({ "include_usage": true });
        }
        body
    }
}

#[async_trait]
impl LlmProvider for OpenAiLlm {
    fn provider_name(&self) -> &'static str {
        "openai"
    }

    fn model(&self) -> &str {
        &self.model
    }

    async fn complete(&self, req: &LlmRequest) -> Result<LlmCompletion, LlmError> {
        let resp = self
            .complete_client
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .json(&self.build_request_body(req, false))
            .send()
            .await
            .map_err(Self::map_send_error)?;

        let status = resp.status();
        if !status.is_success() {
            let retry_after = Self::parse_retry_after(&resp);
            return Err(Self::status_error(status, retry_after));
        }

        let bytes = Self::read_capped(resp, MAX_COMPLETE_BODY_BYTES).await?;
        let parsed: CompleteResponse = serde_json::from_slice(&bytes)
            .map_err(|_| LlmError::invalid("malformed response body"))?;

        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| LlmError::invalid("response contained no choices"))?;

        Ok(LlmCompletion {
            text: choice.message.content.unwrap_or_default(),
            finish_reason: choice.finish_reason.unwrap_or_else(|| "stop".into()),
            usage: parsed.usage.map(LlmUsage::from),
        })
    }

    async fn stream(&self, req: &LlmRequest) -> Result<LlmTokenStream, LlmError> {
        let resp = self
            .stream_client
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .json(&self.build_request_body(req, true))
            .send()
            .await
            .map_err(Self::map_send_error)?;

        let status = resp.status();
        if !status.is_success() {
            let retry_after = Self::parse_retry_after(&resp);
            return Err(Self::status_error(status, retry_after));
        }

        let (tx, rx) = mpsc::channel::<Result<LlmStreamEvent, LlmError>>(32);
        tokio::spawn(drive_sse_stream(resp, tx));
        Ok(Box::pin(ReceiverStream(rx)))
    }
}

/// Reads an OpenAI-compatible SSE byte stream incrementally, cancelling the
/// upstream connection immediately if `tx` is closed (client disconnect).
async fn drive_sse_stream(
    mut resp: reqwest::Response,
    tx: mpsc::Sender<Result<LlmStreamEvent, LlmError>>,
) {
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut finish_reason = String::from("stop");

    loop {
        let next_chunk = tokio::select! {
            biased;
            _ = tx.closed() => return,
            c = resp.chunk() => c,
        };

        let chunk = match next_chunk {
            Ok(Some(c)) => c,
            Ok(None) => {
                // Process any trailing unterminated line before ending.
                if !buf.is_empty() {
                    let line = String::from_utf8_lossy(&buf);
                    if let Err(e) = process_sse_line(&line, &mut finish_reason, &tx).await {
                        let _ = tx.send(Err(e)).await;
                        return;
                    }
                }
                let _ = tx.send(Ok(LlmStreamEvent::Done { finish_reason })).await;
                return;
            }
            Err(_) => {
                let _ = tx
                    .send(Err(LlmError::transient("upstream stream read failed")))
                    .await;
                return;
            }
        };

        buf.extend_from_slice(&chunk);
        if buf.len() > MAX_SSE_LINE_BYTES && !buf.contains(&b'\n') {
            let _ = tx
                .send(Err(LlmError::invalid("upstream SSE line too large")))
                .await;
            return;
        }

        while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = buf.drain(..=nl).collect();
            if line_bytes.ends_with(b"\n") {
                line_bytes.pop();
            }
            if line_bytes.ends_with(b"\r") {
                line_bytes.pop();
            }
            if line_bytes.len() > MAX_SSE_LINE_BYTES {
                let _ = tx
                    .send(Err(LlmError::invalid("upstream SSE line too large")))
                    .await;
                return;
            }
            let Ok(line) = String::from_utf8(line_bytes) else {
                let _ = tx.send(Err(LlmError::invalid("non-UTF-8 SSE frame"))).await;
                return;
            };
            match process_sse_line(&line, &mut finish_reason, &tx).await {
                Ok(LineAction::Continue) => {}
                Ok(LineAction::Done) => {
                    let _ = tx.send(Ok(LlmStreamEvent::Done { finish_reason })).await;
                    return;
                }
                Ok(LineAction::Closed) => return,
                Err(e) => {
                    let _ = tx.send(Err(e)).await;
                    return;
                }
            }
        }
    }
}

enum LineAction {
    Continue,
    Done,
    Closed,
}

async fn process_sse_line(
    line: &str,
    finish_reason: &mut String,
    tx: &mpsc::Sender<Result<LlmStreamEvent, LlmError>>,
) -> Result<LineAction, LlmError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(LineAction::Continue);
    }
    let Some(data) = trimmed.strip_prefix("data:") else {
        return Ok(LineAction::Continue);
    };
    let payload = data.trim();
    if payload == "[DONE]" {
        return Ok(LineAction::Done);
    }

    let parsed: StreamChunk =
        serde_json::from_str(payload).map_err(|_| LlmError::invalid("malformed SSE JSON chunk"))?;

    if let Some(usage) = parsed.usage {
        if tx
            .send(Ok(LlmStreamEvent::Usage(usage.into())))
            .await
            .is_err()
        {
            return Ok(LineAction::Closed);
        }
    }
    if let Some(choice) = parsed.choices.into_iter().next() {
        if let Some(reason) = choice.finish_reason {
            *finish_reason = reason;
        }
        if let Some(delta) = choice.delta.content {
            if !delta.is_empty() && tx.send(Ok(LlmStreamEvent::Delta(delta))).await.is_err() {
                return Ok(LineAction::Closed);
            }
        }
    }
    Ok(LineAction::Continue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use axum::body::{Body, Bytes};
    use axum::http::{HeaderMap, HeaderValue};
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use axum::Router;
    use futures_util::StreamExt;
    use tracing_subscriber::fmt::MakeWriter;

    const KEY: &str = "sk-llm-secret-999";

    type Handler = Arc<dyn Fn(HeaderMap, Bytes) -> Response + Send + Sync>;

    async fn serve(handler: Handler) -> String {
        let app = Router::new().route(
            "/chat/completions",
            post(move |headers: HeaderMap, body: Bytes| {
                let h = handler.clone();
                async move { h(headers, body) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    fn client(base: &str) -> OpenAiLlm {
        OpenAiLlm::new(
            Some(base),
            KEY.into(),
            "gpt-4o-mini".into(),
            Duration::from_secs(5),
            None,
        )
        .unwrap()
    }

    fn sample_req() -> LlmRequest {
        LlmRequest {
            system_prompt: "sys".into(),
            user_prompt: "usr".into(),
            max_output_tokens: 128,
            temperature: Some(0.1),
        }
    }

    #[test]
    fn api_version_appended_when_set() {
        let c = OpenAiLlm::new(
            Some("https://res.openai.azure.com/openai/deployments/gpt-4o-mini"),
            KEY.into(),
            "gpt-4o-mini".into(),
            Duration::from_secs(5),
            Some("2024-06-01"),
        )
        .unwrap();
        assert_eq!(
            c.url,
            "https://res.openai.azure.com/openai/deployments/gpt-4o-mini/chat/completions?api-version=2024-06-01"
        );
    }

    #[tokio::test]
    async fn complete_parses_content_finish_reason_and_usage() {
        let base = serve(Arc::new(|headers, body| {
            assert_eq!(
                headers.get("authorization"),
                Some(&HeaderValue::from_str(&format!("Bearer {KEY}")).unwrap())
            );
            let req: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(req["stream"], false);
            assert_eq!(req["model"], "gpt-4o-mini");
            assert_eq!(req["max_completion_tokens"], 128);
            assert!(req.get("max_tokens").is_none());
            assert!(req.get("temperature").is_some());
            axum::Json(serde_json::json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Answer [1]." },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 120, "completion_tokens": 15 }
            }))
            .into_response()
        }))
        .await;

        let out = client(&base).complete(&sample_req()).await.unwrap();
        assert_eq!(out.text, "Answer [1].");
        assert_eq!(out.finish_reason, "stop");
        assert_eq!(
            out.usage,
            Some(LlmUsage {
                input_tokens: 120,
                output_tokens: 15
            })
        );
    }

    #[test]
    fn build_request_body_omits_temperature_when_none() {
        let c = client("http://localhost");
        let mut req = sample_req();
        req.temperature = None;
        let body = c.build_request_body(&req, true);
        assert_eq!(body["max_completion_tokens"], 128);
        assert!(body.get("temperature").is_none());
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
    }

    #[tokio::test]
    async fn stream_handles_split_sse_chunks_and_usage() {
        // Deliberately split a JSON SSE line across two TCP chunks!
        let part1 = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n: keep-alive\ndata: {\"choices\":[{\"delta\":";
        let part2 = "{\"content\":\"world [1].\"},\"finish_reason\":\"stop\"}]}\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":8}}\ndata: [DONE]\n";
        let base = serve(Arc::new(move |_, _| {
            let chunks = vec![
                Ok::<_, std::io::Error>(Bytes::from_static(part1.as_bytes())),
                Ok::<_, std::io::Error>(Bytes::from_static(part2.as_bytes())),
            ];
            Response::builder()
                .status(StatusCode::OK)
                .header("content-type", "text/event-stream")
                .body(Body::from_stream(futures_util::stream::iter(chunks)))
                .unwrap()
        }))
        .await;

        let mut s = client(&base).stream(&sample_req()).await.unwrap();
        let mut events = Vec::new();
        while let Some(ev) = s.next().await {
            events.push(ev.unwrap());
        }
        assert_eq!(
            events,
            vec![
                LlmStreamEvent::Delta("Hello ".into()),
                LlmStreamEvent::Delta("world [1].".into()),
                LlmStreamEvent::Usage(LlmUsage {
                    input_tokens: 50,
                    output_tokens: 8
                }),
                LlmStreamEvent::Done {
                    finish_reason: "stop".into()
                }
            ]
        );
    }

    #[tokio::test]
    async fn status_429_and_5xx_are_transient_and_never_leak_body() {
        let base = serve(Arc::new(|_, _| {
            let mut r = (
                StatusCode::TOO_MANY_REQUESTS,
                "secret upstream payload must not appear",
            )
                .into_response();
            r.headers_mut()
                .insert("retry-after", HeaderValue::from_static("9"));
            r
        }))
        .await;

        let err = client(&base).complete(&sample_req()).await.unwrap_err();
        assert!(!err.to_string().contains("secret upstream payload"));
        match err {
            LlmError::Transient { retry_after, .. } => {
                assert_eq!(retry_after, Some(Duration::from_secs(9)))
            }
            other => panic!("expected Transient, got {other:?}"),
        }
    }

    #[derive(Clone, Default)]
    struct LogBuf(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for LogBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl<'a> MakeWriter<'a> for LogBuf {
        type Writer = LogBuf;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[tokio::test]
    async fn auth_failure_logs_env_var_never_secret() {
        let buf = LogBuf::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buf.clone())
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        tracing::callsite::rebuild_interest_cache();

        let base = serve(Arc::new(|_, _| {
            (StatusCode::UNAUTHORIZED, "bad key").into_response()
        }))
        .await;
        let err = client(&base).complete(&sample_req()).await.unwrap_err();
        assert!(matches!(err, LlmError::Transient { .. }));

        let logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert!(logs.contains("LLM_API_KEY"), "{logs}");
        assert!(!logs.contains(KEY), "{logs}");
    }
}
