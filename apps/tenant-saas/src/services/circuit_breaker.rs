//! Atomic 3-state circuit breaker using a process-local monotonic clock.
//!
//! States:
//! - `Closed`: normal operation; all requests are allowed.
//! - `Open`: `FAILURE_THRESHOLD`+ consecutive failures; fast-fail for 30 s.
//! - `HalfOpen`: after the 30 s cooldown, **exactly one** probe request is allowed
//!   while concurrent requests continue to fast-fail until the probe reports
//!   success (`Closed`) or failure (`Open` for another 30 s), or until the probe
//!   window itself expires if the caller was cancelled.
//!
//! Thread-safe via lock-free atomics; cheap to clone (Arc-backed).

use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Arc, OnceLock,
};
use std::time::Instant;

/// Number of consecutive failures before the breaker opens.
const FAILURE_THRESHOLD: u32 = 3;
/// How long the breaker stays open before allowing a single probe (milliseconds).
const OPEN_DURATION_MS: u64 = 30_000;
/// Bit flag distinguishing `HalfOpen` (probe in-flight) from `Open` in `state`.
const HALF_OPEN_BIT: u64 = 1 << 63;

static EPOCH: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    let epoch = EPOCH.get_or_init(Instant::now);
    // Offset by +1 so `0` is strictly reserved for `Closed`.
    (Instant::now().saturating_duration_since(*epoch).as_millis() as u64 & !HALF_OPEN_BIT)
        .saturating_add(1)
}

#[derive(Clone, Debug)]
pub struct CircuitBreaker {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    /// Consecutive failure count.
    failures: AtomicU32,
    /// `0` = Closed; `(0 | ts_ms)` = Open at `ts_ms`; `(HALF_OPEN_BIT | ts_ms)` = HalfOpen probe started at `ts_ms`.
    state: AtomicU64,
}

impl CircuitBreaker {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                failures: AtomicU32::new(0),
                state: AtomicU64::new(0),
            }),
        }
    }

    /// Read-only snapshot for `/metrics` and `/health/dependencies`.
    /// Never transitions `Open → HalfOpen` or consumes the single probe slot.
    pub fn is_open_snapshot(&self) -> bool {
        self.inner.state.load(Ordering::Acquire) != 0
    }

    /// Returns `true` when requests must be skipped (breaker is `Open` or another
    /// caller already owns the active `HalfOpen` probe).
    ///
    /// Transitions `Open → HalfOpen` after `OPEN_DURATION_MS`, letting **one**
    /// probe request through.
    pub fn is_open(&self) -> bool {
        self.is_open_with_cooldown(OPEN_DURATION_MS)
    }

    fn is_open_with_cooldown(&self, cooldown_ms: u64) -> bool {
        let s = self.inner.state.load(Ordering::Acquire);
        if s == 0 {
            return false; // Closed
        }
        let now = now_ms();
        let started_at = s & !HALF_OPEN_BIT;
        if now.saturating_sub(started_at) >= cooldown_ms {
            let next = HALF_OPEN_BIT | now;
            // Exactly one caller wins the CAS and becomes the HalfOpen probe.
            // Works both for `Open -> HalfOpen` after cooldown and for recovering
            // a cancelled/timed-out probe whose `HalfOpen` slot exceeded cooldown.
            self.inner
                .state
                .compare_exchange(s, next, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        } else {
            true // Still Open, or HalfOpen probe already in flight.
        }
    }

    /// Call after a successful dependency call. Resets the breaker to Closed.
    pub fn record_success(&self) {
        self.inner.failures.store(0, Ordering::Release);
        self.inner.state.store(0, Ordering::Release);
    }

    /// Call after a dependency error or timeout. Opens the breaker on threshold or failed probe.
    pub fn record_failure(&self) {
        let prev = self.inner.failures.fetch_add(1, Ordering::AcqRel);
        let cur = self.inner.state.load(Ordering::Acquire);
        if (cur & HALF_OPEN_BIT) != 0 {
            let _ = self.inner.state.compare_exchange(
                cur,
                now_ms(),
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
        } else if cur == 0 && prev.saturating_add(1) >= FAILURE_THRESHOLD {
            let _ =
                self.inner
                    .state
                    .compare_exchange(0, now_ms(), Ordering::AcqRel, Ordering::Relaxed);
        }
    }
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_closed() {
        let cb = CircuitBreaker::new();
        assert!(!cb.is_open());
        assert!(!cb.is_open_snapshot());
    }

    #[test]
    fn two_failures_stay_closed() {
        let cb = CircuitBreaker::new();
        cb.record_failure();
        cb.record_failure();
        assert!(!cb.is_open(), "2 failures: still closed");
        assert!(!cb.is_open_snapshot());
    }

    #[test]
    fn three_failures_open_the_breaker() {
        let cb = CircuitBreaker::new();
        cb.record_failure();
        cb.record_failure();
        cb.record_failure();
        assert!(cb.is_open(), "3 failures: should be open");
        assert!(cb.is_open_snapshot());
    }

    #[test]
    fn success_resets_to_closed() {
        let cb = CircuitBreaker::new();
        cb.record_failure();
        cb.record_failure();
        cb.record_failure();
        assert!(cb.is_open());
        cb.record_success();
        assert!(!cb.is_open());
        assert!(!cb.is_open_snapshot());
    }

    #[test]
    fn stays_open_before_cooldown() {
        let cb = CircuitBreaker::new();
        cb.record_failure();
        cb.record_failure();
        cb.record_failure();
        cb.inner.state.store(now_ms(), Ordering::Release);
        assert!(cb.is_open());
        assert!(cb.is_open_snapshot());
    }

    #[test]
    fn half_opens_for_single_probe_and_snapshot_is_readonly() {
        let cb = CircuitBreaker::new();
        cb.record_failure();
        cb.record_failure();
        cb.record_failure();
        assert!(cb.is_open_snapshot());

        std::thread::sleep(std::time::Duration::from_millis(20));

        // Read-only snapshot must NEVER consume the probe slot!
        assert!(cb.is_open_snapshot());
        assert!(cb.is_open_snapshot());

        // First caller after cooldown wins the single HalfOpen probe.
        assert!(!cb.is_open_with_cooldown(10));
        // Second concurrent caller must fast-fail while probe is active.
        assert!(cb.is_open_with_cooldown(10));
        assert!(cb.is_open_snapshot());

        // Failed probe re-opens the breaker.
        cb.record_failure();
        assert!(cb.is_open());
        assert_eq!(cb.inner.state.load(Ordering::Acquire) & HALF_OPEN_BIT, 0);

        // Cancelled probe (never calls record_success/record_failure) recovers after cooldown.
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!cb.is_open_with_cooldown(10));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!cb.is_open_with_cooldown(10));
        cb.record_success();
        assert!(!cb.is_open_snapshot());
    }
}
