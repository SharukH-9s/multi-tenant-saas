use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use common_auth::{PasswordService, PasswordSettings, TokenService, TokenSettings};
use common_config::AppConfig;
use common_errors::AppError;
use common_storage::FileStorage;
use sqlx::PgPool;
use tiktoken_rs::CoreBPE;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::ai::{
    build_embedder, build_llm, build_vision, EmbeddingProvider, LlmProvider, VisionProvider,
};
use crate::ingestion::pdf_parser::{build_pdf_parser, PdfParser};
use crate::services::{
    circuit_breaker::CircuitBreaker, embedding_cache::EmbeddingCache, rate_limiter::RateLimiter,
    stream_slots::TenantStreamSlots,
};

/// Shared state handed to every request handler.
#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<AppConfig>,
    pub token_service: Arc<TokenService>,
    pub password_service: Arc<PasswordService>,
    /// Token-bucket rate limiter backed by Redis (fail-open when Redis is unavailable).
    pub rate_limiter: Arc<RateLimiter>,
    /// Object storage backend (MinIO/S3 in production, InMemory in tests).
    pub storage: Arc<dyn FileStorage>,
    /// Embedding backend (offline fake by default, OpenAI-compatible when configured).
    pub embedder: Arc<dyn EmbeddingProvider>,
    /// Atomic circuit breaker guarding outbound embedding calls during ingestion.
    pub embedding_breaker: CircuitBreaker,
    /// Tenant-scoped, fail-open Redis cache for query embeddings (ADR-010 H5).
    pub embedding_cache: Arc<EmbeddingCache>,
    /// LLM backend for Phase 6 RAG (offline fake by default, OpenAI-compatible when configured).
    pub llm: Arc<dyn LlmProvider>,
    /// Atomic circuit breaker guarding outbound LLM calls.
    pub llm_breaker: CircuitBreaker,
    /// PDF parser backend (`builtin` by default, `docling` when configured).
    pub pdf_parser: Arc<dyn PdfParser>,
    /// Atomic circuit breaker guarding outbound Docling calls during ingestion.
    pub docling_breaker: CircuitBreaker,
    /// Optional selective vision captioning provider (`disabled` by default).
    pub vision: Option<Arc<dyn VisionProvider>>,
    /// Atomic circuit breaker guarding outbound vision captioning calls.
    pub vision_breaker: CircuitBreaker,
    /// Caps simultaneous active SSE RAG streams globally to prevent socket/memory exhaustion.
    pub rag_stream_slots: Arc<Semaphore>,
    /// Caps simultaneous active SSE RAG streams per tenant (acquired before global semaphore).
    pub tenant_stream_slots: TenantStreamSlots,
    /// Caps simultaneous in-flight multipart uploads globally to bound buffer RAM.
    pub upload_slots: Arc<Semaphore>,
    /// Cached BPE tokenizer reused for RAG context token budgeting.
    pub rag_tokenizer: Arc<CoreBPE>,
    /// Global Prometheus metrics exporter handle rendered by `GET /metrics`.
    pub metrics_handle: common_telemetry::MetricsHandle,
    /// Flipped to `true` as soon as a shutdown signal arrives so `/health/ready` returns 503.
    pub shutting_down: Arc<AtomicBool>,
    /// Cancelled when the shutdown grace deadline expires to close remaining SSE streams cleanly.
    pub shutdown_token: CancellationToken,
}

impl AppState {
    /// Single construction point, so callers (including tests) never build the
    /// struct literally. Fails if the Argon2 settings in the config are invalid.
    pub fn new(db: PgPool, config: Arc<AppConfig>) -> Result<Self, AppError> {
        let auth = &config.auth;

        let token_service = TokenService::new(TokenSettings {
            secret: auth.jwt_secret.clone(),
            issuer: auth.jwt_issuer.clone(),
            audience: auth.jwt_audience.clone(),
            expiry_secs: auth.jwt_expiry_secs,
        });

        let password_service = PasswordService::new(&PasswordSettings {
            memory_kib: auth.argon2_memory_kib,
            iterations: auth.argon2_iterations,
            parallelism: auth.argon2_parallelism,
            max_concurrent_hashes: auth.max_concurrent_hashes,
        })?;

        // Rate limiter connects lazily to Redis (auth fail-open, tenant conservative local fallback).
        let rate_limiter = RateLimiter::new(&config.redis.url, auth, &config.rate_limit);

        // Build the storage backend from config (defaults to InMemory for memory backend).
        let storage = common_storage::build_storage(&config.storage)
            .map_err(|e| AppError::Internal(format!("storage init failed: {e}")))?;

        let embedder = build_embedder(&config.ingestion)?;
        let embedding_breaker = CircuitBreaker::new();
        let embedding_cache = Arc::new(EmbeddingCache::new(&config.redis.url, &config.cache));
        let llm = build_llm(&config.rag)?;
        let llm_breaker = CircuitBreaker::new();
        let pdf_parser = build_pdf_parser(&config.ingestion)?;
        let docling_breaker = CircuitBreaker::new();
        let vision = build_vision(&config.ingestion, &config.rag)?;
        let vision_breaker = CircuitBreaker::new();
        let rag_stream_slots = Arc::new(Semaphore::new(config.rag.max_concurrent_streams));
        let tenant_stream_slots = TenantStreamSlots::new(
            config.rate_limit.rag_max_streams_per_tenant,
            config.rag.max_concurrent_streams,
        );
        let upload_slots = Arc::new(Semaphore::new(16));
        let rag_tokenizer = Arc::new(
            tiktoken_rs::cl100k_base()
                .map_err(|e| AppError::Internal(format!("rag tokenizer init failed: {e}")))?,
        );
        let metrics_handle = common_telemetry::init_prometheus();

        Ok(Self {
            db,
            token_service: Arc::new(token_service),
            password_service: Arc::new(password_service),
            rate_limiter: Arc::new(rate_limiter),
            storage,
            embedder,
            embedding_breaker,
            embedding_cache,
            llm,
            llm_breaker,
            pdf_parser,
            docling_breaker,
            vision,
            vision_breaker,
            rag_stream_slots,
            tenant_stream_slots,
            upload_slots,
            rag_tokenizer,
            metrics_handle,
            shutting_down: Arc::new(AtomicBool::new(false)),
            shutdown_token: CancellationToken::new(),
            config,
        })
    }

    /// Marks the API process as draining so `/health/ready` immediately returns 503.
    pub fn begin_shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
    }

    /// Returns `true` once graceful shutdown has started.
    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Cancels long-lived background/streaming tasks (such as open SSE streams)
    /// once the graceful drain window expires.
    pub fn cancel_shutdown_work(&self) {
        self.shutdown_token.cancel();
    }

    /// Replaces the rate limiter with another instance (e.g. for testing with custom limits).
    pub fn with_rate_limiter(mut self, limiter: RateLimiter) -> Self {
        self.rate_limiter = Arc::new(limiter);
        self
    }

    /// Replaces the storage backend (e.g. for testing with an in-memory store).
    pub fn with_storage(mut self, storage: Arc<dyn FileStorage>) -> Self {
        self.storage = storage;
        self
    }

    /// Replaces the embedding provider (e.g. for tests with a scripted embedder).
    pub fn with_embedder(mut self, embedder: Arc<dyn EmbeddingProvider>) -> Self {
        self.embedder = embedder;
        self
    }

    /// Replaces the query embedding cache (e.g. for cache tests).
    pub fn with_embedding_cache(mut self, cache: EmbeddingCache) -> Self {
        self.embedding_cache = Arc::new(cache);
        self
    }

    /// Replaces the LLM provider (e.g. for tests with a scripted LLM).
    pub fn with_llm(mut self, llm: Arc<dyn LlmProvider>) -> Self {
        self.llm = llm;
        self
    }

    /// Replaces the PDF parser backend (e.g. for tests with a mock Docling parser).
    pub fn with_pdf_parser(mut self, pdf_parser: Arc<dyn PdfParser>) -> Self {
        self.pdf_parser = pdf_parser;
        self
    }

    /// Replaces the optional vision captioning provider (e.g. for tests).
    pub fn with_vision(mut self, vision: Option<Arc<dyn VisionProvider>>) -> Self {
        self.vision = vision;
        self
    }

    /// Replaces the concurrent RAG stream semaphore (e.g. for concurrency cap tests).
    pub fn with_rag_stream_slots(mut self, slots: usize) -> Self {
        let cap = slots.max(1);
        self.rag_stream_slots = Arc::new(Semaphore::new(cap));
        self.tenant_stream_slots =
            TenantStreamSlots::new(self.config.rate_limit.rag_max_streams_per_tenant, cap);
        self
    }

    /// Replaces the concurrent upload semaphore (e.g. for upload concurrency tests).
    pub fn with_upload_slots(mut self, slots: usize) -> Self {
        self.upload_slots = Arc::new(Semaphore::new(slots.max(1)));
        self
    }

    /// Replaces the per-tenant concurrent RAG stream slots (e.g. for noisy-neighbor tests).
    pub fn with_tenant_stream_slots(mut self, base_per_tenant: usize) -> Self {
        self.tenant_stream_slots =
            TenantStreamSlots::new(base_per_tenant, self.config.rag.max_concurrent_streams);
        self
    }
}
