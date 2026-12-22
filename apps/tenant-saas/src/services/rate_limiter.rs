//! Token-bucket rate limiter backed by Redis with conservative local fallback.
//!
//! ## Auth endpoints (`/auth/register`, `/auth/login`, `/auth/refresh`)
//! Each [`RateLimiter::check`] call runs a Lua script atomically on Redis over
//! `rl:v1:{scope}:ip:{ip}` and (optionally) `rl:v1:{scope}:ip_email:{ip}:{sha256}`.
//! When Redis is unavailable, auth endpoints **fail open** (ADR-004) so users
//! are never locked out during a cache outage.
//!
//! ## Tenant endpoints (`upload`, `search`, `rag`) — Phase 7 (ADR-010 H1)
//! Each [`RateLimiter::check_tenant`] call runs a Lua script atomically on Redis
//! over `rl:v1:{class}:tenant:{tenant_id}` with plan-scaled RPM capacity.
//! When Redis is unavailable or the circuit breaker is open, tenant endpoints
//! switch automatically to a **per-tenant conservative in-process token bucket**
//! (default 25% of configured limit) stored in a bounded map so memory stays
//! `O(active_tenants)` and expensive AI/storage routes never run unbounded.

use std::{
    collections::HashMap,
    fmt::Write,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    http::{header::HeaderName, HeaderMap, HeaderValue},
    response::{IntoResponse, Response},
};
use common_config::{AuthConfig, RateLimitConfig};
use common_errors::AppError;
use redis::{aio::ConnectionManager, aio::ConnectionManagerConfig, Script};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::circuit_breaker::CircuitBreaker;
use crate::domain::quota::TenantPlan;

/// Maximum time to wait for a Redis command before treating it as a failure.
const REDIS_TIMEOUT_MS: u64 = 150;

static HEADER_RL_LIMIT: HeaderName = HeaderName::from_static("x-ratelimit-limit");
static HEADER_RL_REMAINING: HeaderName = HeaderName::from_static("x-ratelimit-remaining");
static HEADER_RL_RESET: HeaderName = HeaderName::from_static("x-ratelimit-reset");

/// Endpoint class for per-tenant rate limiting (ADR-010 H1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateLimitClass {
    Upload,
    Search,
    Rag,
    /// `POST /tenants/{id}/invitations`. Separate bucket key, sized like `upload`.
    Invite,
}

impl RateLimitClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Search => "search",
            Self::Rag => "rag",
            Self::Invite => "invite",
        }
    }
}

/// Rate-limit metadata attached as `X-RateLimit-*` response headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitInfo {
    pub limit: u32,
    pub remaining: u32,
    pub reset_secs: u64,
    pub degraded_fallback: bool,
}

impl RateLimitInfo {
    pub fn apply_headers(self, headers: &mut HeaderMap) {
        if let Ok(v) = HeaderValue::from_str(&self.limit.to_string()) {
            headers.insert(HEADER_RL_LIMIT.clone(), v);
        }
        if let Ok(v) = HeaderValue::from_str(&self.remaining.to_string()) {
            headers.insert(HEADER_RL_REMAINING.clone(), v);
        }
        if let Ok(v) = HeaderValue::from_str(&self.reset_secs.to_string()) {
            headers.insert(HEADER_RL_RESET.clone(), v);
        }
    }
}

/// Rejection returned when a per-tenant rate limit bucket is depleted.
/// Converts into the standard `429 RATE_LIMITED` `AppError` response with
/// `Retry-After` and `X-RateLimit-*` headers (and `AppErrorMarker` preserved).
#[derive(Debug, Clone, Copy)]
pub struct TenantRateLimitRejection {
    pub info: RateLimitInfo,
    pub retry_after_secs: u64,
}

impl IntoResponse for TenantRateLimitRejection {
    fn into_response(self) -> Response {
        let mut resp = AppError::TooManyRequests {
            retry_after_secs: self.retry_after_secs.max(1),
        }
        .into_response();
        self.info.apply_headers(resp.headers_mut());
        resp
    }
}

/// Attaches `X-RateLimit-*` headers to any handler `Result<T, AppError>`,
/// preserving `AppErrorMarker` for request-id injection on error responses.
pub fn with_rate_limit_headers<T: IntoResponse>(
    info: RateLimitInfo,
    result: Result<T, AppError>,
) -> Response {
    let mut resp = match result {
        Ok(ok) => ok.into_response(),
        Err(err) => err.into_response(),
    };
    info.apply_headers(resp.headers_mut());
    resp
}

/// Auth token-bucket Lua script (runs atomically via EVALSHA).
///
/// KEYS[1] = ip_key
/// KEYS[2] = ip_email_key  (ignored when ARGV[4]=="0")
/// ARGV[1] = window_secs   (u64)
/// ARGV[2] = ip_capacity   (u32)
/// ARGV[3] = email_capacity (u32, ignored when ARGV[4]=="0")
/// ARGV[4] = has_email_key  ("1" or "0")
///
/// Returns {bucket_index, retry_after_secs}
const AUTH_TOKEN_BUCKET_SCRIPT: &str = r#"
local window    = tonumber(ARGV[1])
local ip_cap    = tonumber(ARGV[2])
local em_cap    = tonumber(ARGV[3])
local has_email = (ARGV[4] == "1")

local t         = redis.call('TIME')
local now       = tonumber(t[1]) + (tonumber(t[2]) / 1000000)

local function check_bucket(key, capacity)
  local refill_rate = capacity / window
  local data        = redis.call('HMGET', key, 'tokens', 'ts')
  local tokens      = tonumber(data[1])
  local ts          = tonumber(data[2])

  if not tokens then
    tokens = capacity - 1.0
    ts     = now
    redis.call('HMSET', key, 'tokens', tokens, 'ts', ts)
    redis.call('EXPIRE', key, math.ceil(window * 2))
    return 0, 0
  end

  local delta = math.max(0, now - ts)
  tokens      = math.min(capacity, tokens + delta * refill_rate)
  ts          = now

  if tokens < 1.0 then
    local retry = math.ceil((1.0 - tokens) / refill_rate)
    return -1, math.max(1, retry)
  end

  tokens = tokens - 1.0
  redis.call('HMSET', key, 'tokens', tokens, 'ts', ts)
  redis.call('EXPIRE', key, math.ceil(window * 2))
  return 0, 0
end

local ok1, r1 = check_bucket(KEYS[1], ip_cap)
if ok1 ~= 0 then
  return {1, r1}
end

if has_email then
  local ok2, r2 = check_bucket(KEYS[2], em_cap)
  if ok2 ~= 0 then
    return {2, r2}
  end
end

return {0, 0}
"#;

/// Per-tenant token-bucket Lua script (runs atomically via EVALSHA).
///
/// KEYS[1] = tenant_key (`rl:v1:{class}:tenant:{tenant_id}`)
/// ARGV[1] = window_secs (u64)
/// ARGV[2] = capacity    (u32)
///
/// Returns {allowed (1|0), remaining, reset_secs, retry_after_secs}
const TENANT_TOKEN_BUCKET_SCRIPT: &str = r#"
local window   = tonumber(ARGV[1])
local capacity = tonumber(ARGV[2])

local t   = redis.call('TIME')
local now = tonumber(t[1]) + (tonumber(t[2]) / 1000000)

local refill_rate = capacity / window
local data        = redis.call('HMGET', KEYS[1], 'tokens', 'ts')
local tokens      = tonumber(data[1])
local ts          = tonumber(data[2])

if not tokens then
  tokens = capacity - 1.0
  ts     = now
  redis.call('HMSET', KEYS[1], 'tokens', tokens, 'ts', ts)
  redis.call('EXPIRE', KEYS[1], math.ceil(window * 2))
  local remaining = math.max(0, math.floor(tokens))
  local reset     = math.max(1, math.ceil((capacity - tokens) / refill_rate))
  return {1, remaining, reset, 0}
end

local delta = math.max(0, now - ts)
tokens      = math.min(capacity, tokens + delta * refill_rate)
ts          = now

if tokens < 1.0 then
  local retry = math.max(1, math.ceil((1.0 - tokens) / refill_rate))
  return {0, 0, retry, retry}
end

tokens = tokens - 1.0
redis.call('HMSET', KEYS[1], 'tokens', tokens, 'ts', ts)
redis.call('EXPIRE', KEYS[1], math.ceil(window * 2))
local remaining = math.max(0, math.floor(tokens))
local reset     = math.max(1, math.ceil((capacity - tokens) / refill_rate))
return {1, remaining, reset, 0}
"#;

#[derive(Debug, Clone)]
struct LocalBucket {
    tokens: f64,
    last_refill: Instant,
    last_seen: Instant,
}

#[derive(Debug)]
struct LocalBucketStore {
    buckets: HashMap<(RateLimitClass, Uuid), LocalBucket>,
    max_entries: usize,
}

impl LocalBucketStore {
    fn new(max_entries: usize) -> Self {
        Self {
            buckets: HashMap::new(),
            max_entries: max_entries.max(1),
        }
    }

    fn check(
        &mut self,
        class: RateLimitClass,
        tenant_id: Uuid,
        capacity: u32,
        window_secs: u64,
    ) -> Result<RateLimitInfo, TenantRateLimitRejection> {
        let now = Instant::now();
        let cap_f = capacity.max(1) as f64;
        let window_f = window_secs.max(1) as f64;
        let refill_rate = cap_f / window_f;
        let key = (class, tenant_id);

        if !self.buckets.contains_key(&key) && self.buckets.len() >= self.max_entries {
            // 1. Evict stale buckets older than 2 windows.
            let ttl = Duration::from_secs(window_secs.saturating_mul(2).max(2));
            self.buckets
                .retain(|_, b| now.saturating_duration_since(b.last_seen) < ttl);
            // 2. If still at capacity, evict the least-recently-seen entry.
            if self.buckets.len() >= self.max_entries {
                if let Some(oldest_key) = self
                    .buckets
                    .iter()
                    .min_by_key(|(_, b)| b.last_seen)
                    .map(|(k, _)| *k)
                {
                    self.buckets.remove(&oldest_key);
                }
            }
        }

        let bucket = self.buckets.entry(key).or_insert(LocalBucket {
            tokens: cap_f,
            last_refill: now,
            last_seen: now,
        });

        let elapsed = now
            .saturating_duration_since(bucket.last_refill)
            .as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * refill_rate).min(cap_f);
        bucket.last_refill = now;
        bucket.last_seen = now;

        if bucket.tokens < 1.0 {
            let retry = ((1.0 - bucket.tokens) / refill_rate).ceil().max(1.0) as u64;
            return Err(TenantRateLimitRejection {
                info: RateLimitInfo {
                    limit: capacity.max(1),
                    remaining: 0,
                    reset_secs: retry,
                    degraded_fallback: true,
                },
                retry_after_secs: retry,
            });
        }

        bucket.tokens -= 1.0;
        let remaining = bucket.tokens.floor().max(0.0) as u32;
        let reset_secs = ((cap_f - bucket.tokens) / refill_rate).ceil().max(1.0) as u64;
        Ok(RateLimitInfo {
            limit: capacity.max(1),
            remaining,
            reset_secs,
            degraded_fallback: true,
        })
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.buckets.len()
    }
}

/// Thread-safe token-bucket rate limiter for auth and per-tenant routes.
///
/// Cheap to clone: the `ConnectionManager`, `CircuitBreaker`, and local fallback
/// store are `Arc`-backed.
#[derive(Clone)]
pub struct RateLimiter {
    manager: Option<ConnectionManager>,
    breaker: CircuitBreaker,
    window_secs: u64,
    per_ip: u32,
    per_email: u32,
    tenant_cfg: RateLimitConfig,
    local_fallback: Arc<Mutex<LocalBucketStore>>,
}

impl RateLimiter {
    /// Creates a limiter that connects lazily to `redis_url` with a 150 ms timeout.
    pub fn new(redis_url: &str, auth_cfg: &AuthConfig, tenant_cfg: &RateLimitConfig) -> Self {
        let manager = match redis::Client::open(redis_url) {
            Ok(client) => {
                let config = ConnectionManagerConfig::new()
                    .set_connection_timeout(Some(Duration::from_millis(REDIS_TIMEOUT_MS)))
                    .set_response_timeout(Some(Duration::from_millis(REDIS_TIMEOUT_MS)))
                    .set_number_of_retries(0);
                match ConnectionManager::new_lazy_with_config(client, config) {
                    Ok(m) => Some(m),
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            "RateLimiter: could not initialize lazy Redis connection; using degraded mode"
                        );
                        None
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "RateLimiter: invalid Redis URL; using degraded mode");
                None
            }
        };

        Self {
            manager,
            breaker: CircuitBreaker::new(),
            window_secs: auth_cfg.rate_limit_window_secs,
            per_ip: auth_cfg.rate_limit_per_ip,
            per_email: auth_cfg.rate_limit_per_email,
            local_fallback: Arc::new(Mutex::new(LocalBucketStore::new(
                tenant_cfg.max_local_buckets,
            ))),
            tenant_cfg: tenant_cfg.clone(),
        }
    }

    /// Creates a limiter with no Redis connection (auth fail-open, tenant conservative local fallback).
    pub fn disconnected(auth_cfg: &AuthConfig, tenant_cfg: &RateLimitConfig) -> Self {
        Self {
            manager: None,
            breaker: CircuitBreaker::new(),
            window_secs: auth_cfg.rate_limit_window_secs,
            per_ip: auth_cfg.rate_limit_per_ip,
            per_email: auth_cfg.rate_limit_per_email,
            local_fallback: Arc::new(Mutex::new(LocalBucketStore::new(
                tenant_cfg.max_local_buckets,
            ))),
            tenant_cfg: tenant_cfg.clone(),
        }
    }

    /// Checks the auth rate limit for `/auth/register`, `/auth/login`, `/auth/refresh`.
    ///
    /// **Fail-open**: when Redis is unavailable or the circuit breaker is open,
    /// logs a WARN and returns `Ok(())` so legitimate users are never locked out.
    pub async fn check(&self, scope: &str, ip: &str, email: Option<&str>) -> Result<(), AppError> {
        if self.breaker.is_open() {
            tracing::warn!(
                scope,
                ip,
                event = "auth.rate_limit_skipped",
                reason = "redis_circuit_open",
            );
            return Ok(());
        }

        if self.manager.is_none() {
            tracing::warn!(
                scope,
                ip,
                event = "auth.rate_limit_skipped",
                reason = "redis_unavailable",
            );
            return Ok(());
        }

        let ip_key = format!("rl:v1:{scope}:ip:{ip}");
        let email_key = email
            .map(|e| format!("rl:v1:{scope}:ip_email:{ip}:{}", hash_email(e)))
            .unwrap_or_default();
        let has_email = email.is_some();

        let result = tokio::time::timeout(
            Duration::from_millis(REDIS_TIMEOUT_MS),
            self.run_auth_script(&ip_key, &email_key, has_email),
        )
        .await;

        match result {
            Ok(Ok((bucket, retry_after))) => {
                self.breaker.record_success();
                if bucket == 0 {
                    Ok(())
                } else {
                    metrics::counter!(
                        "rate_limit_rejections_total",
                        "class" => "auth",
                        "outcome" => "redis",
                    )
                    .increment(1);
                    Err(AppError::TooManyRequests {
                        retry_after_secs: retry_after,
                    })
                }
            }
            Ok(Err(e)) => {
                tracing::warn!(error = %e, scope, ip, event = "auth.rate_limit_redis_error");
                self.breaker.record_failure();
                Ok(())
            }
            Err(_timeout) => {
                tracing::warn!(scope, ip, event = "auth.rate_limit_redis_timeout");
                self.breaker.record_failure();
                Ok(())
            }
        }
    }

    /// Resolves the full Redis RPM capacity for `(class, plan)`.
    pub fn tenant_capacity(&self, class: RateLimitClass, plan: TenantPlan) -> u32 {
        let base = match class {
            RateLimitClass::Upload | RateLimitClass::Invite => self.tenant_cfg.upload_rpm,
            RateLimitClass::Search => self.tenant_cfg.search_rpm,
            RateLimitClass::Rag => self.tenant_cfg.rag_rpm,
        };
        let mult = plan.rate_limit_multiplier(
            self.tenant_cfg.pro_multiplier,
            self.tenant_cfg.enterprise_multiplier,
        );
        base.saturating_mul(mult).max(1)
    }

    /// Resolves the conservative local fallback capacity (default 25% of full limit, min 1).
    pub fn degraded_tenant_capacity(&self, class: RateLimitClass, plan: TenantPlan) -> u32 {
        let full = self.tenant_capacity(class, plan) as u64;
        let pct = self.tenant_cfg.local_fallback_pct.clamp(1, 100) as u64;
        ((full * pct) / 100).max(1).min(u32::MAX as u64) as u32
    }

    /// Checks the per-tenant token bucket for `upload`, `search`, or `rag`.
    ///
    /// When Redis is healthy, evaluates `rl:v1:{class}:tenant:{tenant_id}` atomically.
    /// When Redis is unreachable or its circuit breaker is open, switches to the
    /// per-tenant conservative in-process token bucket (default 25% of full limit).
    pub async fn check_tenant(
        &self,
        class: RateLimitClass,
        tenant_id: Uuid,
        plan: TenantPlan,
    ) -> Result<RateLimitInfo, TenantRateLimitRejection> {
        let capacity = self.tenant_capacity(class, plan);

        if self.breaker.is_open() {
            return self.check_tenant_local(class, tenant_id, plan, "redis_circuit_open");
        }

        if self.manager.is_none() {
            return self.check_tenant_local(class, tenant_id, plan, "redis_unavailable");
        }

        let key = format!("rl:v1:{}:tenant:{}", class.as_str(), tenant_id);
        let result = tokio::time::timeout(
            Duration::from_millis(REDIS_TIMEOUT_MS),
            self.run_tenant_script(&key, capacity),
        )
        .await;

        match result {
            Ok(Ok((allowed, remaining, reset_secs, retry_after))) => {
                self.breaker.record_success();
                let info = RateLimitInfo {
                    limit: capacity,
                    remaining,
                    reset_secs,
                    degraded_fallback: false,
                };
                if allowed {
                    Ok(info)
                } else {
                    metrics::counter!(
                        "rate_limit_rejections_total",
                        "class" => class.as_str(),
                        "outcome" => "redis",
                    )
                    .increment(1);
                    Err(TenantRateLimitRejection {
                        info,
                        retry_after_secs: retry_after.max(1),
                    })
                }
            }
            Ok(Err(e)) => {
                tracing::warn!(
                    error = %e,
                    class = class.as_str(),
                    tenant_id = %tenant_id,
                    event = "tenant.rate_limit_redis_error",
                );
                self.breaker.record_failure();
                self.check_tenant_local(class, tenant_id, plan, "redis_error")
            }
            Err(_timeout) => {
                tracing::warn!(
                    class = class.as_str(),
                    tenant_id = %tenant_id,
                    event = "tenant.rate_limit_redis_timeout",
                );
                self.breaker.record_failure();
                self.check_tenant_local(class, tenant_id, plan, "redis_timeout")
            }
        }
    }

    fn check_tenant_local(
        &self,
        class: RateLimitClass,
        tenant_id: Uuid,
        plan: TenantPlan,
        reason: &'static str,
    ) -> Result<RateLimitInfo, TenantRateLimitRejection> {
        let degraded_cap = self.degraded_tenant_capacity(class, plan);
        tracing::warn!(
            class = class.as_str(),
            tenant_id = %tenant_id,
            plan = plan.as_str(),
            degraded_limit = degraded_cap,
            reason,
            event = "tenant.rate_limit_local_fallback",
        );
        let mut store = self
            .local_fallback
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let res = store.check(class, tenant_id, degraded_cap, self.tenant_cfg.window_secs);
        if res.is_err() {
            metrics::counter!(
                "rate_limit_rejections_total",
                "class" => class.as_str(),
                "outcome" => "local_fallback",
            )
            .increment(1);
        }
        res
    }

    async fn run_auth_script(
        &self,
        ip_key: &str,
        email_key: &str,
        has_email: bool,
    ) -> Result<(i64, u64), redis::RedisError> {
        let mut conn = self.manager.as_ref().unwrap().clone();
        let result: (i64, i64) = Script::new(AUTH_TOKEN_BUCKET_SCRIPT)
            .key(ip_key)
            .key(email_key)
            .arg(self.window_secs)
            .arg(self.per_ip)
            .arg(self.per_email)
            .arg(if has_email { "1" } else { "0" })
            .invoke_async(&mut conn)
            .await?;
        Ok((result.0, result.1.max(0) as u64))
    }

    async fn run_tenant_script(
        &self,
        tenant_key: &str,
        capacity: u32,
    ) -> Result<(bool, u32, u64, u64), redis::RedisError> {
        let mut conn = self.manager.as_ref().unwrap().clone();
        let (allowed, remaining, reset_secs, retry_after): (i64, i64, i64, i64) =
            Script::new(TENANT_TOKEN_BUCKET_SCRIPT)
                .key(tenant_key)
                .arg(self.tenant_cfg.window_secs)
                .arg(capacity)
                .invoke_async(&mut conn)
                .await?;
        Ok((
            allowed == 1,
            remaining.max(0) as u32,
            reset_secs.max(1) as u64,
            retry_after.max(0) as u64,
        ))
    }

    /// Returns whether the circuit breaker is currently open (read-only snapshot;
    /// never consumes the half-open probe).
    pub fn is_circuit_open(&self) -> bool {
        self.breaker.is_open_snapshot()
    }

    /// Health check probe for `/health/dependencies`.
    pub async fn health(&self) -> bool {
        if self.breaker.is_open_snapshot() {
            return false;
        }
        let Some(manager) = self.manager.as_ref() else {
            return false;
        };
        let mut conn = manager.clone();
        matches!(
            tokio::time::timeout(
                Duration::from_millis(REDIS_TIMEOUT_MS),
                redis::cmd("PING").query_async::<String>(&mut conn),
            )
            .await,
            Ok(Ok(_))
        )
    }

    /// Access the underlying circuit breaker.
    pub fn circuit_breaker(&self) -> &CircuitBreaker {
        &self.breaker
    }
}

/// SHA-256 hex of the lowercased, trimmed email (never the raw email).
fn hash_email(email: &str) -> String {
    let hash: [u8; 32] = Sha256::digest(email.trim().to_lowercase().as_bytes()).into();
    let mut out = String::with_capacity(64);
    for b in hash {
        let _ = write!(out, "{:02x}", b);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_email_is_case_insensitive_and_trimmed() {
        assert_eq!(
            hash_email("User@Example.COM"),
            hash_email("user@example.com")
        );
        assert_eq!(
            hash_email("  user@example.com  "),
            hash_email("user@example.com")
        );
    }

    #[test]
    fn hash_email_contains_no_raw_email_parts() {
        let h = hash_email("victim@example.com");
        assert!(!h.contains('@'), "hash must not contain @");
        assert!(!h.contains("victim"), "hash must not contain local part");
        assert!(!h.contains("example"), "hash must not contain domain");
        assert_eq!(h.len(), 64);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }

    fn test_auth_config() -> AuthConfig {
        AuthConfig {
            jwt_secret: "12345678901234567890123456789012".into(),
            jwt_issuer: "test".into(),
            jwt_audience: "test".into(),
            jwt_expiry_secs: 900,
            refresh_token_ttl_secs: 1000,
            cookie_secure: false,
            cookie_allowed_origin: None,
            argon2_memory_kib: 19456,
            argon2_iterations: 2,
            argon2_parallelism: 1,
            max_concurrent_hashes: 4,
            rate_limit_window_secs: 60,
            rate_limit_per_ip: 2,
            rate_limit_per_email: 2,
            trusted_proxy_hops: 0,
        }
    }

    fn test_tenant_rl_config() -> RateLimitConfig {
        RateLimitConfig {
            window_secs: 60,
            upload_rpm: 8,
            search_rpm: 12,
            rag_rpm: 8,
            pro_multiplier: 5,
            enterprise_multiplier: 20,
            local_fallback_pct: 25,
            max_local_buckets: 64,
            rag_max_streams_per_tenant: 4,
        }
    }

    #[tokio::test]
    async fn disconnected_limiter_allows_auth_but_enforces_local_tenant_fallback() {
        let auth = test_auth_config();
        let tenant_cfg = test_tenant_rl_config();
        let limiter = RateLimiter::disconnected(&auth, &tenant_cfg);

        // Auth remains fail-open.
        for _ in 0..10 {
            assert!(limiter
                .check("login", "127.0.0.1", Some("user@example.com"))
                .await
                .is_ok());
        }

        // Tenant RAG has full limit 8 -> 25% degraded local limit = 2.
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();
        let first = limiter
            .check_tenant(RateLimitClass::Rag, tenant_a, TenantPlan::Free)
            .await
            .unwrap();
        assert_eq!(first.limit, 2);
        assert_eq!(first.remaining, 1);
        assert!(first.degraded_fallback);

        let second = limiter
            .check_tenant(RateLimitClass::Rag, tenant_a, TenantPlan::Free)
            .await
            .unwrap();
        assert_eq!(second.remaining, 0);

        let third = limiter
            .check_tenant(RateLimitClass::Rag, tenant_a, TenantPlan::Free)
            .await;
        assert!(third.is_err(), "3rd request in local fallback must reject");

        // Tenant B is unaffected by Tenant A depleting its local fallback bucket.
        assert!(limiter
            .check_tenant(RateLimitClass::Rag, tenant_b, TenantPlan::Free)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn dead_redis_fails_open_and_trips_circuit_breaker() {
        let cfg = test_auth_config();
        let tenant_cfg = test_tenant_rl_config();
        let limiter = RateLimiter::new("redis://127.0.0.1:1", &cfg, &tenant_cfg);
        assert!(!limiter.is_circuit_open());

        for _ in 0..3 {
            let res = limiter
                .check("login", "127.0.0.1", Some("user@example.com"))
                .await;
            assert!(res.is_ok(), "must fail open on Redis error");
        }

        assert!(
            limiter.is_circuit_open(),
            "circuit breaker must trip after 3 failures"
        );

        assert!(limiter
            .check("login", "127.0.0.1", Some("user@example.com"))
            .await
            .is_ok());
    }

    #[test]
    fn plan_multipliers_and_degraded_capacities_scale_correctly() {
        let limiter = RateLimiter::disconnected(&test_auth_config(), &test_tenant_rl_config());
        assert_eq!(
            limiter.tenant_capacity(RateLimitClass::Search, TenantPlan::Free),
            12
        );
        assert_eq!(
            limiter.tenant_capacity(RateLimitClass::Search, TenantPlan::Pro),
            60
        );
        assert_eq!(
            limiter.tenant_capacity(RateLimitClass::Search, TenantPlan::Enterprise),
            240
        );
        assert_eq!(
            limiter.degraded_tenant_capacity(RateLimitClass::Search, TenantPlan::Free),
            3
        );
        assert_eq!(
            limiter.degraded_tenant_capacity(RateLimitClass::Search, TenantPlan::Pro),
            15
        );
    }

    #[test]
    fn local_bucket_store_bounds_memory_to_max_entries() {
        let mut store = LocalBucketStore::new(4);
        for _ in 0..10 {
            let _ = store.check(RateLimitClass::Search, Uuid::new_v4(), 5, 60);
        }
        assert!(store.len() <= 4);
    }
}
