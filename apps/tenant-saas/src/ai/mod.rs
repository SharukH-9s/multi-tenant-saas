//! AI provider integrations.

pub mod embedding;
pub mod fake;
pub mod fake_llm;
pub mod llm;
pub mod openai;
pub mod openai_llm;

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
}
