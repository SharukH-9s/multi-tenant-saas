//! Tenant-scoped, fail-open query embedding cache backed by Redis (Phase 7,
//! design §17, ADR-010 H5).
//!
//! ## Scope (L10)
//! Only query embeddings are cached in Phase 7. Retrieval results, usage
//! summaries, tenant/membership metadata, and RAG answers are intentionally not
//! cached so there is zero staleness risk after document updates or deletes.
//!
//! ## Security & Privacy
//! - Key format: `emb:v1:{tenant_id}:{model}:{sha256_hex(collapse_ws_lower(query))}`.
//! - Scoping by `tenant_id` eliminates cross-tenant timing side channels.
//! - Raw query text never leaves process memory and is never logged or written
//!   to Redis.
//! - Cached bytes (`dim * 4` little-endian `f32`) are validated on read
//!   (exact length + all finite) before use.
//! - Any Redis error, timeout, or corrupt payload logs `WARN`, trips the cache
//!   circuit breaker, and fails open to the upstream `EmbeddingProvider`.

use std::{fmt::Write, time::Duration};

use common_config::CacheConfig;
use redis::{
    aio::{ConnectionManager, ConnectionManagerConfig},
    AsyncCommands,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::circuit_breaker::CircuitBreaker;

/// Result of a query embedding cache lookup.
#[derive(Debug, Clone, PartialEq)]
pub enum CacheLookup {
    Hit(Vec<f32>),
    Miss,
    Error,
    Disabled,
}

/// Thread-safe, fail-open query embedding cache. Cheap to clone (`Arc`-backed).
#[derive(Clone)]
pub struct EmbeddingCache {
    manager: Option<ConnectionManager>,
    breaker: CircuitBreaker,
    enabled: bool,
    ttl_secs: u64,
    timeout: Duration,
}

impl EmbeddingCache {
    pub fn new(redis_url: &str, cfg: &CacheConfig) -> Self {
        let timeout = Duration::from_millis(cfg.redis_timeout_ms);
        let manager = if !cfg.embedding_enabled {
            None
        } else {
            match redis::Client::open(redis_url) {
                Ok(client) => {
                    let conn_cfg = ConnectionManagerConfig::new()
                        .set_connection_timeout(Some(timeout))
                        .set_response_timeout(Some(timeout))
                        .set_number_of_retries(0);
                    match ConnectionManager::new_lazy_with_config(client, conn_cfg) {
                        Ok(m) => Some(m),
                        Err(e) => {
                            tracing::warn!(
                                error = %e,
                                "EmbeddingCache: lazy Redis init failed; operating fail-open"
                            );
                            None
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "EmbeddingCache: invalid Redis URL; operating fail-open"
                    );
                    None
                }
            }
        };

        Self {
            manager,
            breaker: CircuitBreaker::new(),
            enabled: cfg.embedding_enabled,
            ttl_secs: cfg.embedding_ttl_secs,
            timeout,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Read-only snapshot (never consumes the half-open probe).
    pub fn is_circuit_open(&self) -> bool {
        self.breaker.is_open_snapshot()
    }

    pub fn circuit_breaker(&self) -> &CircuitBreaker {
        &self.breaker
    }

    /// Looks up a cached query embedding for `(tenant_id, model, query)`.
    pub async fn get(
        &self,
        tenant_id: Uuid,
        model: &str,
        query: &str,
        expected_dim: usize,
    ) -> CacheLookup {
        if !self.enabled {
            return CacheLookup::Disabled;
        }
        if self.breaker.is_open() {
            metrics::counter!("embedding_cache_requests_total", "result" => "error").increment(1);
            return CacheLookup::Error;
        }
        let Some(manager) = self.manager.as_ref() else {
            metrics::counter!("embedding_cache_requests_total", "result" => "error").increment(1);
            return CacheLookup::Error;
        };

        let key = cache_key(tenant_id, model, query);
        let mut conn = manager.clone();
        let res = tokio::time::timeout(self.timeout, conn.get::<_, Option<Vec<u8>>>(&key)).await;

        match res {
            Ok(Ok(Some(bytes))) => match decode_vector(&bytes, expected_dim) {
                Some(vec) => {
                    self.breaker.record_success();
                    metrics::counter!("embedding_cache_requests_total", "result" => "hit")
                        .increment(1);
                    CacheLookup::Hit(vec)
                }
                None => {
                    tracing::warn!(
                        target: "embedding_cache",
                        tenant_id = %tenant_id,
                        model,
                        byte_len = bytes.len(),
                        expected_dim,
                        "corrupt query embedding cache entry; ignoring and failing open"
                    );
                    self.breaker.record_failure();
                    metrics::counter!("embedding_cache_requests_total", "result" => "error")
                        .increment(1);
                    CacheLookup::Error
                }
            },
            Ok(Ok(None)) => {
                self.breaker.record_success();
                metrics::counter!("embedding_cache_requests_total", "result" => "miss")
                    .increment(1);
                CacheLookup::Miss
            }
            Ok(Err(e)) => {
                tracing::warn!(
                    target: "embedding_cache",
                    tenant_id = %tenant_id,
                    model,
                    error = %e,
                    "embedding cache GET failed; failing open"
                );
                self.breaker.record_failure();
                metrics::counter!("embedding_cache_requests_total", "result" => "error")
                    .increment(1);
                CacheLookup::Error
            }
            Err(_) => {
                tracing::warn!(
                    target: "embedding_cache",
                    tenant_id = %tenant_id,
                    model,
                    "embedding cache GET timed out; failing open"
                );
                self.breaker.record_failure();
                metrics::counter!("embedding_cache_requests_total", "result" => "error")
                    .increment(1);
                CacheLookup::Error
            }
        }
    }

    /// Writes a validated query embedding into Redis with configured TTL (fail-open).
    pub async fn put(&self, tenant_id: Uuid, model: &str, query: &str, vector: &[f32]) {
        if !self.enabled || self.breaker.is_open() {
            return;
        }
        let Some(manager) = self.manager.as_ref() else {
            return;
        };
        if !vector.iter().all(|v| v.is_finite()) {
            return;
        }

        let key = cache_key(tenant_id, model, query);
        let payload = encode_vector(vector);
        let mut conn = manager.clone();
        let res = tokio::time::timeout(
            self.timeout,
            conn.set_ex::<_, _, ()>(&key, payload, self.ttl_secs),
        )
        .await;

        match res {
            Ok(Ok(())) => self.breaker.record_success(),
            Ok(Err(e)) => {
                tracing::warn!(
                    target: "embedding_cache",
                    tenant_id = %tenant_id,
                    model,
                    error = %e,
                    "embedding cache SETEX failed; ignoring"
                );
                self.breaker.record_failure();
            }
            Err(_) => {
                tracing::warn!(
                    target: "embedding_cache",
                    tenant_id = %tenant_id,
                    model,
                    "embedding cache SETEX timed out; ignoring"
                );
                self.breaker.record_failure();
            }
        }
    }
}

/// Normalizes a query by collapsing internal/outer whitespace and lowercasing.
pub fn normalize_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for (idx, word) in query.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        for ch in word.chars() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out
}

/// Builds `emb:v1:{tenant_id}:{model}:{sha256_hex(collapse_ws_lower(query))}`.
/// Raw query text is hashed and never embedded in the key.
pub fn cache_key(tenant_id: Uuid, model: &str, query: &str) -> String {
    let normalized = normalize_query(query);
    let digest: [u8; 32] = Sha256::digest(normalized.as_bytes()).into();
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{:02x}", b);
    }
    format!("emb:v1:{tenant_id}:{model}:{hex}")
}

/// Encodes `f32` slices as raw little-endian bytes (`len * 4` bytes).
pub fn encode_vector(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Decodes little-endian `f32` bytes, verifying exact dimension and finiteness.
pub fn decode_vector(bytes: &[u8], expected_dim: usize) -> Option<Vec<f32>> {
    if bytes.len() != expected_dim.checked_mul(4)? {
        return None;
    }
    let (chunks, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(expected_dim);
    for &chunk in chunks {
        let v = f32::from_le_bytes(chunk);
        if !v.is_finite() {
            return None;
        }
        out.push(v);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_normalizes_whitespace_case_isolates_tenants_and_hides_query() {
        let t1 = Uuid::new_v4();
        let t2 = Uuid::new_v4();
        let k1 = cache_key(t1, "text-embedding-3-small", "  Secret   Salary Policy\n");
        let k1_same = cache_key(t1, "text-embedding-3-small", "secret salary policy");
        let k2 = cache_key(t2, "text-embedding-3-small", "secret salary policy");
        let k_other_model = cache_key(t1, "text-embedding-3-large", "secret salary policy");

        assert_eq!(k1, k1_same);
        assert_ne!(k1, k2, "different tenants must never share cache keys");
        assert_ne!(k1, k_other_model, "different models must not share keys");
        assert!(k1.starts_with(&format!("emb:v1:{t1}:text-embedding-3-small:")));
        assert!(!k1.to_lowercase().contains("salary"));
        assert!(!k1.to_lowercase().contains("secret"));
    }

    #[test]
    fn vector_encoding_roundtrips_and_rejects_corrupt_payloads() {
        let orig = vec![0.125_f32, -3.5, 0.0, 42.25];
        let bytes = encode_vector(&orig);
        assert_eq!(bytes.len(), 16);
        assert_eq!(decode_vector(&bytes, 4), Some(orig));
        assert_eq!(decode_vector(&bytes, 3), None);
        assert_eq!(decode_vector(&bytes[..12], 4), None);

        let nan_bytes = encode_vector(&[1.0, f32::NAN]);
        assert_eq!(decode_vector(&nan_bytes, 2), None);
        let inf_bytes = encode_vector(&[1.0, f32::INFINITY]);
        assert_eq!(decode_vector(&inf_bytes, 2), None);
    }

    #[tokio::test]
    async fn dead_redis_fails_open_and_trips_breaker() {
        let cache = EmbeddingCache::new(
            "redis://127.0.0.1:1",
            &CacheConfig {
                embedding_enabled: true,
                embedding_ttl_secs: 60,
                redis_timeout_ms: 50,
            },
        );
        let tid = Uuid::new_v4();
        for _ in 0..3 {
            assert_eq!(
                cache.get(tid, "model-a", "hello", 4).await,
                CacheLookup::Error
            );
        }
        assert!(cache.is_circuit_open());
        // put while open is a fast no-op.
        cache
            .put(tid, "model-a", "hello", &[1.0, 2.0, 3.0, 4.0])
            .await;
    }
}
