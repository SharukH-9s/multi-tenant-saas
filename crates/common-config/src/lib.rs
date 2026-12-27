use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Missing required configuration: {0}")]
    Missing(String),

    #[error("Invalid configuration value for {0}: {1}")]
    Validation(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppConfig {
    pub app: AppSettings,
    pub database: DatabaseConfig,
    pub redis: RedisConfig,
    pub storage: StorageConfig,
    pub auth: AuthConfig,
    pub ingestion: IngestionConfig,
    pub search: SearchConfig,
    pub rag: RagConfig,
    pub rate_limit: RateLimitConfig,
    pub quota: QuotaConfig,
    pub cache: CacheConfig,
    pub telemetry: TelemetryConfig,
    pub shutdown: ShutdownConfig,
}

#[derive(Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub env: String,
    pub host: String,
    pub port: u16,
    pub rust_log: String,
    /// Optional platform-admin API key (`ADMIN_API_KEY`) for operator-only routes.
    pub admin_api_key: Option<String>,
}

impl fmt::Debug for AppSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppSettings")
            .field("env", &self.env)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("rust_log", &self.rust_log)
            .field(
                "admin_api_key",
                &self.admin_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseConfig {
    /// `app_runtime` account.
    pub url: String,
    /// `db_owner` account; only used by migration tooling.
    pub migration_url: Option<String>,
    pub max_connections: u32,
    pub acquire_timeout_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedisConfig {
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageConfig {
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    /// Only present when `backend` is `s3`.
    pub access_key: Option<String>,
    /// Only present when `backend` is `s3`.
    pub secret_key: Option<String>,
    /// One of `s3`, `local`, `memory`. Defaults to `s3`.
    pub backend: String,
    /// Used when `backend = local`. Defaults to `./.local-storage`.
    pub local_path: String,
    /// Whether to allow plain HTTP connections to the storage endpoint.
    /// Must be `false` in production when the endpoint is not HTTPS.
    pub allow_http: bool,
    /// Minimum multipart part size in bytes. At least 5 MiB, at most 64 MiB. Default 8 MiB.
    pub part_size_bytes: usize,
    /// Maximum upload size in bytes. Default 20 MiB, max 100 MiB.
    pub max_upload_bytes: u64,
    /// How long to retain orphaned objects before the reconciler removes them. Default 86400s.
    pub orphan_retention_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub jwt_issuer: String,
    pub jwt_audience: String,
    pub jwt_expiry_secs: u64,
    pub refresh_token_ttl_secs: u64,
    pub cookie_secure: bool,
    pub cookie_allowed_origin: Option<String>,
    pub argon2_memory_kib: u32,
    pub argon2_iterations: u32,
    pub argon2_parallelism: u32,
    /// Size of the semaphore bounding concurrent Argon2 hashes.
    pub max_concurrent_hashes: usize,
    pub rate_limit_window_secs: u64,
    pub rate_limit_per_ip: u32,
    pub rate_limit_per_email: u32,
    pub trusted_proxy_hops: u8,
}

#[derive(Clone, PartialEq)]
pub struct IngestionConfig {
    pub stream: String,
    pub group: String,
    pub outbox_poll_ms: u64,
    pub outbox_batch: usize,
    pub outbox_claim_secs: u64,
    pub worker_concurrency: usize,
    pub job_lease_secs: u64,
    pub job_max_attempts: u32,
    pub retry_base_secs: u64,
    pub retry_max_secs: u64,
    pub sweep_interval_secs: u64,
    pub parse_timeout_secs: u64,
    pub max_pdf_pages: u32,
    pub max_extracted_chars: usize,
    pub pdf_parser: String,
    pub docling_base_url: String,
    pub docling_timeout_secs: u64,
    pub docling_do_ocr: bool,
    pub docling_force_ocr: bool,
    pub docling_table_mode: String,
    pub docling_do_picture_classification: bool,
    pub docling_images_scale: f64,
    pub docling_max_concurrency: usize,
    pub docling_fallback_to_builtin: bool,
    pub vision_provider: String,
    pub vision_model: Option<String>,
    pub vision_api_key: Option<String>,
    pub vision_base_url: Option<String>,
    pub vision_api_version: Option<String>,
    pub vision_timeout_secs: u64,
    pub vision_max_output_tokens: u32,
    pub vision_max_figures_per_doc: usize,
    pub vision_max_image_bytes: usize,
    pub vision_concurrency: usize,
    pub vision_detail: String,
    pub vision_fail_open: bool,
    pub chunk_target_tokens: usize,
    pub chunk_overlap_tokens: usize,
    pub max_chunks_per_doc: usize,
    pub embedding_provider: String,
    pub embedding_model: String,
    pub embedding_dim: usize,
    pub embedding_batch: usize,
    pub embedding_timeout_secs: u64,
    pub embedding_api_key: Option<String>,
    pub embedding_base_url: Option<String>,
    pub embedding_api_version: Option<String>,
}

impl fmt::Debug for IngestionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IngestionConfig")
            .field("stream", &self.stream)
            .field("group", &self.group)
            .field("outbox_poll_ms", &self.outbox_poll_ms)
            .field("outbox_batch", &self.outbox_batch)
            .field("outbox_claim_secs", &self.outbox_claim_secs)
            .field("worker_concurrency", &self.worker_concurrency)
            .field("job_lease_secs", &self.job_lease_secs)
            .field("job_max_attempts", &self.job_max_attempts)
            .field("retry_base_secs", &self.retry_base_secs)
            .field("retry_max_secs", &self.retry_max_secs)
            .field("sweep_interval_secs", &self.sweep_interval_secs)
            .field("parse_timeout_secs", &self.parse_timeout_secs)
            .field("max_pdf_pages", &self.max_pdf_pages)
            .field("max_extracted_chars", &self.max_extracted_chars)
            .field("pdf_parser", &self.pdf_parser)
            .field("docling_base_url", &self.docling_base_url)
            .field("docling_timeout_secs", &self.docling_timeout_secs)
            .field("docling_do_ocr", &self.docling_do_ocr)
            .field("docling_force_ocr", &self.docling_force_ocr)
            .field("docling_table_mode", &self.docling_table_mode)
            .field(
                "docling_do_picture_classification",
                &self.docling_do_picture_classification,
            )
            .field("docling_images_scale", &self.docling_images_scale)
            .field("docling_max_concurrency", &self.docling_max_concurrency)
            .field(
                "docling_fallback_to_builtin",
                &self.docling_fallback_to_builtin,
            )
            .field("vision_provider", &self.vision_provider)
            .field("vision_model", &self.vision_model)
            .field(
                "vision_api_key",
                &self.vision_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("vision_base_url", &self.vision_base_url)
            .field("vision_api_version", &self.vision_api_version)
            .field("vision_timeout_secs", &self.vision_timeout_secs)
            .field("vision_max_output_tokens", &self.vision_max_output_tokens)
            .field(
                "vision_max_figures_per_doc",
                &self.vision_max_figures_per_doc,
            )
            .field("vision_max_image_bytes", &self.vision_max_image_bytes)
            .field("vision_concurrency", &self.vision_concurrency)
            .field("vision_detail", &self.vision_detail)
            .field("vision_fail_open", &self.vision_fail_open)
            .field("chunk_target_tokens", &self.chunk_target_tokens)
            .field("chunk_overlap_tokens", &self.chunk_overlap_tokens)
            .field("max_chunks_per_doc", &self.max_chunks_per_doc)
            .field("embedding_provider", &self.embedding_provider)
            .field("embedding_model", &self.embedding_model)
            .field("embedding_dim", &self.embedding_dim)
            .field("embedding_batch", &self.embedding_batch)
            .field("embedding_timeout_secs", &self.embedding_timeout_secs)
            .field(
                "embedding_api_key",
                &self.embedding_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("embedding_base_url", &self.embedding_base_url)
            .field("embedding_api_version", &self.embedding_api_version)
            .finish()
    }
}

impl Default for IngestionConfig {
    fn default() -> Self {
        Self {
            stream: "ingestion:events".into(),
            group: "ingestion-workers".into(),
            outbox_poll_ms: 200,
            outbox_batch: 50,
            outbox_claim_secs: 30,
            worker_concurrency: 4,
            job_lease_secs: 300,
            job_max_attempts: 5,
            retry_base_secs: 5,
            retry_max_secs: 600,
            sweep_interval_secs: 15,
            parse_timeout_secs: 60,
            max_pdf_pages: 500,
            max_extracted_chars: 5_000_000,
            pdf_parser: "builtin".into(),
            docling_base_url: "http://127.0.0.1:5001".into(),
            docling_timeout_secs: 180,
            docling_do_ocr: true,
            docling_force_ocr: false,
            docling_table_mode: "accurate".into(),
            docling_do_picture_classification: false,
            docling_images_scale: 2.0,
            docling_max_concurrency: 2,
            docling_fallback_to_builtin: false,
            vision_provider: "disabled".into(),
            vision_model: None,
            vision_api_key: None,
            vision_base_url: None,
            vision_api_version: None,
            vision_timeout_secs: 45,
            vision_max_output_tokens: 600,
            vision_max_figures_per_doc: 15,
            vision_max_image_bytes: 4_194_304,
            vision_concurrency: 3,
            vision_detail: "auto".into(),
            vision_fail_open: true,
            chunk_target_tokens: 500,
            chunk_overlap_tokens: 75,
            max_chunks_per_doc: 2000,
            embedding_provider: "fake".into(),
            embedding_model: "text-embedding-3-small".into(),
            embedding_dim: 1536,
            embedding_batch: 32,
            embedding_timeout_secs: 30,
            embedding_api_key: None,
            embedding_base_url: None,
            embedding_api_version: None,
        }
    }
}

impl IngestionConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.stream.trim().is_empty() {
            return Err(ConfigError::Validation(
                "ingestion.stream".into(),
                "must not be empty".into(),
            ));
        }
        if self.group.trim().is_empty() {
            return Err(ConfigError::Validation(
                "ingestion.group".into(),
                "must not be empty".into(),
            ));
        }
        let positive: [(&str, u64); 23] = [
            ("ingestion.outbox_poll_ms", self.outbox_poll_ms),
            ("ingestion.outbox_batch", self.outbox_batch as u64),
            ("ingestion.outbox_claim_secs", self.outbox_claim_secs),
            (
                "ingestion.worker_concurrency",
                self.worker_concurrency as u64,
            ),
            ("ingestion.job_lease_secs", self.job_lease_secs),
            ("ingestion.job_max_attempts", self.job_max_attempts as u64),
            ("ingestion.retry_base_secs", self.retry_base_secs),
            ("ingestion.sweep_interval_secs", self.sweep_interval_secs),
            ("ingestion.parse_timeout_secs", self.parse_timeout_secs),
            ("ingestion.max_pdf_pages", self.max_pdf_pages as u64),
            (
                "ingestion.max_extracted_chars",
                self.max_extracted_chars as u64,
            ),
            (
                "ingestion.chunk_target_tokens",
                self.chunk_target_tokens as u64,
            ),
            (
                "ingestion.max_chunks_per_doc",
                self.max_chunks_per_doc as u64,
            ),
            ("ingestion.embedding_dim", self.embedding_dim as u64),
            ("ingestion.embedding_batch", self.embedding_batch as u64),
            (
                "ingestion.embedding_timeout_secs",
                self.embedding_timeout_secs,
            ),
            ("ingestion.docling_timeout_secs", self.docling_timeout_secs),
            (
                "ingestion.docling_max_concurrency",
                self.docling_max_concurrency as u64,
            ),
            ("ingestion.vision_timeout_secs", self.vision_timeout_secs),
            (
                "ingestion.vision_max_output_tokens",
                self.vision_max_output_tokens as u64,
            ),
            (
                "ingestion.vision_max_figures_per_doc",
                self.vision_max_figures_per_doc as u64,
            ),
            (
                "ingestion.vision_max_image_bytes",
                self.vision_max_image_bytes as u64,
            ),
            (
                "ingestion.vision_concurrency",
                self.vision_concurrency as u64,
            ),
        ];
        for (field, value) in positive {
            if value == 0 {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be greater than 0".into(),
                ));
            }
        }
        if self.chunk_overlap_tokens >= self.chunk_target_tokens {
            return Err(ConfigError::Validation(
                "ingestion.chunk_overlap_tokens".into(),
                "must be strictly less than chunk_target_tokens".into(),
            ));
        }
        if self.job_lease_secs <= self.outbox_claim_secs {
            return Err(ConfigError::Validation(
                "ingestion.job_lease_secs".into(),
                "must be greater than outbox_claim_secs".into(),
            ));
        }
        if self.retry_max_secs < self.retry_base_secs {
            return Err(ConfigError::Validation(
                "ingestion.retry_max_secs".into(),
                "must be greater than or equal to retry_base_secs".into(),
            ));
        }
        match self.embedding_provider.as_str() {
            "fake" | "openai" => {}
            other => {
                return Err(ConfigError::Validation(
                    "ingestion.embedding_provider".into(),
                    format!("must be one of 'fake', 'openai'; got '{other}'"),
                ));
            }
        }
        // Without a key every embedding call would fail, so refuse to start
        // instead of letting every job burn its retries.
        if self.embedding_provider == "openai" && self.embedding_api_key.is_none() {
            return Err(ConfigError::Validation(
                "ingestion.embedding_api_key".into(),
                "EMBEDDING_API_KEY is required when EMBEDDING_PROVIDER=openai".into(),
            ));
        }
        if self.embedding_model.trim().is_empty() {
            return Err(ConfigError::Validation(
                "ingestion.embedding_model".into(),
                "must not be empty".into(),
            ));
        }
        if self.embedding_dim != 1536 {
            return Err(ConfigError::Validation(
                "ingestion.embedding_dim".into(),
                "must be 1536 (fixed by pgvector column schema)".into(),
            ));
        }
        match self.pdf_parser.as_str() {
            "builtin" | "docling" => {}
            other => {
                return Err(ConfigError::Validation(
                    "ingestion.pdf_parser".into(),
                    format!("must be 'builtin' or 'docling'; got '{other}'"),
                ));
            }
        }
        match self.docling_table_mode.as_str() {
            "fast" | "accurate" => {}
            other => {
                return Err(ConfigError::Validation(
                    "ingestion.docling_table_mode".into(),
                    format!("must be 'fast' or 'accurate'; got '{other}'"),
                ));
            }
        }
        if !self.docling_images_scale.is_finite() || self.docling_images_scale <= 0.0 {
            return Err(ConfigError::Validation(
                "ingestion.docling_images_scale".into(),
                "must be a positive finite number".into(),
            ));
        }
        if self.pdf_parser == "docling" && !is_valid_http_base_url(&self.docling_base_url) {
            return Err(ConfigError::Validation(
                "ingestion.docling_base_url".into(),
                "must be a valid http:// or https:// URL when PDF_PARSER=docling".into(),
            ));
        }
        match self.vision_provider.as_str() {
            "disabled" | "openai" | "fake" => {}
            other => {
                return Err(ConfigError::Validation(
                    "ingestion.vision_provider".into(),
                    format!("must be 'disabled', 'openai', or 'fake'; got '{other}'"),
                ));
            }
        }
        match self.vision_detail.as_str() {
            "auto" | "low" | "high" => {}
            other => {
                return Err(ConfigError::Validation(
                    "ingestion.vision_detail".into(),
                    format!("must be 'auto', 'low', or 'high'; got '{other}'"),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchConfig {
    pub vector_candidates: usize,
    pub lexical_candidates: usize,
    pub rrf_k: u32,
    pub default_limit: usize,
    pub max_limit: usize,
    pub ef_search: usize,
    pub embed_timeout_ms: u64,
    pub statement_timeout_ms: u64,
    pub query_max_chars: usize,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            vector_candidates: 30,
            lexical_candidates: 30,
            rrf_k: 60,
            default_limit: 10,
            max_limit: 50,
            ef_search: 100,
            embed_timeout_ms: 3000,
            statement_timeout_ms: 5000,
            query_max_chars: 1000,
        }
    }
}

impl SearchConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=200).contains(&self.vector_candidates) {
            return Err(ConfigError::Validation(
                "search.vector_candidates".into(),
                "must be between 1 and 200".into(),
            ));
        }
        if !(1..=200).contains(&self.lexical_candidates) {
            return Err(ConfigError::Validation(
                "search.lexical_candidates".into(),
                "must be between 1 and 200".into(),
            ));
        }
        if !(1..=1000).contains(&self.rrf_k) {
            return Err(ConfigError::Validation(
                "search.rrf_k".into(),
                "must be between 1 and 1000".into(),
            ));
        }
        let max_possible_limit = self.vector_candidates + self.lexical_candidates;
        if self.max_limit == 0 || self.max_limit > max_possible_limit {
            return Err(ConfigError::Validation(
                "search.max_limit".into(),
                format!(
                    "must be between 1 and vector_candidates + lexical_candidates ({max_possible_limit})"
                ),
            ));
        }
        if self.default_limit == 0 || self.default_limit > self.max_limit {
            return Err(ConfigError::Validation(
                "search.default_limit".into(),
                format!("must be between 1 and max_limit ({})", self.max_limit),
            ));
        }
        if self.ef_search < self.vector_candidates || self.ef_search > 1000 {
            return Err(ConfigError::Validation(
                "search.ef_search".into(),
                format!(
                    "must be between vector_candidates ({}) and 1000",
                    self.vector_candidates
                ),
            ));
        }
        if !(100..=30000).contains(&self.embed_timeout_ms) {
            return Err(ConfigError::Validation(
                "search.embed_timeout_ms".into(),
                "must be between 100 and 30000".into(),
            ));
        }
        if !(100..=60000).contains(&self.statement_timeout_ms) {
            return Err(ConfigError::Validation(
                "search.statement_timeout_ms".into(),
                "must be between 100 and 60000".into(),
            ));
        }
        if !(1..=8000).contains(&self.query_max_chars) {
            return Err(ConfigError::Validation(
                "search.query_max_chars".into(),
                "must be between 1 and 8000".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq)]
pub struct RagConfig {
    pub provider: String,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub api_version: Option<String>,
    pub model: String,
    pub question_max_chars: usize,
    pub default_top_k: usize,
    pub max_top_k: usize,
    pub max_context_tokens: usize,
    pub max_output_tokens: u32,
    pub history_max_tokens: usize,
    pub min_recent_messages: usize,
    pub summary_max_tokens: u32,
    pub rewrite_max_tokens: u32,
    /// Enables risk-triggered grounding verification & repair on non-streaming
    /// RAG answers (defaults to `true` when `LLM_PROVIDER=openai`, `false` for `fake`).
    pub verification_enabled: bool,
    /// `None` omits `temperature` from the LLM request (required by models that
    /// only accept their built-in default, e.g. GPT-5+/GPT-6+/reasoning models).
    pub temperature: Option<f32>,
    pub llm_timeout_secs: u64,
    pub stream_ttft_timeout_secs: u64,
    pub stream_idle_timeout_secs: u64,
    pub stream_max_duration_secs: u64,
    pub max_concurrent_streams: usize,
    pub input_cost_per_1m_usd: f64,
    pub output_cost_per_1m_usd: f64,
    pub embed_cost_per_1m_usd: f64,
}

impl fmt::Debug for RagConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RagConfig")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("api_version", &self.api_version)
            .field("model", &self.model)
            .field("question_max_chars", &self.question_max_chars)
            .field("default_top_k", &self.default_top_k)
            .field("max_top_k", &self.max_top_k)
            .field("max_context_tokens", &self.max_context_tokens)
            .field("max_output_tokens", &self.max_output_tokens)
            .field("history_max_tokens", &self.history_max_tokens)
            .field("min_recent_messages", &self.min_recent_messages)
            .field("summary_max_tokens", &self.summary_max_tokens)
            .field("rewrite_max_tokens", &self.rewrite_max_tokens)
            .field("verification_enabled", &self.verification_enabled)
            .field("temperature", &self.temperature)
            .field("llm_timeout_secs", &self.llm_timeout_secs)
            .field("stream_ttft_timeout_secs", &self.stream_ttft_timeout_secs)
            .field("stream_idle_timeout_secs", &self.stream_idle_timeout_secs)
            .field("stream_max_duration_secs", &self.stream_max_duration_secs)
            .field("max_concurrent_streams", &self.max_concurrent_streams)
            .field("input_cost_per_1m_usd", &self.input_cost_per_1m_usd)
            .field("output_cost_per_1m_usd", &self.output_cost_per_1m_usd)
            .field("embed_cost_per_1m_usd", &self.embed_cost_per_1m_usd)
            .finish()
    }
}

impl Default for RagConfig {
    fn default() -> Self {
        Self {
            provider: "fake".into(),
            base_url: None,
            api_key: None,
            api_version: None,
            model: "gpt-4o-mini".into(),
            question_max_chars: 2000,
            default_top_k: 8,
            max_top_k: 20,
            max_context_tokens: 3000,
            max_output_tokens: 1500,
            history_max_tokens: 3000,
            min_recent_messages: 6,
            summary_max_tokens: 500,
            rewrite_max_tokens: 150,
            verification_enabled: false,
            temperature: Some(0.1),
            llm_timeout_secs: 25,
            stream_ttft_timeout_secs: 15,
            stream_idle_timeout_secs: 20,
            stream_max_duration_secs: 120,
            max_concurrent_streams: 64,
            input_cost_per_1m_usd: 0.0,
            output_cost_per_1m_usd: 0.0,
            embed_cost_per_1m_usd: 0.0,
        }
    }
}

impl RagConfig {
    pub fn validate(&self, search_max_limit: usize) -> Result<(), ConfigError> {
        match self.provider.as_str() {
            "fake" => {}
            "openai" => {
                if self
                    .api_key
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err(ConfigError::Validation(
                        "rag.api_key".into(),
                        "LLM_API_KEY is required when LLM_PROVIDER=openai".into(),
                    ));
                }
            }
            other => {
                return Err(ConfigError::Validation(
                    "rag.provider".into(),
                    format!("must be 'fake' or 'openai'; got '{other}'"),
                ));
            }
        }
        if self.model.trim().is_empty() || self.model.len() > 200 {
            return Err(ConfigError::Validation(
                "rag.model".into(),
                "must be 1..=200 characters".into(),
            ));
        }
        if !(1..=8000).contains(&self.question_max_chars) {
            return Err(ConfigError::Validation(
                "rag.question_max_chars".into(),
                "must be between 1 and 8000".into(),
            ));
        }
        if self.max_top_k == 0 || self.max_top_k > search_max_limit {
            return Err(ConfigError::Validation(
                "rag.max_top_k".into(),
                format!("must be between 1 and search.max_limit ({search_max_limit})"),
            ));
        }
        if self.default_top_k == 0 || self.default_top_k > self.max_top_k {
            return Err(ConfigError::Validation(
                "rag.default_top_k".into(),
                format!("must be between 1 and rag.max_top_k ({})", self.max_top_k),
            ));
        }
        if !(256..=64_000).contains(&self.max_context_tokens) {
            return Err(ConfigError::Validation(
                "rag.max_context_tokens".into(),
                "must be between 256 and 64000".into(),
            ));
        }
        if !(32..=8192).contains(&self.max_output_tokens) {
            return Err(ConfigError::Validation(
                "rag.max_output_tokens".into(),
                "must be between 32 and 8192".into(),
            ));
        }
        if !(500..=32_000).contains(&self.history_max_tokens) {
            return Err(ConfigError::Validation(
                "rag.history_max_tokens".into(),
                "must be between 500 and 32000".into(),
            ));
        }
        if !(2..=40).contains(&self.min_recent_messages) {
            return Err(ConfigError::Validation(
                "rag.min_recent_messages".into(),
                "must be between 2 and 40".into(),
            ));
        }
        if !(150..=2000).contains(&self.summary_max_tokens) {
            return Err(ConfigError::Validation(
                "rag.summary_max_tokens".into(),
                "must be between 150 and 2000".into(),
            ));
        }
        if !(50..=500).contains(&self.rewrite_max_tokens) {
            return Err(ConfigError::Validation(
                "rag.rewrite_max_tokens".into(),
                "must be between 50 and 500".into(),
            ));
        }
        if let Some(t) = self.temperature {
            if !t.is_finite() || !(0.0..=1.0).contains(&t) {
                return Err(ConfigError::Validation(
                    "rag.temperature".into(),
                    "must be between 0.0 and 1.0 (or 'default'/'none')".into(),
                ));
            }
        }
        if !(1..=120).contains(&self.llm_timeout_secs) {
            return Err(ConfigError::Validation(
                "rag.llm_timeout_secs".into(),
                "must be between 1 and 120".into(),
            ));
        }
        if !(1..=120).contains(&self.stream_ttft_timeout_secs) {
            return Err(ConfigError::Validation(
                "rag.stream_ttft_timeout_secs".into(),
                "must be between 1 and 120".into(),
            ));
        }
        if !(1..=120).contains(&self.stream_idle_timeout_secs) {
            return Err(ConfigError::Validation(
                "rag.stream_idle_timeout_secs".into(),
                "must be between 1 and 120".into(),
            ));
        }
        if !(5..=600).contains(&self.stream_max_duration_secs) {
            return Err(ConfigError::Validation(
                "rag.stream_max_duration_secs".into(),
                "must be between 5 and 600".into(),
            ));
        }
        if !(1..=1000).contains(&self.max_concurrent_streams) {
            return Err(ConfigError::Validation(
                "rag.max_concurrent_streams".into(),
                "must be between 1 and 1000".into(),
            ));
        }
        for (name, val) in [
            ("rag.input_cost_per_1m_usd", self.input_cost_per_1m_usd),
            ("rag.output_cost_per_1m_usd", self.output_cost_per_1m_usd),
            ("rag.embed_cost_per_1m_usd", self.embed_cost_per_1m_usd),
        ] {
            if !val.is_finite() || val < 0.0 {
                return Err(ConfigError::Validation(
                    name.into(),
                    "must be a non-negative finite number".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub window_secs: u64,
    pub upload_rpm: u32,
    pub search_rpm: u32,
    pub rag_rpm: u32,
    pub pro_multiplier: u32,
    pub enterprise_multiplier: u32,
    /// Percentage of the tenant's configured limit enforced by the in-process
    /// conservative fallback limiter when Redis is unavailable (default 25%).
    pub local_fallback_pct: u32,
    /// Maximum number of `(class, tenant_id)` entries kept in the local fallback map.
    pub max_local_buckets: usize,
    /// Base concurrent SSE streams per tenant (`free` plan); scaled for higher plans.
    pub rag_max_streams_per_tenant: usize,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            window_secs: 60,
            upload_rpm: 30,
            search_rpm: 120,
            rag_rpm: 60,
            pro_multiplier: 5,
            enterprise_multiplier: 20,
            local_fallback_pct: 25,
            max_local_buckets: 10_000,
            rag_max_streams_per_tenant: 4,
        }
    }
}

impl RateLimitConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=3600).contains(&self.window_secs) {
            return Err(ConfigError::Validation(
                "rate_limit.window_secs".into(),
                "must be between 1 and 3600".into(),
            ));
        }
        for (field, val) in [
            ("rate_limit.upload_rpm", self.upload_rpm),
            ("rate_limit.search_rpm", self.search_rpm),
            ("rate_limit.rag_rpm", self.rag_rpm),
        ] {
            if val == 0 {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be greater than 0".into(),
                ));
            }
        }
        for (field, val) in [
            ("rate_limit.pro_multiplier", self.pro_multiplier),
            (
                "rate_limit.enterprise_multiplier",
                self.enterprise_multiplier,
            ),
        ] {
            if !(1..=1000).contains(&val) {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be between 1 and 1000".into(),
                ));
            }
        }
        if !(1..=100).contains(&self.local_fallback_pct) {
            return Err(ConfigError::Validation(
                "rate_limit.local_fallback_pct".into(),
                "must be between 1 and 100".into(),
            ));
        }
        if !(64..=1_000_000).contains(&self.max_local_buckets) {
            return Err(ConfigError::Validation(
                "rate_limit.max_local_buckets".into(),
                "must be between 64 and 1000000".into(),
            ));
        }
        if !(1..=1000).contains(&self.rag_max_streams_per_tenant) {
            return Err(ConfigError::Validation(
                "rate_limit.rag_max_streams_per_tenant".into(),
                "must be between 1 and 1000".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuotaConfig {
    pub free_max_documents: u64,
    pub free_max_storage_bytes: u64,
    pub free_max_monthly_tokens: u64,
    pub free_max_monthly_usd: f64,
    pub pro_max_documents: u64,
    pub pro_max_storage_bytes: u64,
    pub pro_max_monthly_tokens: u64,
    pub pro_max_monthly_usd: f64,
    pub enterprise_max_documents: u64,
    pub enterprise_max_storage_bytes: u64,
    pub enterprise_max_monthly_tokens: u64,
    pub enterprise_max_monthly_usd: f64,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            free_max_documents: 50,
            free_max_storage_bytes: 100 * 1024 * 1024, // 100 MiB
            free_max_monthly_tokens: 250_000,
            free_max_monthly_usd: 0.0,
            pro_max_documents: 2_000,
            pro_max_storage_bytes: 5 * 1024 * 1024 * 1024, // 5 GiB
            pro_max_monthly_tokens: 10_000_000,
            pro_max_monthly_usd: 0.0,
            enterprise_max_documents: 50_000,
            enterprise_max_storage_bytes: 100 * 1024 * 1024 * 1024, // 100 GiB
            enterprise_max_monthly_tokens: 100_000_000,
            enterprise_max_monthly_usd: 0.0,
        }
    }
}

impl QuotaConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        let positive = [
            ("quota.free_max_documents", self.free_max_documents),
            ("quota.free_max_storage_bytes", self.free_max_storage_bytes),
            (
                "quota.free_max_monthly_tokens",
                self.free_max_monthly_tokens,
            ),
            ("quota.pro_max_documents", self.pro_max_documents),
            ("quota.pro_max_storage_bytes", self.pro_max_storage_bytes),
            ("quota.pro_max_monthly_tokens", self.pro_max_monthly_tokens),
            (
                "quota.enterprise_max_documents",
                self.enterprise_max_documents,
            ),
            (
                "quota.enterprise_max_storage_bytes",
                self.enterprise_max_storage_bytes,
            ),
            (
                "quota.enterprise_max_monthly_tokens",
                self.enterprise_max_monthly_tokens,
            ),
        ];
        for (field, value) in positive {
            if value == 0 {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be greater than 0".into(),
                ));
            }
        }
        for (field, val) in [
            ("quota.free_max_monthly_usd", self.free_max_monthly_usd),
            ("quota.pro_max_monthly_usd", self.pro_max_monthly_usd),
            (
                "quota.enterprise_max_monthly_usd",
                self.enterprise_max_monthly_usd,
            ),
        ] {
            if !val.is_finite() || val < 0.0 {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be a non-negative finite number".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheConfig {
    pub embedding_enabled: bool,
    pub embedding_ttl_secs: u64,
    pub redis_timeout_ms: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            embedding_enabled: false,
            embedding_ttl_secs: 1800,
            redis_timeout_ms: 100,
        }
    }
}

impl CacheConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=86_400).contains(&self.embedding_ttl_secs) {
            return Err(ConfigError::Validation(
                "cache.embedding_ttl_secs".into(),
                "must be between 1 and 86400".into(),
            ));
        }
        if !(10..=5000).contains(&self.redis_timeout_ms) {
            return Err(ConfigError::Validation(
                "cache.redis_timeout_ms".into(),
                "must be between 10 and 5000".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TelemetryConfig {
    pub service_name: String,
    pub otlp_endpoint: Option<String>,
    pub metrics_auth_token: Option<String>,
    pub worker_metrics_port: Option<u16>,
}

impl fmt::Debug for TelemetryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelemetryConfig")
            .field("service_name", &self.service_name)
            .field("otlp_endpoint", &self.otlp_endpoint)
            .field(
                "metrics_auth_token",
                &self.metrics_auth_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("worker_metrics_port", &self.worker_metrics_port)
            .finish()
    }
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            service_name: "tenant-saas".into(),
            otlp_endpoint: None,
            metrics_auth_token: None,
            worker_metrics_port: None,
        }
    }
}

impl TelemetryConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.service_name.trim().is_empty() || self.service_name.len() > 128 {
            return Err(ConfigError::Validation(
                "telemetry.service_name".into(),
                "must be 1..=128 characters".into(),
            ));
        }
        if let Some(port) = self.worker_metrics_port {
            if port == 0 {
                return Err(ConfigError::Validation(
                    "telemetry.worker_metrics_port".into(),
                    "must be between 1 and 65535".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownConfig {
    pub readiness_drain_secs: u64,
    pub grace_secs: u64,
}

impl Default for ShutdownConfig {
    fn default() -> Self {
        Self {
            readiness_drain_secs: 0,
            grace_secs: 15,
        }
    }
}

impl ShutdownConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.readiness_drain_secs > 60 {
            return Err(ConfigError::Validation(
                "shutdown.readiness_drain_secs".into(),
                "must be between 0 and 60".into(),
            ));
        }
        if !(1..=300).contains(&self.grace_secs) {
            return Err(ConfigError::Validation(
                "shutdown.grace_secs".into(),
                "must be between 1 and 300".into(),
            ));
        }
        Ok(())
    }
}

impl AppConfig {
    /// Loads configuration from the environment (and an optional `.env` file).
    pub fn load() -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        Self::load_from_env_getter(|key| std::env::var(key).ok())
    }

    /// Same as `load`, but reads values through `get_env` so tests don't touch real env vars.
    pub fn load_from_env_getter<F>(get_env: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let required = |key: &str| get_env(key).ok_or_else(|| ConfigError::Missing(key.into()));
        let text = |key: &str, default: &str| get_env(key).unwrap_or_else(|| default.into());
        fn number<T: std::str::FromStr>(
            get_env: &impl Fn(&str) -> Option<String>,
            key: &str,
            default: T,
        ) -> Result<T, ConfigError> {
            match get_env(key) {
                None => Ok(default),
                Some(raw) => raw.parse().map_err(|_| {
                    ConfigError::Validation(key.into(), "must be a valid number".into())
                }),
            }
        }
        fn boolean(
            get_env: &impl Fn(&str) -> Option<String>,
            key: &str,
            default: bool,
        ) -> Result<bool, ConfigError> {
            match get_env(key).filter(|v| !v.trim().is_empty()) {
                None => Ok(default),
                Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => Ok(true),
                    "false" | "0" | "no" => Ok(false),
                    _ => Err(ConfigError::Validation(
                        key.into(),
                        "must be a boolean ('true'/'false' or '1'/'0')".into(),
                    )),
                },
            }
        }

        let app_env = text("APP_ENV", "development");
        let admin_api_key = get_env("ADMIN_API_KEY").and_then(|v| {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        });
        let config = AppConfig {
            app: AppSettings {
                env: app_env.clone(),
                host: text("APP_HOST", "0.0.0.0"),
                port: number(&get_env, "APP_PORT", 8080)?,
                rust_log: text("RUST_LOG", "info,tenant_saas=debug"),
                admin_api_key,
            },
            database: DatabaseConfig {
                url: required("DATABASE_URL")?,
                migration_url: get_env("DATABASE_MIGRATION_URL"),
                max_connections: number(&get_env, "DATABASE_MAX_CONNECTIONS", 10)?,
                acquire_timeout_secs: number(&get_env, "DATABASE_ACQUIRE_TIMEOUT_SECS", 5)?,
            },
            redis: RedisConfig {
                url: text("REDIS_URL", "redis://localhost:6379"),
            },
            storage: {
                let backend = text("OBJECT_STORAGE_BACKEND", "s3");
                let access_key = if backend == "s3" {
                    Some(required("OBJECT_STORAGE_ACCESS_KEY")?)
                } else {
                    get_env("OBJECT_STORAGE_ACCESS_KEY")
                };
                let secret_key = if backend == "s3" {
                    Some(required("OBJECT_STORAGE_SECRET_KEY")?)
                } else {
                    get_env("OBJECT_STORAGE_SECRET_KEY")
                };
                StorageConfig {
                    endpoint: text("OBJECT_STORAGE_ENDPOINT", "http://localhost:9000"),
                    bucket: text("OBJECT_STORAGE_BUCKET", "tenant-documents"),
                    region: text("OBJECT_STORAGE_REGION", "us-east-1"),
                    access_key,
                    secret_key,
                    backend,
                    local_path: text("OBJECT_STORAGE_LOCAL_PATH", "./.local-storage"),
                    allow_http: get_env("OBJECT_STORAGE_ALLOW_HTTP")
                        .map(|v| v != "false" && v != "0")
                        .unwrap_or(true),
                    part_size_bytes: number(
                        &get_env,
                        "OBJECT_STORAGE_PART_SIZE_BYTES",
                        8_388_608usize,
                    )?,
                    max_upload_bytes: number(&get_env, "MAX_UPLOAD_BYTES", 20_971_520u64)?,
                    orphan_retention_secs: number(
                        &get_env,
                        "STORAGE_ORPHAN_RETENTION_SECS",
                        86_400u64,
                    )?,
                }
            },
            auth: AuthConfig {
                jwt_secret: required("JWT_SECRET")?,
                jwt_issuer: text("JWT_ISSUER", "tenant-saas"),
                jwt_audience: text("JWT_AUDIENCE", "tenant-saas-api"),
                jwt_expiry_secs: number(&get_env, "JWT_EXPIRY_SECS", 900)?,
                refresh_token_ttl_secs: number(&get_env, "REFRESH_TOKEN_TTL_SECS", 1_209_600)?,
                cookie_secure: match get_env("AUTH_COOKIE_SECURE")
                    .filter(|value| !value.trim().is_empty())
                {
                    None => app_env == "production",
                    Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                        "true" | "1" | "yes" => true,
                        "false" | "0" | "no" => false,
                        _ => {
                            return Err(ConfigError::Validation(
                                "AUTH_COOKIE_SECURE".into(),
                                "must be a boolean ('true'/'false' or '1'/'0')".into(),
                            ));
                        }
                    },
                },
                cookie_allowed_origin: get_env("AUTH_COOKIE_ALLOWED_ORIGIN")
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty()),
                argon2_memory_kib: number(&get_env, "ARGON2_MEMORY_KIB", 19_456)?,
                argon2_iterations: number(&get_env, "ARGON2_ITERATIONS", 2)?,
                argon2_parallelism: number(&get_env, "ARGON2_PARALLELISM", 1)?,
                max_concurrent_hashes: number(&get_env, "AUTH_MAX_CONCURRENT_HASHES", 4)?,
                rate_limit_window_secs: number(&get_env, "AUTH_RATE_LIMIT_WINDOW_SECS", 60)?,
                rate_limit_per_ip: number(&get_env, "AUTH_RATE_LIMIT_PER_IP", 10)?,
                rate_limit_per_email: number(&get_env, "AUTH_RATE_LIMIT_PER_EMAIL", 5)?,
                trusted_proxy_hops: number(&get_env, "AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS", 0u8)?,
            },
            ingestion: IngestionConfig {
                stream: text("INGEST_STREAM", "ingestion:events"),
                group: text("INGEST_GROUP", "ingestion-workers"),
                outbox_poll_ms: number(&get_env, "OUTBOX_POLL_MS", 200u64)?,
                outbox_batch: number(&get_env, "OUTBOX_BATCH", 50usize)?,
                outbox_claim_secs: number(&get_env, "OUTBOX_CLAIM_SECS", 30u64)?,
                worker_concurrency: number(&get_env, "WORKER_CONCURRENCY", 4usize)?,
                job_lease_secs: number(&get_env, "JOB_LEASE_SECS", 300u64)?,
                job_max_attempts: number(&get_env, "JOB_MAX_ATTEMPTS", 5u32)?,
                retry_base_secs: number(&get_env, "RETRY_BASE_SECS", 5u64)?,
                retry_max_secs: number(&get_env, "RETRY_MAX_SECS", 600u64)?,
                sweep_interval_secs: number(&get_env, "SWEEP_INTERVAL_SECS", 15u64)?,
                parse_timeout_secs: number(&get_env, "PARSE_TIMEOUT_SECS", 60u64)?,
                max_pdf_pages: number(&get_env, "MAX_PDF_PAGES", 500u32)?,
                max_extracted_chars: number(&get_env, "MAX_EXTRACTED_CHARS", 5_000_000usize)?,
                pdf_parser: text("PDF_PARSER", "builtin"),
                docling_base_url: text("DOCLING_BASE_URL", "http://127.0.0.1:5001"),
                docling_timeout_secs: number(&get_env, "DOCLING_TIMEOUT_SECS", 180u64)?,
                docling_do_ocr: boolean(&get_env, "DOCLING_DO_OCR", true)?,
                docling_force_ocr: boolean(&get_env, "DOCLING_FORCE_OCR", false)?,
                docling_table_mode: text("DOCLING_TABLE_MODE", "accurate"),
                docling_do_picture_classification: boolean(
                    &get_env,
                    "DOCLING_DO_PICTURE_CLASSIFICATION",
                    false,
                )?,
                docling_images_scale: number(&get_env, "DOCLING_IMAGES_SCALE", 2.0f64)?,
                docling_max_concurrency: number(&get_env, "DOCLING_MAX_CONCURRENCY", 2usize)?,
                docling_fallback_to_builtin: boolean(
                    &get_env,
                    "DOCLING_FALLBACK_TO_BUILTIN",
                    false,
                )?,
                vision_provider: text("VISION_PROVIDER", "disabled"),
                vision_model: get_env("VISION_MODEL").filter(|s| !s.trim().is_empty()),
                vision_api_key: get_env("VISION_API_KEY").filter(|s| !s.trim().is_empty()),
                vision_base_url: get_env("VISION_BASE_URL").filter(|s| !s.trim().is_empty()),
                vision_api_version: get_env("VISION_API_VERSION").filter(|s| !s.trim().is_empty()),
                vision_timeout_secs: number(&get_env, "VISION_TIMEOUT_SECS", 45u64)?,
                vision_max_output_tokens: number(&get_env, "VISION_MAX_OUTPUT_TOKENS", 600u32)?,
                vision_max_figures_per_doc: number(
                    &get_env,
                    "VISION_MAX_FIGURES_PER_DOC",
                    15usize,
                )?,
                vision_max_image_bytes: number(&get_env, "VISION_MAX_IMAGE_BYTES", 4_194_304usize)?,
                vision_concurrency: number(&get_env, "VISION_CONCURRENCY", 3usize)?,
                vision_detail: text("VISION_DETAIL", "auto"),
                vision_fail_open: boolean(&get_env, "VISION_FAIL_OPEN", true)?,
                chunk_target_tokens: {
                    let key = if get_env("CHUNK_TARGET_TOKENS").is_some() {
                        "CHUNK_TARGET_TOKENS"
                    } else {
                        "CHUNK_SIZE_TOKENS"
                    };
                    number(&get_env, key, 500usize)?
                },
                chunk_overlap_tokens: number(&get_env, "CHUNK_OVERLAP_TOKENS", 75usize)?,
                max_chunks_per_doc: number(&get_env, "MAX_CHUNKS_PER_DOC", 2000usize)?,
                embedding_provider: text("EMBEDDING_PROVIDER", "fake"),
                embedding_model: text("EMBEDDING_MODEL", "text-embedding-3-small"),
                embedding_dim: {
                    let key = if get_env("EMBEDDING_DIM").is_some() {
                        "EMBEDDING_DIM"
                    } else {
                        "EMBEDDING_DIMENSION"
                    };
                    number(&get_env, key, 1536usize)?
                },
                embedding_batch: {
                    let key = if get_env("EMBEDDING_BATCH").is_some() {
                        "EMBEDDING_BATCH"
                    } else {
                        "EMBEDDING_BATCH_SIZE"
                    };
                    number(&get_env, key, 32usize)?
                },
                embedding_timeout_secs: number(&get_env, "EMBEDDING_TIMEOUT_SECS", 30u64)?,
                embedding_api_key: get_env("EMBEDDING_API_KEY").filter(|s| !s.trim().is_empty()),
                embedding_base_url: get_env("EMBEDDING_BASE_URL").filter(|s| !s.trim().is_empty()),
                embedding_api_version: get_env("EMBEDDING_API_VERSION")
                    .filter(|s| !s.trim().is_empty()),
            },
            search: SearchConfig {
                vector_candidates: number(&get_env, "SEARCH_VECTOR_CANDIDATES", 30usize)?,
                lexical_candidates: number(&get_env, "SEARCH_LEXICAL_CANDIDATES", 30usize)?,
                rrf_k: number(&get_env, "SEARCH_RRF_K", 60u32)?,
                default_limit: number(&get_env, "SEARCH_DEFAULT_LIMIT", 10usize)?,
                max_limit: number(&get_env, "SEARCH_MAX_LIMIT", 50usize)?,
                ef_search: number(&get_env, "SEARCH_EF_SEARCH", 100usize)?,
                embed_timeout_ms: number(&get_env, "SEARCH_EMBED_TIMEOUT_MS", 3000u64)?,
                statement_timeout_ms: number(&get_env, "SEARCH_STATEMENT_TIMEOUT_MS", 5000u64)?,
                query_max_chars: number(&get_env, "SEARCH_QUERY_MAX_CHARS", 1000usize)?,
            },
            rag: {
                let provider = text("LLM_PROVIDER", "fake");
                let default_in = if provider == "openai" { 0.15 } else { 0.0 };
                let default_out = if provider == "openai" { 0.60 } else { 0.0 };
                let default_emb = if provider == "openai" { 0.02 } else { 0.0 };
                let default_verify = provider == "openai";
                RagConfig {
                    provider,
                    base_url: get_env("LLM_BASE_URL").filter(|s| !s.trim().is_empty()),
                    api_key: get_env("LLM_API_KEY").filter(|s| !s.trim().is_empty()),
                    api_version: get_env("LLM_API_VERSION").filter(|s| !s.trim().is_empty()),
                    model: text("LLM_MODEL", "gpt-4o-mini"),
                    question_max_chars: number(&get_env, "RAG_QUESTION_MAX_CHARS", 2000usize)?,
                    default_top_k: number(&get_env, "RAG_DEFAULT_TOP_K", 8usize)?,
                    max_top_k: number(&get_env, "RAG_MAX_TOP_K", 20usize)?,
                    max_context_tokens: number(&get_env, "RAG_MAX_CONTEXT_TOKENS", 3000usize)?,
                    max_output_tokens: number(&get_env, "RAG_MAX_OUTPUT_TOKENS", 1500u32)?,
                    history_max_tokens: number(&get_env, "RAG_HISTORY_MAX_TOKENS", 3000usize)?,
                    min_recent_messages: number(&get_env, "RAG_MIN_RECENT_MESSAGES", 6usize)?,
                    summary_max_tokens: number(&get_env, "RAG_SUMMARY_MAX_TOKENS", 500u32)?,
                    rewrite_max_tokens: number(&get_env, "RAG_REWRITE_MAX_TOKENS", 150u32)?,
                    verification_enabled: boolean(
                        &get_env,
                        "RAG_VERIFICATION_ENABLED",
                        default_verify,
                    )?,
                    temperature: match get_env("RAG_TEMPERATURE") {
                        None => Some(0.1f32),
                        Some(raw) => {
                            let trimmed = raw.trim();
                            if trimmed.is_empty() {
                                Some(0.1f32)
                            } else if trimmed.eq_ignore_ascii_case("default")
                                || trimmed.eq_ignore_ascii_case("none")
                            {
                                None
                            } else {
                                let v = trimmed.parse::<f32>().map_err(|e| {
                                    ConfigError::Validation(
                                        "RAG_TEMPERATURE".into(),
                                        format!("must be a float or 'default'/'none': {e}"),
                                    )
                                })?;
                                Some(v)
                            }
                        }
                    },
                    llm_timeout_secs: number(&get_env, "RAG_LLM_TIMEOUT_SECS", 25u64)?,
                    stream_ttft_timeout_secs: number(
                        &get_env,
                        "RAG_STREAM_TTFT_TIMEOUT_SECS",
                        15u64,
                    )?,
                    stream_idle_timeout_secs: number(
                        &get_env,
                        "RAG_STREAM_IDLE_TIMEOUT_SECS",
                        20u64,
                    )?,
                    stream_max_duration_secs: number(
                        &get_env,
                        "RAG_STREAM_MAX_DURATION_SECS",
                        120u64,
                    )?,
                    max_concurrent_streams: number(
                        &get_env,
                        "RAG_MAX_CONCURRENT_STREAMS",
                        64usize,
                    )?,
                    input_cost_per_1m_usd: number(
                        &get_env,
                        "RAG_INPUT_COST_PER_1M_USD",
                        default_in,
                    )?,
                    output_cost_per_1m_usd: number(
                        &get_env,
                        "RAG_OUTPUT_COST_PER_1M_USD",
                        default_out,
                    )?,
                    embed_cost_per_1m_usd: number(
                        &get_env,
                        "RAG_EMBED_COST_PER_1M_USD",
                        default_emb,
                    )?,
                }
            },
            rate_limit: RateLimitConfig {
                window_secs: number(&get_env, "TENANT_RATE_LIMIT_WINDOW_SECS", 60u64)?,
                upload_rpm: number(&get_env, "TENANT_RATE_LIMIT_UPLOAD_RPM", 30u32)?,
                search_rpm: number(&get_env, "TENANT_RATE_LIMIT_SEARCH_RPM", 120u32)?,
                rag_rpm: number(&get_env, "TENANT_RATE_LIMIT_RAG_RPM", 60u32)?,
                pro_multiplier: number(&get_env, "TENANT_RATE_LIMIT_PRO_MULTIPLIER", 5u32)?,
                enterprise_multiplier: number(
                    &get_env,
                    "TENANT_RATE_LIMIT_ENTERPRISE_MULTIPLIER",
                    20u32,
                )?,
                local_fallback_pct: number(
                    &get_env,
                    "TENANT_RATE_LIMIT_LOCAL_FALLBACK_PCT",
                    25u32,
                )?,
                max_local_buckets: number(
                    &get_env,
                    "TENANT_RATE_LIMIT_MAX_LOCAL_BUCKETS",
                    10_000usize,
                )?,
                rag_max_streams_per_tenant: number(&get_env, "RAG_MAX_STREAMS_PER_TENANT", 4usize)?,
            },
            quota: {
                let d = QuotaConfig::default();
                QuotaConfig {
                    free_max_documents: number(
                        &get_env,
                        "QUOTA_FREE_MAX_DOCUMENTS",
                        d.free_max_documents,
                    )?,
                    free_max_storage_bytes: number(
                        &get_env,
                        "QUOTA_FREE_MAX_STORAGE_BYTES",
                        d.free_max_storage_bytes,
                    )?,
                    free_max_monthly_tokens: number(
                        &get_env,
                        "QUOTA_FREE_MAX_MONTHLY_TOKENS",
                        d.free_max_monthly_tokens,
                    )?,
                    free_max_monthly_usd: number(
                        &get_env,
                        "QUOTA_FREE_MAX_MONTHLY_USD",
                        d.free_max_monthly_usd,
                    )?,
                    pro_max_documents: number(
                        &get_env,
                        "QUOTA_PRO_MAX_DOCUMENTS",
                        d.pro_max_documents,
                    )?,
                    pro_max_storage_bytes: number(
                        &get_env,
                        "QUOTA_PRO_MAX_STORAGE_BYTES",
                        d.pro_max_storage_bytes,
                    )?,
                    pro_max_monthly_tokens: number(
                        &get_env,
                        "QUOTA_PRO_MAX_MONTHLY_TOKENS",
                        d.pro_max_monthly_tokens,
                    )?,
                    pro_max_monthly_usd: number(
                        &get_env,
                        "QUOTA_PRO_MAX_MONTHLY_USD",
                        d.pro_max_monthly_usd,
                    )?,
                    enterprise_max_documents: number(
                        &get_env,
                        "QUOTA_ENTERPRISE_MAX_DOCUMENTS",
                        d.enterprise_max_documents,
                    )?,
                    enterprise_max_storage_bytes: number(
                        &get_env,
                        "QUOTA_ENTERPRISE_MAX_STORAGE_BYTES",
                        d.enterprise_max_storage_bytes,
                    )?,
                    enterprise_max_monthly_tokens: number(
                        &get_env,
                        "QUOTA_ENTERPRISE_MAX_MONTHLY_TOKENS",
                        d.enterprise_max_monthly_tokens,
                    )?,
                    enterprise_max_monthly_usd: number(
                        &get_env,
                        "QUOTA_ENTERPRISE_MAX_MONTHLY_USD",
                        d.enterprise_max_monthly_usd,
                    )?,
                }
            },
            cache: {
                let emb_provider = text("EMBEDDING_PROVIDER", "fake");
                let embedding_enabled = match get_env("CACHE_EMBEDDING_ENABLED") {
                    None => emb_provider != "fake",
                    Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                        "true" | "1" | "yes" => true,
                        "false" | "0" | "no" => false,
                        _ => {
                            return Err(ConfigError::Validation(
                                "CACHE_EMBEDDING_ENABLED".into(),
                                "must be a boolean ('true'/'false' or '1'/'0')".into(),
                            ));
                        }
                    },
                };
                CacheConfig {
                    embedding_enabled,
                    embedding_ttl_secs: number(&get_env, "CACHE_EMBEDDING_TTL_SECS", 1800u64)?,
                    redis_timeout_ms: number(&get_env, "CACHE_REDIS_TIMEOUT_MS", 100u64)?,
                }
            },
            telemetry: TelemetryConfig {
                service_name: text("OTEL_SERVICE_NAME", "tenant-saas"),
                otlp_endpoint: get_env("OTEL_EXPORTER_OTLP_ENDPOINT")
                    .filter(|s| !s.trim().is_empty()),
                metrics_auth_token: get_env("METRICS_AUTH_TOKEN").filter(|s| !s.trim().is_empty()),
                worker_metrics_port: match get_env("WORKER_METRICS_PORT")
                    .filter(|s| !s.trim().is_empty())
                {
                    None => None,
                    Some(raw) => Some(raw.parse::<u16>().map_err(|_| {
                        ConfigError::Validation(
                            "WORKER_METRICS_PORT".into(),
                            "must be a valid port number".into(),
                        )
                    })?),
                },
            },
            shutdown: {
                let app_env = text("APP_ENV", "development");
                let default_drain = if app_env == "development" { 0u64 } else { 5u64 };
                ShutdownConfig {
                    readiness_drain_secs: number(
                        &get_env,
                        "SHUTDOWN_READINESS_DRAIN_SECS",
                        default_drain,
                    )?,
                    grace_secs: number(&get_env, "SHUTDOWN_GRACE_SECS", 15u64)?,
                }
            },
        };

        config.validate()?;
        Ok(config)
    }

    /// Fails fast on unsafe values.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.app.env == "production" {
            if let Some(key) = self.app.admin_api_key.as_deref() {
                if key.len() < 16 {
                    return Err(ConfigError::Validation(
                        "app.admin_api_key".into(),
                        "must be at least 16 characters long in production".into(),
                    ));
                }
            }
        }
        if self.database.url.trim().is_empty() {
            return Err(ConfigError::Validation(
                "database.url".into(),
                "must not be empty".into(),
            ));
        }
        if self.database.max_connections == 0 {
            return Err(ConfigError::Validation(
                "database.max_connections".into(),
                "must be greater than 0".into(),
            ));
        }
        if self.auth.jwt_secret.len() < 32 {
            return Err(ConfigError::Validation(
                "auth.jwt_secret".into(),
                "must be at least 32 characters long".into(),
            ));
        }
        let positive: [(&str, u64); 8] = [
            ("auth.jwt_expiry_secs", self.auth.jwt_expiry_secs),
            (
                "auth.refresh_token_ttl_secs",
                self.auth.refresh_token_ttl_secs,
            ),
            ("auth.argon2_memory_kib", self.auth.argon2_memory_kib.into()),
            ("auth.argon2_iterations", self.auth.argon2_iterations.into()),
            (
                "auth.argon2_parallelism",
                self.auth.argon2_parallelism.into(),
            ),
            (
                "auth.max_concurrent_hashes",
                self.auth.max_concurrent_hashes as u64,
            ),
            (
                "auth.rate_limit_window_secs",
                self.auth.rate_limit_window_secs,
            ),
            ("auth.rate_limit_per_ip", self.auth.rate_limit_per_ip.into()),
        ];
        for (field, value) in positive {
            if value == 0 {
                return Err(ConfigError::Validation(
                    field.into(),
                    "must be greater than 0".into(),
                ));
            }
        }
        if self.auth.rate_limit_per_email == 0 {
            return Err(ConfigError::Validation(
                "auth.rate_limit_per_email".into(),
                "must be greater than 0".into(),
            ));
        }
        if self.auth.trusted_proxy_hops > 10 {
            return Err(ConfigError::Validation(
                "auth.trusted_proxy_hops".into(),
                "must be between 0 and 10".into(),
            ));
        }
        if self.auth.jwt_issuer.trim().is_empty() || self.auth.jwt_audience.trim().is_empty() {
            return Err(ConfigError::Validation(
                "auth.jwt_issuer/jwt_audience".into(),
                "must not be empty".into(),
            ));
        }
        if let Some(origin) = self.auth.cookie_allowed_origin.as_deref() {
            if !is_valid_http_origin(origin) {
                return Err(ConfigError::Validation(
                    "auth.cookie_allowed_origin".into(),
                    "must be a valid http:// or https:// origin with no path, query, or userinfo"
                        .into(),
                ));
            }
        }
        // --- storage ---
        match self.storage.backend.as_str() {
            "s3" | "local" | "memory" => {}
            other => {
                return Err(ConfigError::Validation(
                    "storage.backend".into(),
                    format!("must be one of s3, local, memory; got '{other}'"),
                ));
            }
        }
        if self.storage.backend == "local" && self.storage.local_path.trim().is_empty() {
            return Err(ConfigError::Validation(
                "storage.local_path".into(),
                "must not be empty when backend is local".into(),
            ));
        }
        const MIN_PART: usize = 5 * 1024 * 1024; // 5 MiB
        const MAX_PART: usize = 64 * 1024 * 1024; // 64 MiB
        if self.storage.part_size_bytes < MIN_PART || self.storage.part_size_bytes > MAX_PART {
            return Err(ConfigError::Validation(
                "storage.part_size_bytes".into(),
                "must be between 5 MiB (5242880) and 64 MiB (67108864)".into(),
            ));
        }
        if self.storage.max_upload_bytes == 0 || self.storage.max_upload_bytes > 104_857_600 {
            return Err(ConfigError::Validation(
                "storage.max_upload_bytes".into(),
                "must be between 1 and 104857600 (100 MiB)".into(),
            ));
        }
        if self.storage.orphan_retention_secs == 0 {
            return Err(ConfigError::Validation(
                "storage.orphan_retention_secs".into(),
                "must be greater than 0".into(),
            ));
        }
        self.ingestion.validate()?;
        if self.app.env == "production" && self.ingestion.vision_provider == "fake" {
            return Err(ConfigError::Validation(
                "ingestion.vision_provider".into(),
                "VISION_PROVIDER=fake is not allowed when APP_ENV=production".into(),
            ));
        }
        if self.ingestion.vision_provider == "openai" {
            let effective_key = self
                .ingestion
                .vision_api_key
                .as_deref()
                .or(self.rag.api_key.as_deref())
                .map(str::trim)
                .unwrap_or("");
            if effective_key.is_empty() {
                return Err(ConfigError::Validation(
                    "ingestion.vision_api_key".into(),
                    "VISION_API_KEY (or LLM_API_KEY) is required when VISION_PROVIDER=openai"
                        .into(),
                ));
            }
        }
        self.search.validate()?;
        self.rag.validate(self.search.max_limit)?;
        self.rate_limit.validate()?;
        self.quota.validate()?;
        self.cache.validate()?;
        self.telemetry.validate()?;
        self.shutdown.validate()?;
        Ok(())
    }
}

fn is_valid_http_base_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    if rest.is_empty()
        || rest.contains(['?', '#', '@'])
        || rest
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return false;
    }
    if let Some(ipv6_rest) = authority.strip_prefix('[') {
        let Some((addr, port_part)) = ipv6_rest.split_once(']') else {
            return false;
        };
        if addr.is_empty() {
            return false;
        }
        return match port_part {
            "" => true,
            p => p
                .strip_prefix(':')
                .and_then(|port| port.parse::<u16>().ok())
                .is_some_and(|port| port > 0),
        };
    }
    match authority.split_once(':') {
        None => true,
        Some((host, port)) => !host.is_empty() && port.parse::<u16>().is_ok_and(|value| value > 0),
    }
}

fn is_valid_http_origin(origin: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@'])
        || authority
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return false;
    }
    if let Some(ipv6_rest) = authority.strip_prefix('[') {
        let Some((addr, port_part)) = ipv6_rest.split_once(']') else {
            return false;
        };
        if addr.is_empty() {
            return false;
        }
        return match port_part {
            "" => true,
            p => p
                .strip_prefix(':')
                .and_then(|port| port.parse::<u16>().ok())
                .is_some_and(|port| port > 0),
        };
    }
    match authority.split_once(':') {
        None => true,
        Some((host, port)) => !host.is_empty() && port.parse::<u16>().is_ok_and(|value| value > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn mock_env() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            (
                "DATABASE_URL",
                "postgres://app_runtime:runtime_password@localhost:5432/tenant_saas",
            ),
            (
                "DATABASE_MIGRATION_URL",
                "postgres://db_owner:owner_password@localhost:5432/tenant_saas",
            ),
            ("OBJECT_STORAGE_ACCESS_KEY", "minioadmin"),
            ("OBJECT_STORAGE_SECRET_KEY", "minioadmin"),
            ("JWT_SECRET", "1234567890123456789012345678901234567890"),
        ])
    }

    fn load(env: &HashMap<&str, &str>) -> Result<AppConfig, ConfigError> {
        AppConfig::load_from_env_getter(|key| env.get(key).map(|s| s.to_string()))
    }

    #[test]
    fn loads_successfully_with_standard_env_vars() {
        let cfg = load(&mock_env()).unwrap();

        assert_eq!(cfg.app.env, "development");
        assert_eq!(cfg.app.port, 8080);
        assert_eq!(
            cfg.database.url,
            "postgres://app_runtime:runtime_password@localhost:5432/tenant_saas"
        );
        assert_eq!(
            cfg.database.migration_url.as_deref(),
            Some("postgres://db_owner:owner_password@localhost:5432/tenant_saas")
        );
        assert_eq!(cfg.database.max_connections, 10);
        assert_eq!(cfg.storage.endpoint, "http://localhost:9000");
        assert_eq!(cfg.storage.backend, "s3");
        assert_eq!(cfg.storage.access_key.as_deref(), Some("minioadmin"));
        assert_eq!(cfg.storage.max_upload_bytes, 20_971_520);
        assert_eq!(cfg.storage.part_size_bytes, 8_388_608);
        assert_eq!(cfg.storage.orphan_retention_secs, 86400);
        assert_eq!(cfg.auth.jwt_expiry_secs, 900);
        assert_eq!(cfg.auth.jwt_issuer, "tenant-saas");
        assert_eq!(cfg.auth.jwt_audience, "tenant-saas-api");
        assert_eq!(cfg.auth.refresh_token_ttl_secs, 1_209_600);
        assert!(!cfg.auth.cookie_secure);
        assert_eq!(cfg.auth.cookie_allowed_origin, None);
        assert_eq!(cfg.auth.argon2_memory_kib, 19_456);
        assert_eq!(cfg.auth.argon2_iterations, 2);
        assert_eq!(cfg.auth.argon2_parallelism, 1);
        assert_eq!(cfg.auth.max_concurrent_hashes, 4);
        assert_eq!(cfg.auth.rate_limit_per_ip, 10);
        assert_eq!(cfg.auth.rate_limit_per_email, 5);
        assert_eq!(cfg.auth.trusted_proxy_hops, 0);

        // Ingestion defaults
        assert_eq!(cfg.ingestion.stream, "ingestion:events");
        assert_eq!(cfg.ingestion.group, "ingestion-workers");
        assert_eq!(cfg.ingestion.outbox_poll_ms, 200);
        assert_eq!(cfg.ingestion.outbox_batch, 50);
        assert_eq!(cfg.ingestion.outbox_claim_secs, 30);
        assert_eq!(cfg.ingestion.worker_concurrency, 4);
        assert_eq!(cfg.ingestion.job_lease_secs, 300);
        assert_eq!(cfg.ingestion.job_max_attempts, 5);
        assert_eq!(cfg.ingestion.retry_base_secs, 5);
        assert_eq!(cfg.ingestion.retry_max_secs, 600);
        assert_eq!(cfg.ingestion.sweep_interval_secs, 15);
        assert_eq!(cfg.ingestion.parse_timeout_secs, 60);
        assert_eq!(cfg.ingestion.max_pdf_pages, 500);
        assert_eq!(cfg.ingestion.max_extracted_chars, 5_000_000);
        assert_eq!(cfg.ingestion.chunk_target_tokens, 500);
        assert_eq!(cfg.ingestion.chunk_overlap_tokens, 75);
        assert_eq!(cfg.ingestion.max_chunks_per_doc, 2000);
        assert_eq!(cfg.ingestion.embedding_provider, "fake");
        assert_eq!(cfg.ingestion.embedding_model, "text-embedding-3-small");
        assert_eq!(cfg.ingestion.embedding_dim, 1536);
        assert_eq!(cfg.ingestion.embedding_batch, 32);
        assert_eq!(cfg.ingestion.embedding_timeout_secs, 30);
        assert_eq!(cfg.ingestion.embedding_api_key, None);
        assert_eq!(cfg.ingestion.embedding_base_url, None);
    }

    #[test]
    fn auth_overrides_are_applied() {
        let mut env = mock_env();
        env.insert("JWT_ISSUER", "other");
        env.insert("JWT_EXPIRY_SECS", "60");
        env.insert("ARGON2_ITERATIONS", "3");

        let cfg = load(&env).unwrap();

        assert_eq!(cfg.auth.jwt_issuer, "other");
        assert_eq!(cfg.auth.jwt_expiry_secs, 60);
        assert_eq!(cfg.auth.argon2_iterations, 3);
    }

    #[test]
    fn fails_when_max_concurrent_hashes_is_zero() {
        let mut env = mock_env();
        env.insert("AUTH_MAX_CONCURRENT_HASHES", "0");

        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "auth.max_concurrent_hashes")
        );
    }

    #[test]
    fn custom_env_overrides_defaults() {
        let mut env = mock_env();
        env.insert("APP_PORT", "9090");
        env.insert("APP_ENV", "production");
        env.insert("AUTH_COOKIE_ALLOWED_ORIGIN", "https://app.example.com");
        env.insert("DATABASE_MAX_CONNECTIONS", "25");

        let cfg = load(&env).unwrap();

        assert_eq!(cfg.app.port, 9090);
        assert_eq!(cfg.app.env, "production");
        assert!(cfg.auth.cookie_secure);
        assert_eq!(
            cfg.auth.cookie_allowed_origin.as_deref(),
            Some("https://app.example.com")
        );
        assert_eq!(cfg.database.max_connections, 25);
    }

    #[test]
    fn auth_cookie_secure_can_be_overridden_in_production() {
        let mut env = mock_env();
        env.insert("APP_ENV", "production");
        env.insert("AUTH_COOKIE_SECURE", "false");

        assert!(!load(&env).unwrap().auth.cookie_secure);

        env.insert("AUTH_COOKIE_SECURE", "FALSE");
        assert!(!load(&env).unwrap().auth.cookie_secure);

        env.insert("AUTH_COOKIE_SECURE", "   ");
        assert!(load(&env).unwrap().auth.cookie_secure);
    }

    #[test]
    fn auth_cookie_config_rejects_invalid_values() {
        let mut env = mock_env();
        env.insert("AUTH_COOKIE_SECURE", "maybe");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "AUTH_COOKIE_SECURE")
        );

        let mut env = mock_env();
        env.insert("AUTH_COOKIE_ALLOWED_ORIGIN", "   ");
        assert_eq!(load(&env).unwrap().auth.cookie_allowed_origin, None);

        for invalid in [
            "app.example.com",
            "ftp://app.example.com",
            "https://user@app.example.com",
            "https://app.example.com/path",
            "https://app.example.com?a=1",
            "https://app.example.com#frag",
            "https://",
            "https://app.example.com:0",
            "https://app.example.com:notaport",
        ] {
            let mut env = mock_env();
            env.insert("AUTH_COOKIE_ALLOWED_ORIGIN", invalid);
            assert!(
                matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "auth.cookie_allowed_origin"),
                "expected {invalid:?} to fail validation"
            );
        }

        for valid in [
            "https://app.example.com",
            "https://app.example.com/",
            "http://localhost:5173",
            "http://[::1]:5173",
        ] {
            let mut env = mock_env();
            env.insert("AUTH_COOKIE_ALLOWED_ORIGIN", valid);
            assert_eq!(
                load(&env).unwrap().auth.cookie_allowed_origin.as_deref(),
                Some(valid)
            );
        }
    }

    #[test]
    fn fails_when_database_url_is_missing() {
        let mut env = mock_env();
        env.remove("DATABASE_URL");

        assert!(matches!(load(&env), Err(ConfigError::Missing(k)) if k == "DATABASE_URL"));
    }

    #[test]
    fn fails_when_port_is_not_a_number() {
        let mut env = mock_env();
        env.insert("APP_PORT", "abc");

        assert!(matches!(load(&env), Err(ConfigError::Validation(k, _)) if k == "APP_PORT"));
    }

    #[test]
    fn fails_when_jwt_secret_is_too_short() {
        let mut env = mock_env();
        env.insert("JWT_SECRET", "short_secret");

        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "auth.jwt_secret"));
    }

    #[test]
    fn fails_when_max_connections_is_zero() {
        let mut env = mock_env();
        env.insert("DATABASE_MAX_CONNECTIONS", "0");

        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "database.max_connections")
        );
    }

    #[test]
    fn fails_when_trusted_proxy_hops_exceeds_10() {
        let mut env = mock_env();
        env.insert("AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS", "11");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "auth.trusted_proxy_hops")
        );
    }

    #[test]
    fn memory_backend_does_not_require_storage_keys() {
        let mut env = mock_env();
        env.remove("OBJECT_STORAGE_ACCESS_KEY");
        env.remove("OBJECT_STORAGE_SECRET_KEY");
        env.insert("OBJECT_STORAGE_BACKEND", "memory");
        let cfg = load(&env).unwrap();
        assert_eq!(cfg.storage.backend, "memory");
        assert!(cfg.storage.access_key.is_none());
    }

    #[test]
    fn invalid_storage_backend_fails_validation() {
        let mut env = mock_env();
        env.insert("OBJECT_STORAGE_BACKEND", "gcs");
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "storage.backend"));
    }

    #[test]
    fn part_size_below_5mib_fails_validation() {
        let mut env = mock_env();
        env.insert("OBJECT_STORAGE_PART_SIZE_BYTES", "1024");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "storage.part_size_bytes")
        );
    }

    #[test]
    fn ingestion_overrides_are_applied() {
        let mut env = mock_env();
        env.insert("INGEST_STREAM", "custom:stream");
        env.insert("INGEST_GROUP", "custom-group");
        env.insert("OUTBOX_POLL_MS", "500");
        env.insert("OUTBOX_BATCH", "100");
        env.insert("OUTBOX_CLAIM_SECS", "45");
        env.insert("WORKER_CONCURRENCY", "8");
        env.insert("JOB_LEASE_SECS", "600");
        env.insert("JOB_MAX_ATTEMPTS", "10");
        env.insert("RETRY_BASE_SECS", "10");
        env.insert("RETRY_MAX_SECS", "1200");
        env.insert("SWEEP_INTERVAL_SECS", "30");
        env.insert("PARSE_TIMEOUT_SECS", "120");
        env.insert("MAX_PDF_PAGES", "200");
        env.insert("MAX_EXTRACTED_CHARS", "1000000");
        env.insert("CHUNK_TARGET_TOKENS", "400");
        env.insert("CHUNK_OVERLAP_TOKENS", "50");
        env.insert("MAX_CHUNKS_PER_DOC", "1000");
        env.insert("EMBEDDING_PROVIDER", "openai");
        env.insert("EMBEDDING_MODEL", "custom-embedding-model");
        env.insert("EMBEDDING_DIM", "1536");
        env.insert("EMBEDDING_BATCH", "64");
        env.insert("EMBEDDING_TIMEOUT_SECS", "45");
        env.insert("EMBEDDING_API_KEY", "sk-test-key-12345");
        env.insert("EMBEDDING_BASE_URL", "https://api.openai.com/v1");

        let cfg = load(&env).unwrap();
        assert_eq!(cfg.ingestion.stream, "custom:stream");
        assert_eq!(cfg.ingestion.group, "custom-group");
        assert_eq!(cfg.ingestion.outbox_poll_ms, 500);
        assert_eq!(cfg.ingestion.outbox_batch, 100);
        assert_eq!(cfg.ingestion.outbox_claim_secs, 45);
        assert_eq!(cfg.ingestion.worker_concurrency, 8);
        assert_eq!(cfg.ingestion.job_lease_secs, 600);
        assert_eq!(cfg.ingestion.job_max_attempts, 10);
        assert_eq!(cfg.ingestion.retry_base_secs, 10);
        assert_eq!(cfg.ingestion.retry_max_secs, 1200);
        assert_eq!(cfg.ingestion.sweep_interval_secs, 30);
        assert_eq!(cfg.ingestion.parse_timeout_secs, 120);
        assert_eq!(cfg.ingestion.max_pdf_pages, 200);
        assert_eq!(cfg.ingestion.max_extracted_chars, 1_000_000);
        assert_eq!(cfg.ingestion.chunk_target_tokens, 400);
        assert_eq!(cfg.ingestion.chunk_overlap_tokens, 50);
        assert_eq!(cfg.ingestion.max_chunks_per_doc, 1000);
        assert_eq!(cfg.ingestion.embedding_provider, "openai");
        assert_eq!(cfg.ingestion.embedding_model, "custom-embedding-model");
        assert_eq!(cfg.ingestion.embedding_dim, 1536);
        assert_eq!(cfg.ingestion.embedding_batch, 64);
        assert_eq!(cfg.ingestion.embedding_timeout_secs, 45);
        assert_eq!(
            cfg.ingestion.embedding_api_key.as_deref(),
            Some("sk-test-key-12345")
        );
        assert_eq!(
            cfg.ingestion.embedding_base_url.as_deref(),
            Some("https://api.openai.com/v1")
        );
    }

    #[test]
    fn ingestion_alias_env_vars_work() {
        let mut env = mock_env();
        env.insert("CHUNK_SIZE_TOKENS", "450");
        env.insert("EMBEDDING_DIMENSION", "1536");
        env.insert("EMBEDDING_BATCH_SIZE", "16");

        let cfg = load(&env).unwrap();
        assert_eq!(cfg.ingestion.chunk_target_tokens, 450);
        assert_eq!(cfg.ingestion.embedding_dim, 1536);
        assert_eq!(cfg.ingestion.embedding_batch, 16);
    }

    #[test]
    fn fails_when_chunk_overlap_not_less_than_target() {
        let mut env = mock_env();
        env.insert("CHUNK_TARGET_TOKENS", "500");
        env.insert("CHUNK_OVERLAP_TOKENS", "500");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.chunk_overlap_tokens")
        );

        let mut env2 = mock_env();
        env2.insert("CHUNK_TARGET_TOKENS", "500");
        env2.insert("CHUNK_OVERLAP_TOKENS", "600");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "ingestion.chunk_overlap_tokens")
        );
    }

    #[test]
    fn fails_when_embedding_dim_is_zero() {
        let mut env = mock_env();
        env.insert("EMBEDDING_DIM", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, msg)) if f == "ingestion.embedding_dim" && msg.contains("greater than 0"))
        );
    }

    #[test]
    fn fails_when_embedding_dim_is_not_1536() {
        let mut env = mock_env();
        env.insert("EMBEDDING_DIM", "768");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, msg)) if f == "ingestion.embedding_dim" && msg.contains("1536"))
        );
    }

    #[test]
    fn fails_when_job_lease_not_greater_than_outbox_claim() {
        let mut env = mock_env();
        env.insert("OUTBOX_CLAIM_SECS", "30");
        env.insert("JOB_LEASE_SECS", "30");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.job_lease_secs")
        );

        let mut env2 = mock_env();
        env2.insert("OUTBOX_CLAIM_SECS", "50");
        env2.insert("JOB_LEASE_SECS", "30");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "ingestion.job_lease_secs")
        );
    }

    #[test]
    fn fails_when_embedding_provider_is_invalid() {
        let mut env = mock_env();
        env.insert("EMBEDDING_PROVIDER", "cohere");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.embedding_provider")
        );
    }

    #[test]
    fn fails_when_openai_provider_has_no_api_key() {
        let mut env = mock_env();
        env.insert("EMBEDDING_PROVIDER", "openai");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.embedding_api_key")
        );

        // A whitespace-only key is treated as missing.
        let mut env2 = mock_env();
        env2.insert("EMBEDDING_PROVIDER", "openai");
        env2.insert("EMBEDDING_API_KEY", "   ");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "ingestion.embedding_api_key")
        );
    }

    #[test]
    fn fake_provider_needs_no_api_key() {
        let mut env = mock_env();
        env.insert("EMBEDDING_PROVIDER", "fake");
        assert!(load(&env).is_ok());
    }

    #[test]
    fn fails_when_retry_max_less_than_retry_base() {
        let mut env = mock_env();
        env.insert("RETRY_BASE_SECS", "10");
        env.insert("RETRY_MAX_SECS", "5");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.retry_max_secs")
        );
    }

    #[test]
    fn fails_when_worker_concurrency_is_zero() {
        let mut env = mock_env();
        env.insert("WORKER_CONCURRENCY", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.worker_concurrency")
        );
    }

    #[test]
    fn fails_when_ingestion_stream_or_group_is_empty() {
        let mut env = mock_env();
        env.insert("INGEST_STREAM", "   ");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "ingestion.stream")
        );

        let mut env2 = mock_env();
        env2.insert("INGEST_GROUP", "   ");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "ingestion.group")
        );
    }

    #[test]
    fn search_defaults_are_valid() {
        let env = mock_env();
        let cfg = load(&env).unwrap();
        assert_eq!(cfg.search, SearchConfig::default());
        assert_eq!(cfg.search.vector_candidates, 30);
        assert_eq!(cfg.search.lexical_candidates, 30);
        assert_eq!(cfg.search.rrf_k, 60);
        assert_eq!(cfg.search.default_limit, 10);
        assert_eq!(cfg.search.max_limit, 50);
        assert_eq!(cfg.search.ef_search, 100);
        assert_eq!(cfg.search.embed_timeout_ms, 3000);
        assert_eq!(cfg.search.statement_timeout_ms, 5000);
        assert_eq!(cfg.search.query_max_chars, 1000);
    }

    #[test]
    fn search_overrides_are_applied() {
        let mut env = mock_env();
        env.insert("SEARCH_VECTOR_CANDIDATES", "40");
        env.insert("SEARCH_LEXICAL_CANDIDATES", "45");
        env.insert("SEARCH_RRF_K", "80");
        env.insert("SEARCH_DEFAULT_LIMIT", "20");
        env.insert("SEARCH_MAX_LIMIT", "70");
        env.insert("SEARCH_EF_SEARCH", "120");
        env.insert("SEARCH_EMBED_TIMEOUT_MS", "4000");
        env.insert("SEARCH_STATEMENT_TIMEOUT_MS", "8000");
        env.insert("SEARCH_QUERY_MAX_CHARS", "2000");

        let cfg = load(&env).unwrap();
        assert_eq!(cfg.search.vector_candidates, 40);
        assert_eq!(cfg.search.lexical_candidates, 45);
        assert_eq!(cfg.search.rrf_k, 80);
        assert_eq!(cfg.search.default_limit, 20);
        assert_eq!(cfg.search.max_limit, 70);
        assert_eq!(cfg.search.ef_search, 120);
        assert_eq!(cfg.search.embed_timeout_ms, 4000);
        assert_eq!(cfg.search.statement_timeout_ms, 8000);
        assert_eq!(cfg.search.query_max_chars, 2000);
    }

    #[test]
    fn fails_when_search_vector_candidates_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_VECTOR_CANDIDATES", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.vector_candidates")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_VECTOR_CANDIDATES", "201");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.vector_candidates")
        );
    }

    #[test]
    fn fails_when_search_lexical_candidates_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_LEXICAL_CANDIDATES", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.lexical_candidates")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_LEXICAL_CANDIDATES", "201");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.lexical_candidates")
        );
    }

    #[test]
    fn fails_when_search_rrf_k_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_RRF_K", "0");
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.rrf_k"));

        let mut env2 = mock_env();
        env2.insert("SEARCH_RRF_K", "1001");
        assert!(matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.rrf_k"));
    }

    #[test]
    fn fails_when_search_max_limit_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_MAX_LIMIT", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.max_limit")
        );

        // default candidates: 30 + 30 = 60; 61 exceeds it
        let mut env2 = mock_env();
        env2.insert("SEARCH_MAX_LIMIT", "61");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.max_limit")
        );
    }

    #[test]
    fn fails_when_search_default_limit_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_DEFAULT_LIMIT", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.default_limit")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_DEFAULT_LIMIT", "51"); // max_limit is 50
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.default_limit")
        );
    }

    #[test]
    fn fails_when_search_ef_search_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_VECTOR_CANDIDATES", "50");
        env.insert("SEARCH_EF_SEARCH", "49"); // must be >= vector_candidates
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.ef_search")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_EF_SEARCH", "1001");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.ef_search")
        );
    }

    #[test]
    fn fails_when_search_embed_timeout_ms_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_EMBED_TIMEOUT_MS", "99");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.embed_timeout_ms")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_EMBED_TIMEOUT_MS", "30001");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.embed_timeout_ms")
        );
    }

    #[test]
    fn fails_when_search_statement_timeout_ms_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_STATEMENT_TIMEOUT_MS", "99");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.statement_timeout_ms")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_STATEMENT_TIMEOUT_MS", "60001");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.statement_timeout_ms")
        );
    }

    #[test]
    fn fails_when_search_query_max_chars_out_of_range() {
        let mut env = mock_env();
        env.insert("SEARCH_QUERY_MAX_CHARS", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "search.query_max_chars")
        );

        let mut env2 = mock_env();
        env2.insert("SEARCH_QUERY_MAX_CHARS", "8001");
        assert!(
            matches!(load(&env2), Err(ConfigError::Validation(f, _)) if f == "search.query_max_chars")
        );
    }

    #[test]
    fn rag_defaults_are_valid_and_debug_redacts_api_key() {
        let cfg = load(&mock_env()).unwrap();
        assert_eq!(cfg.rag, RagConfig::default());

        let mut env = mock_env();
        env.insert("LLM_PROVIDER", "openai");
        env.insert("LLM_API_KEY", "sk-super-secret-value");
        let cfg = load(&env).unwrap();
        assert_eq!(cfg.rag.provider, "openai");
        assert!((cfg.rag.input_cost_per_1m_usd - 0.15).abs() < 1e-9);
        let debug = format!("{:?}", cfg.rag);
        assert!(debug.contains("[REDACTED]"), "{debug}");
        assert!(!debug.contains("sk-super-secret-value"), "{debug}");
    }

    #[test]
    fn rag_validation_rejects_bad_values() {
        let mut env = mock_env();
        env.insert("LLM_PROVIDER", "openai");
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.api_key"));

        let mut env = mock_env();
        env.insert("LLM_PROVIDER", "bogus");
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.provider"));

        let mut env = mock_env();
        env.insert("RAG_MAX_TOP_K", "51"); // exceeds search.max_limit = 50
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.max_top_k"));

        let mut env = mock_env();
        env.insert("RAG_DEFAULT_TOP_K", "21");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.default_top_k")
        );

        let mut env = mock_env();
        env.insert("RAG_TEMPERATURE", "default");
        let cfg = load(&env).unwrap();
        assert_eq!(cfg.rag.temperature, None);

        let mut env = mock_env();
        env.insert("RAG_TEMPERATURE", "1.5");
        assert!(matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.temperature"));

        let mut env = mock_env();
        env.insert("RAG_MAX_CONTEXT_TOKENS", "100");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.max_context_tokens")
        );

        let mut env = mock_env();
        env.insert("RAG_HISTORY_MAX_TOKENS", "400");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.history_max_tokens")
        );

        let mut env = mock_env();
        env.insert("RAG_MIN_RECENT_MESSAGES", "1");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.min_recent_messages")
        );

        let mut env = mock_env();
        env.insert("RAG_SUMMARY_MAX_TOKENS", "100");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.summary_max_tokens")
        );

        let mut env = mock_env();
        env.insert("RAG_REWRITE_MAX_TOKENS", "40");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rag.rewrite_max_tokens")
        );
    }

    #[test]
    fn phase7_defaults_and_overrides_load_correctly() {
        let cfg = load(&mock_env()).unwrap();
        assert_eq!(cfg.rate_limit, RateLimitConfig::default());
        assert_eq!(cfg.quota, QuotaConfig::default());
        assert_eq!(cfg.cache, CacheConfig::default());
        assert_eq!(cfg.telemetry, TelemetryConfig::default());
        assert_eq!(cfg.shutdown, ShutdownConfig::default());
        assert!(!cfg.cache.embedding_enabled);

        let mut env = mock_env();
        env.insert("APP_ENV", "production");
        env.insert("EMBEDDING_PROVIDER", "openai");
        env.insert("EMBEDDING_API_KEY", "sk-test");
        env.insert("TENANT_RATE_LIMIT_UPLOAD_RPM", "15");
        env.insert("TENANT_RATE_LIMIT_LOCAL_FALLBACK_PCT", "30");
        env.insert("RAG_MAX_STREAMS_PER_TENANT", "6");
        env.insert("QUOTA_FREE_MAX_DOCUMENTS", "10");
        env.insert("QUOTA_FREE_MAX_MONTHLY_USD", "25.5");
        env.insert("CACHE_EMBEDDING_TTL_SECS", "900");
        env.insert("OTEL_EXPORTER_OTLP_ENDPOINT", "http://localhost:4317");
        env.insert("METRICS_AUTH_TOKEN", "secret-scrape-token");
        env.insert("WORKER_METRICS_PORT", "9091");
        env.insert("SHUTDOWN_GRACE_SECS", "20");

        let cfg = load(&env).unwrap();
        assert!(cfg.cache.embedding_enabled);
        assert_eq!(cfg.cache.embedding_ttl_secs, 900);
        assert_eq!(cfg.rate_limit.upload_rpm, 15);
        assert_eq!(cfg.rate_limit.local_fallback_pct, 30);
        assert_eq!(cfg.rate_limit.rag_max_streams_per_tenant, 6);
        assert_eq!(cfg.quota.free_max_documents, 10);
        assert!((cfg.quota.free_max_monthly_usd - 25.5).abs() < 1e-9);
        assert_eq!(cfg.shutdown.readiness_drain_secs, 5);
        assert_eq!(cfg.shutdown.grace_secs, 20);
        assert_eq!(cfg.telemetry.worker_metrics_port, Some(9091));

        let debug = format!("{:?}", cfg.telemetry);
        assert!(debug.contains("[REDACTED]"), "{debug}");
        assert!(!debug.contains("secret-scrape-token"), "{debug}");
    }

    #[test]
    fn phase7_validation_rejects_bad_values() {
        let mut env = mock_env();
        env.insert("TENANT_RATE_LIMIT_LOCAL_FALLBACK_PCT", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "rate_limit.local_fallback_pct")
        );

        let mut env = mock_env();
        env.insert("QUOTA_FREE_MAX_DOCUMENTS", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "quota.free_max_documents")
        );

        let mut env = mock_env();
        env.insert("QUOTA_FREE_MAX_MONTHLY_USD", "-1.0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "quota.free_max_monthly_usd")
        );

        let mut env = mock_env();
        env.insert("CACHE_EMBEDDING_ENABLED", "maybe");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "CACHE_EMBEDDING_ENABLED")
        );

        let mut env = mock_env();
        env.insert("SHUTDOWN_GRACE_SECS", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "shutdown.grace_secs")
        );

        let mut env = mock_env();
        env.insert("WORKER_METRICS_PORT", "0");
        assert!(
            matches!(load(&env), Err(ConfigError::Validation(f, _)) if f == "telemetry.worker_metrics_port")
        );
    }

    #[test]
    fn docling_and_vision_config_validation() {
        let cfg = load(&mock_env()).unwrap();
        assert_eq!(cfg.ingestion.pdf_parser, "builtin");
        assert_eq!(cfg.ingestion.docling_base_url, "http://127.0.0.1:5001");
        assert_eq!(cfg.ingestion.docling_table_mode, "accurate");
        assert_eq!(cfg.ingestion.docling_max_concurrency, 2);
        assert_eq!(cfg.ingestion.vision_provider, "disabled");
        assert!(cfg.ingestion.vision_fail_open);

        // Valid docling config
        let mut env = mock_env();
        env.insert("PDF_PARSER", "docling");
        env.insert("DOCLING_BASE_URL", "http://docling:5001");
        env.insert("DOCLING_TABLE_MODE", "fast");
        env.insert("DOCLING_DO_OCR", "false");
        env.insert("DOCLING_MAX_CONCURRENCY", "4");
        let cfg = load(&env).unwrap();
        assert_eq!(cfg.ingestion.pdf_parser, "docling");
        assert_eq!(cfg.ingestion.docling_table_mode, "fast");
        assert!(!cfg.ingestion.docling_do_ocr);
        assert_eq!(cfg.ingestion.docling_max_concurrency, 4);

        // Invalid pdf_parser
        let mut bad = mock_env();
        bad.insert("PDF_PARSER", "tesseract");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.pdf_parser")
        );

        // Invalid docling URL when PDF_PARSER=docling
        let mut bad = mock_env();
        bad.insert("PDF_PARSER", "docling");
        bad.insert("DOCLING_BASE_URL", "ftp://docling:5001");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.docling_base_url")
        );

        // Invalid table mode
        let mut bad = mock_env();
        bad.insert("DOCLING_TABLE_MODE", "turbo");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.docling_table_mode")
        );

        // Zero docling concurrency / timeout
        let mut bad = mock_env();
        bad.insert("DOCLING_MAX_CONCURRENCY", "0");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.docling_max_concurrency")
        );

        // VISION_PROVIDER=fake rejected in production
        let mut bad = mock_env();
        bad.insert("APP_ENV", "production");
        bad.insert("VISION_PROVIDER", "fake");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.vision_provider")
        );

        // VISION_PROVIDER=fake allowed in development
        let mut dev_fake = mock_env();
        dev_fake.insert("VISION_PROVIDER", "fake");
        assert!(load(&dev_fake).is_ok());

        // VISION_PROVIDER=openai requires VISION_API_KEY or LLM_API_KEY
        let mut bad = mock_env();
        bad.insert("VISION_PROVIDER", "openai");
        assert!(
            matches!(load(&bad), Err(ConfigError::Validation(f, _)) if f == "ingestion.vision_api_key")
        );

        // Falls back to LLM_API_KEY when VISION_API_KEY is unset
        let mut fallback = mock_env();
        fallback.insert("VISION_PROVIDER", "openai");
        fallback.insert("LLM_API_KEY", "sk-shared-key");
        assert!(load(&fallback).is_ok());

        // Debug redacts vision_api_key
        let mut red = mock_env();
        red.insert("VISION_PROVIDER", "openai");
        red.insert("VISION_API_KEY", "sk-secret-vision-key");
        let debug = format!("{:?}", load(&red).unwrap().ingestion);
        assert!(debug.contains("[REDACTED]"), "{debug}");
        assert!(!debug.contains("sk-secret-vision-key"), "{debug}");
    }
}
