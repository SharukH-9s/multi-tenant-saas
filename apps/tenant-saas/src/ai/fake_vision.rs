//! Deterministic offline [`VisionProvider`] test double.
//!
//! Blocked in `APP_ENV=production` by `common_config::AppConfig::validate()`.

use async_trait::async_trait;

use super::llm::{LlmError, LlmUsage};
use super::vision::{
    is_decorative_response, VisionCaptionRequest, VisionCaptionResult, VisionProvider,
};

pub struct FakeVision {
    model: String,
}

impl FakeVision {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
        }
    }
}

#[async_trait]
impl VisionProvider for FakeVision {
    fn provider_name(&self) -> &'static str {
        "fake"
    }

    fn model(&self) -> &str {
        &self.model
    }

    async fn caption(&self, req: &VisionCaptionRequest) -> Result<VisionCaptionResult, LlmError> {
        let section = if req.heading_path.is_empty() {
            "Document body".to_owned()
        } else {
            req.heading_path.join(" > ")
        };
        let description = match req
            .caption
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(cap) => {
                if is_decorative_response(cap) {
                    "DECORATIVE".to_owned()
                } else {
                    format!(
                        "Visual description of {id} on page {page} ({section}): {cap}.",
                        id = req.figure_id,
                        page = req.page
                    )
                }
            }
            None => format!(
                "Visual description of {id} on page {page} ({section}).",
                id = req.figure_id,
                page = req.page
            ),
        };
        let is_decorative = is_decorative_response(&description);
        let total_bytes = req.image_bytes.len()
            + req
                .extra_images
                .iter()
                .map(|i| i.image_bytes.len())
                .sum::<usize>();
        let input_tokens = (total_bytes / 32).max(40) as u64;
        let output_tokens = description.split_whitespace().count().max(1) as u64;
        Ok(VisionCaptionResult {
            description,
            is_decorative,
            usage: Some(LlmUsage {
                input_tokens,
                output_tokens,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fake_vision_generates_deterministic_description_and_usage() {
        let v = FakeVision::new("gpt-4.1-mini");
        let req = VisionCaptionRequest {
            figure_id: "fig-002".into(),
            page: 7,
            heading_path: vec!["Spec".into(), "3. Metrics".into()],
            caption: Some("P99 Latency Chart".into()),
            embedded_text: Vec::new(),
            mime_type: "image/png".into(),
            image_bytes: vec![0; 640],
            extra_images: Vec::new(),
            width_px: 300,
            height_px: 200,
            detail: "auto".into(),
            max_output_tokens: 400,
        };
        let res = v.caption(&req).await.unwrap();
        assert!(!res.is_decorative);
        assert!(res.description.contains("fig-002"));
        assert!(res.description.contains("page 7"));
        assert!(res.description.contains("P99 Latency Chart"));
        assert!(res.usage.unwrap().input_tokens >= 40);
    }
}
