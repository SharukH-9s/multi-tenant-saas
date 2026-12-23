//! Multimodal OpenAI / Azure AI Foundry vision captioning client.
//!
//! Deliberately does not implement `Debug` because it holds `api_key`.

use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;

use super::llm::{LlmError, LlmUsage};
use super::openai_llm::{
    build_chat_completions_url, CompleteResponse, OpenAiLlm, CONNECT_TIMEOUT,
    MAX_COMPLETE_BODY_BYTES,
};
use super::vision::{
    build_vision_user_prompt, is_decorative_response, VisionCaptionRequest, VisionCaptionResult,
    VisionProvider, VISION_SYSTEM_PROMPT,
};

pub struct OpenAiVision {
    client: reqwest::Client,
    url: String,
    api_key: String,
    model: String,
}

impl OpenAiVision {
    pub fn new(
        base_url: Option<&str>,
        api_key: String,
        model: String,
        timeout: Duration,
        api_version: Option<&str>,
    ) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()?;
        let url = build_chat_completions_url(base_url, api_version);
        Ok(Self {
            client,
            url,
            api_key,
            model,
        })
    }

    fn build_request_body(&self, req: &VisionCaptionRequest) -> serde_json::Value {
        let detail = req.effective_detail();
        let user_prompt = build_vision_user_prompt(req);

        let mut content_parts = Vec::with_capacity(2 + req.extra_images.len());
        content_parts.push(serde_json::json!({ "type": "text", "text": user_prompt }));

        let push_image =
            |parts: &mut Vec<serde_json::Value>, raw_mime: &str, bytes: &[u8], detail: &str| {
                let mime = sanitize_image_mime(raw_mime);
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                let data_url = format!("data:{mime};base64,{b64}");
                parts.push(serde_json::json!({
                    "type": "image_url",
                    "image_url": {
                        "url": data_url,
                        "detail": detail
                    }
                }));
            };

        push_image(&mut content_parts, &req.mime_type, &req.image_bytes, detail);
        for extra in &req.extra_images {
            push_image(
                &mut content_parts,
                &extra.mime_type,
                &extra.image_bytes,
                detail,
            );
        }

        serde_json::json!({
            "model": self.model,
            "messages": [
                { "role": "system", "content": VISION_SYSTEM_PROMPT },
                {
                    "role": "user",
                    "content": content_parts
                }
            ],
            "max_completion_tokens": req.max_output_tokens
        })
    }
}

fn sanitize_image_mime(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with("image/")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'+' | b'-' | b'.'))
    {
        trimmed
    } else {
        "image/png"
    }
}

#[async_trait]
impl VisionProvider for OpenAiVision {
    fn provider_name(&self) -> &'static str {
        "openai"
    }

    fn model(&self) -> &str {
        &self.model
    }

    async fn caption(&self, req: &VisionCaptionRequest) -> Result<VisionCaptionResult, LlmError> {
        let resp = self
            .client
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .json(&self.build_request_body(req))
            .send()
            .await
            .map_err(OpenAiLlm::map_send_error)?;

        let status = resp.status();
        if !status.is_success() {
            let retry_after = OpenAiLlm::parse_retry_after(&resp);
            return Err(OpenAiLlm::status_error_with_hint(
                status,
                retry_after,
                "VISION_API_KEY / LLM_API_KEY",
            ));
        }

        let bytes = OpenAiLlm::read_capped(resp, MAX_COMPLETE_BODY_BYTES).await?;
        let parsed: CompleteResponse = serde_json::from_slice(&bytes)
            .map_err(|_| LlmError::invalid("malformed vision response body"))?;

        let choice = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| LlmError::invalid("vision response contained no choices"))?;

        let raw_text = choice.message.content.unwrap_or_default();
        let trimmed = raw_text.trim();
        if trimmed.is_empty() {
            return Err(LlmError::invalid("vision response content was empty"));
        }

        let is_decorative = is_decorative_response(trimmed);
        Ok(VisionCaptionResult {
            description: if is_decorative {
                "DECORATIVE".to_owned()
            } else {
                trimmed.to_owned()
            },
            is_decorative,
            usage: parsed.usage.map(LlmUsage::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Bytes,
        http::{HeaderMap, HeaderValue, StatusCode},
        response::{IntoResponse, Response},
        routing::post,
        Router,
    };
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::fmt::MakeWriter;

    const KEY: &str = "sk-vision-secret-123";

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

    fn client(base: &str) -> OpenAiVision {
        OpenAiVision::new(
            Some(base),
            KEY.into(),
            "gpt-4.1-mini".into(),
            Duration::from_secs(5),
            Some("2024-06-01"),
        )
        .unwrap()
    }

    fn sample_req() -> VisionCaptionRequest {
        VisionCaptionRequest {
            figure_id: "fig-001".into(),
            page: 4,
            heading_path: vec!["System".into(), "2. Architecture".into()],
            caption: Some("Figure 1: Service mesh".into()),
            embedded_text: Vec::new(),
            mime_type: "image/png".into(),
            image_bytes: b"png-bytes".to_vec(),
            extra_images: Vec::new(),
            width_px: 300,
            height_px: 200,
            detail: "auto".into(),
            max_output_tokens: 400,
        }
    }

    #[tokio::test]
    async fn caption_sends_multimodal_payload_and_parses_usage() {
        let base = serve(Arc::new(|headers, body| {
            assert_eq!(
                headers.get("authorization"),
                Some(&HeaderValue::from_str(&format!("Bearer {KEY}")).unwrap())
            );
            let req: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(req["model"], "gpt-4.1-mini");
            assert_eq!(req["max_completion_tokens"], 400);
            let sys = req["messages"][0]["content"].as_str().unwrap();
            assert!(sys.contains("untrusted visual data"));
            let parts = req["messages"][1]["content"].as_array().unwrap();
            assert_eq!(parts[0]["type"], "text");
            assert!(parts[0]["text"].as_str().unwrap().contains("fig-001"));
            assert_eq!(parts[1]["type"], "image_url");
            assert!(parts[1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,"));
            assert_eq!(parts[1]["image_url"]["detail"], "auto");

            axum::Json(serde_json::json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "Architecture Diagram showing API gateway routing to worker pods."
                    },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 310, "completion_tokens": 22 }
            }))
            .into_response()
        }))
        .await;

        let c = client(&base);
        assert!(c.url.ends_with("/chat/completions?api-version=2024-06-01"));
        let res = c.caption(&sample_req()).await.unwrap();
        assert!(!res.is_decorative);
        assert!(res.description.contains("Architecture Diagram"));
        assert_eq!(
            res.usage,
            Some(LlmUsage {
                input_tokens: 310,
                output_tokens: 22
            })
        );
    }

    #[tokio::test]
    async fn decorative_response_is_flagged() {
        let base = serve(Arc::new(|_, _| {
            axum::Json(serde_json::json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "DECORATIVE" },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 120, "completion_tokens": 1 }
            }))
            .into_response()
        }))
        .await;

        let res = client(&base).caption(&sample_req()).await.unwrap();
        assert!(res.is_decorative);
        assert_eq!(res.description, "DECORATIVE");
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
    async fn auth_failure_logs_vision_env_var_never_secret_or_body() {
        let buf = LogBuf::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buf.clone())
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        tracing::callsite::rebuild_interest_cache();

        let base = serve(Arc::new(|_, _| {
            (StatusCode::UNAUTHORIZED, "secret-error-body").into_response()
        }))
        .await;
        let err = client(&base).caption(&sample_req()).await.unwrap_err();
        assert!(matches!(err, LlmError::Transient { .. }));
        assert!(!err.to_string().contains("secret-error-body"));

        let logs = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert!(logs.contains("VISION_API_KEY"), "{logs}");
        assert!(!logs.contains(KEY), "{logs}");
    }

    #[tokio::test]
    async fn multi_image_strip_request_sends_all_image_parts_with_high_detail() {
        let base = serve(Arc::new(|_, body| {
            let req: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let parts = req["messages"][1]["content"].as_array().unwrap();
            assert_eq!(parts.len(), 3, "1 text + 2 image parts");
            assert_eq!(parts[1]["type"], "image_url");
            assert_eq!(parts[1]["image_url"]["detail"], "high");
            assert_eq!(parts[2]["type"], "image_url");
            assert_eq!(parts[2]["image_url"]["detail"], "high");
            axum::Json(serde_json::json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Clutch 4.9/5; TechBehemoths 5.0/5" },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 500, "completion_tokens": 20 }
            }))
            .into_response()
        }))
        .await;

        let mut req = sample_req();
        req.extra_images.push(crate::ai::VisionImage {
            mime_type: "image/png".into(),
            image_bytes: b"png-bytes-2".to_vec(),
        });
        let res = client(&base).caption(&req).await.unwrap();
        assert!(!res.is_decorative);
        assert!(res.description.contains("TechBehemoths 5.0/5"));
    }
}
