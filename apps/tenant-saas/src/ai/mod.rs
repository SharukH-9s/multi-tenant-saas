//! AI provider integrations.

pub mod embedding;
pub mod fake;
pub mod fake_llm;
pub mod fake_vision;
pub mod llm;
pub mod openai;
pub mod openai_llm;
pub mod openai_vision;
pub mod vision;

use std::sync::Arc;
use std::time::Duration;

use common_config::{IngestionConfig, RagConfig};
use common_errors::AppError;

pub use embedding::{
    embed_in_batches, validate_vectors, BatchEmbedError, BatchEmbedOutcome, BatchEmbedOutput,
    EmbedOutput, EmbeddingError, EmbeddingProvider,
};
pub use llm::{
    LlmCompletion, LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage,
};
pub use vision::{
    build_vision_user_prompt, format_figure_ocr_fallback_text, format_figure_section_text,
    is_decorative_response, VisionCaptionRequest, VisionCaptionResult, VisionImage, VisionProvider,
    VISION_PROMPT_VERSION, VISION_SYSTEM_PROMPT,
};

/// Builds the embedder selected by `IngestionConfig` (`fake` or `openai`).
pub fn build_embedder(cfg: &IngestionConfig) -> Result<Arc<dyn EmbeddingProvider>, AppError> {
    match cfg.embedding_provider.as_str() {
        "fake" => Ok(Arc::new(fake::FakeEmbedder::new(
            format!("fake:{}", cfg.embedding_model),
            cfg.embedding_dim,
        ))),
        "openai" => {
            let key = cfg
                .embedding_api_key
                .clone()
                .ok_or_else(|| AppError::Internal("EMBEDDING_API_KEY is not set".into()))?;
            let embedder = openai::OpenAiEmbedder::new(
                cfg.embedding_base_url.as_deref(),
                key,
                cfg.embedding_model.clone(),
                cfg.embedding_dim,
                Duration::from_secs(cfg.embedding_timeout_secs),
                cfg.embedding_api_version.as_deref(),
            )
            .map_err(|_| AppError::Internal("embedding client init failed".into()))?;
            Ok(Arc::new(embedder))
        }
        other => Err(AppError::Internal(format!(
            "unknown embedding provider '{other}'"
        ))),
    }
}

/// Builds the LLM backend selected by `RagConfig` (`fake` or `openai`).
pub fn build_llm(cfg: &RagConfig) -> Result<Arc<dyn LlmProvider>, AppError> {
    match cfg.provider.as_str() {
        "fake" => Ok(Arc::new(fake_llm::FakeLlm::new(cfg.model.clone()))),
        "openai" => {
            let key = cfg
                .api_key
                .clone()
                .ok_or_else(|| AppError::Internal("LLM_API_KEY is not set".into()))?;
            let llm = openai_llm::OpenAiLlm::new(
                cfg.base_url.as_deref(),
                key,
                cfg.model.clone(),
                Duration::from_secs(cfg.llm_timeout_secs),
                cfg.api_version.as_deref(),
            )
            .map_err(|_| AppError::Internal("llm client init failed".into()))?;
            Ok(Arc::new(llm))
        }
        other => Err(AppError::Internal(format!(
            "unknown llm provider '{other}'"
        ))),
    }
}

/// Builds the optional selective vision captioning provider from `IngestionConfig`
/// (with `VISION_MODEL`, `VISION_API_KEY`, `VISION_BASE_URL`, and `VISION_API_VERSION`
/// falling back to `RagConfig`'s `LLM_*` settings when unset).
pub fn build_vision(
    ingestion: &IngestionConfig,
    rag: &RagConfig,
) -> Result<Option<Arc<dyn VisionProvider>>, AppError> {
    let model = ingestion
        .vision_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&rag.model)
        .to_owned();

    match ingestion.vision_provider.as_str() {
        "disabled" => Ok(None),
        "fake" => Ok(Some(Arc::new(fake_vision::FakeVision::new(model)))),
        "openai" => {
            let key = ingestion
                .vision_api_key
                .as_deref()
                .or(rag.api_key.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::Internal("VISION_API_KEY (or LLM_API_KEY) is not set".into())
                })?
                .to_owned();
            let base_url = ingestion
                .vision_base_url
                .as_deref()
                .or(rag.base_url.as_deref());
            let api_version = ingestion
                .vision_api_version
                .as_deref()
                .or(rag.api_version.as_deref());
            let vision = openai_vision::OpenAiVision::new(
                base_url,
                key,
                model,
                Duration::from_secs(ingestion.vision_timeout_secs),
                api_version,
            )
            .map_err(|_| AppError::Internal("vision client init failed".into()))?;
            Ok(Some(Arc::new(vision)))
        }
        other => Err(AppError::Internal(format!(
            "unknown vision provider '{other}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_fake_by_default() {
        let e = build_embedder(&IngestionConfig::default()).unwrap();
        assert_eq!(e.dim(), 1536);
        assert_eq!(e.model(), "fake:text-embedding-3-small");
    }

    #[test]
    fn openai_requires_key_and_unknown_provider_fails() {
        let mut cfg = IngestionConfig {
            embedding_provider: "openai".into(),
            ..IngestionConfig::default()
        };
        assert!(build_embedder(&cfg).is_err());
        cfg.embedding_api_key = Some("k".into());
        assert!(build_embedder(&cfg).is_ok());
        cfg.embedding_provider = "nope".into();
        assert!(build_embedder(&cfg).is_err());
    }

    #[test]
    fn builds_fake_llm_by_default_and_requires_key_for_openai() {
        let llm = build_llm(&RagConfig::default()).unwrap();
        assert_eq!(llm.provider_name(), "fake");
        assert_eq!(llm.model(), "gpt-4o-mini");

        let mut cfg = RagConfig {
            provider: "openai".into(),
            ..RagConfig::default()
        };
        assert!(build_llm(&cfg).is_err());
        cfg.api_key = Some("sk-test".into());
        assert!(build_llm(&cfg).is_ok());
    }

    #[test]
    fn build_vision_handles_disabled_fake_and_openai_fallbacks() {
        let mut ing = IngestionConfig::default();
        let mut rag = RagConfig::default();
        assert!(build_vision(&ing, &rag).unwrap().is_none());

        ing.vision_provider = "fake".into();
        let fake = build_vision(&ing, &rag).unwrap().unwrap();
        assert_eq!(fake.provider_name(), "fake");
        assert_eq!(fake.model(), "gpt-4o-mini");

        ing.vision_model = Some("gpt-4.1-mini".into());
        let fake_custom = build_vision(&ing, &rag).unwrap().unwrap();
        assert_eq!(fake_custom.model(), "gpt-4.1-mini");

        ing.vision_provider = "openai".into();
        assert!(build_vision(&ing, &rag).is_err());

        rag.api_key = Some("sk-shared".into());
        let openai = build_vision(&ing, &rag).unwrap().unwrap();
        assert_eq!(openai.provider_name(), "openai");
        assert_eq!(openai.model(), "gpt-4.1-mini");
    }
}
