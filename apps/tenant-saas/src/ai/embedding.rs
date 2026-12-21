//! Embedding provider abstraction shared by the fake and OpenAI-compatible backends.

use std::future::Future;
use std::time::Duration;

use async_trait::async_trait;

/// `reason` strings are built by our code and never include a provider response body.
#[derive(Debug, thiserror::Error)]
pub enum EmbeddingError {
    #[error("embedding provider unavailable: {reason}")]
    Transient {
        reason: String,
        retry_after: Option<Duration>,
    },
    #[error("embedding request rejected: {reason}")]
    Permanent { reason: String },
    #[error("invalid embedding response: {reason}")]
    InvalidResponse { reason: String },
}

impl EmbeddingError {
    pub(crate) fn transient(reason: impl Into<String>) -> Self {
        Self::Transient {
            reason: reason.into(),
            retry_after: None,
        }
    }

    pub(crate) fn invalid(reason: impl Into<String>) -> Self {
        Self::InvalidResponse {
            reason: reason.into(),
        }
    }
}

/// Vectors plus optional provider-reported prompt token count (used by Phase 6
/// RAG usage tracking).
#[derive(Debug, Clone)]
pub struct EmbedOutput {
    pub vectors: Vec<Vec<f32>>,
    pub prompt_tokens: Option<u64>,
}

#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    fn provider_name(&self) -> &'static str {
        "unknown"
    }
    fn model(&self) -> &str;
    fn dim(&self) -> usize;
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError>;

    /// Like [`embed`], also returning provider-reported prompt tokens when
    /// available. Default delegates to [`embed`] so existing mocks need no changes.
    async fn embed_with_usage(&self, inputs: &[String]) -> Result<EmbedOutput, EmbeddingError> {
        let vectors = self.embed(inputs).await?;
        Ok(EmbedOutput {
            vectors,
            prompt_tokens: None,
        })
    }
}

/// Cumulative output of a completed [`embed_in_batches`] run.
#[derive(Debug, Clone)]
pub struct BatchEmbedOutput {
    pub vectors: Vec<Vec<f32>>,
    pub prompt_tokens: u64,
}

/// Result of [`embed_in_batches`] including early stop due to lease loss / cancellation.
#[derive(Debug, Clone)]
pub enum BatchEmbedOutcome {
    Complete(BatchEmbedOutput),
    Stopped { prompt_tokens: u64 },
}

/// Batch embedding error carrying any tokens already consumed in earlier batches.
#[derive(Debug)]
pub struct BatchEmbedError {
    pub error: EmbeddingError,
    pub prompt_tokens_spent: u64,
}

/// Maximum estimated token budget per OpenAI embeddings request (~100k < 300k hard API cap).
pub const EMBED_BATCH_TOKEN_BUDGET: usize = 100_000;
const MAX_BATCH_TRANSIENT_ATTEMPTS: u32 = 3;
const INPLACE_RETRY_BASE: Duration = Duration::from_millis(150);
const INPLACE_RETRY_MAX: Duration = Duration::from_secs(2);
const MAX_INPLACE_RETRY_AFTER: Duration = Duration::from_secs(5);

/// Count matches inputs, every vector has `dim` entries, every value is finite, and no
/// vector is all zeros.
pub fn validate_vectors(
    inputs: usize,
    dim: usize,
    vectors: &[Vec<f32>],
) -> Result<(), EmbeddingError> {
    if vectors.len() != inputs {
        return Err(EmbeddingError::invalid(
            "vector count does not match input count",
        ));
    }
    for v in vectors {
        if v.len() != dim {
            return Err(EmbeddingError::invalid("vector has wrong dimension"));
        }
        if v.iter().any(|x| !x.is_finite()) {
            return Err(EmbeddingError::invalid(
                "vector contains a non-finite value",
            ));
        }
        if v.iter().all(|x| *x == 0.0) {
            return Err(EmbeddingError::invalid("vector is all zeros"));
        }
    }
    Ok(())
}

fn estimated_input_tokens(s: &str) -> usize {
    s.len().div_ceil(3).max(1)
}

fn fallback_prompt_tokens(batch: &[String]) -> u64 {
    batch
        .iter()
        .map(|s| s.split_whitespace().count().max(1) as u64)
        .sum()
}

fn inplace_retry_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    let base = INPLACE_RETRY_BASE.saturating_mul(1 << attempt.saturating_sub(1).min(4));
    let capped = base.min(INPLACE_RETRY_MAX);
    let jitter = capped.mul_f64(0.5 + 0.5 * rand::random::<f64>());
    jitter.max(retry_after.unwrap_or_default().min(MAX_INPLACE_RETRY_AFTER))
}

/// Embeds `inputs` in sequential batches bounded by both `batch_size` and
/// [`EMBED_BATCH_TOKEN_BUDGET`], preserving order.
///
/// Transient errors are retried in-place up to 3 attempts total when any
/// `Retry-After` hint fits within `5s`, avoiding discarding earlier paid
/// batches on a single transient blip. Long `Retry-After` hints abort
/// immediately so the durable DB retry scheduler handles the wait.
///
/// Calls `on_batch` with cumulative embedded items after each completed batch;
/// returning `false` stops cleanly without extra provider calls while reporting
/// tokens already spent.
pub async fn embed_in_batches<F, Fut>(
    p: &dyn EmbeddingProvider,
    inputs: &[&str],
    batch_size: usize,
    mut on_batch: F,
) -> Result<BatchEmbedOutcome, BatchEmbedError>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = bool>,
{
    let max_items = batch_size.max(1);
    let mut out = Vec::with_capacity(inputs.len());
    let mut total_prompt_tokens = 0u64;
    let mut idx = 0usize;

    while idx < inputs.len() {
        let mut batch_end = idx;
        let mut batch_tokens = 0usize;
        while batch_end < inputs.len() && (batch_end - idx) < max_items {
            let next_tokens = estimated_input_tokens(inputs[batch_end]);
            if batch_end > idx
                && batch_tokens.saturating_add(next_tokens) > EMBED_BATCH_TOKEN_BUDGET
            {
                break;
            }
            batch_tokens = batch_tokens.saturating_add(next_tokens);
            batch_end += 1;
        }

        let batch: Vec<String> = inputs[idx..batch_end]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        idx = batch_end;

        let mut attempt = 0u32;
        let embed_out = loop {
            attempt += 1;
            match p.embed_with_usage(&batch).await {
                Ok(res) => break res,
                Err(EmbeddingError::Transient {
                    reason,
                    retry_after,
                }) => {
                    if retry_after.is_some_and(|d| d > MAX_INPLACE_RETRY_AFTER)
                        || attempt >= MAX_BATCH_TRANSIENT_ATTEMPTS
                    {
                        return Err(BatchEmbedError {
                            error: EmbeddingError::Transient {
                                reason,
                                retry_after,
                            },
                            prompt_tokens_spent: total_prompt_tokens,
                        });
                    }
                    tokio::time::sleep(inplace_retry_delay(attempt, retry_after)).await;
                }
                Err(error) => {
                    return Err(BatchEmbedError {
                        error,
                        prompt_tokens_spent: total_prompt_tokens,
                    });
                }
            }
        };

        if let Err(error) = validate_vectors(batch.len(), p.dim(), &embed_out.vectors) {
            return Err(BatchEmbedError {
                error,
                prompt_tokens_spent: total_prompt_tokens,
            });
        }
        let batch_used_tokens = embed_out
            .prompt_tokens
            .unwrap_or_else(|| fallback_prompt_tokens(&batch));
        total_prompt_tokens = total_prompt_tokens.saturating_add(batch_used_tokens);
        out.extend(embed_out.vectors);

        if !on_batch(out.len()).await {
            return Ok(BatchEmbedOutcome::Stopped {
                prompt_tokens: total_prompt_tokens,
            });
        }
    }

    Ok(BatchEmbedOutcome::Complete(BatchEmbedOutput {
        vectors: out,
        prompt_tokens: total_prompt_tokens,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn validate_vectors_rejects_bad_input() {
        let ok = vec![vec![1.0, 0.0]];
        assert!(validate_vectors(1, 2, &ok).is_ok());
        assert!(validate_vectors(2, 2, &ok).is_err(), "count");
        assert!(validate_vectors(1, 3, &ok).is_err(), "dim");
        assert!(
            validate_vectors(1, 2, &[vec![f32::NAN, 1.0]]).is_err(),
            "nan"
        );
        assert!(
            validate_vectors(1, 2, &[vec![f32::INFINITY, 1.0]]).is_err(),
            "inf"
        );
        assert!(
            validate_vectors(1, 2, &[vec![f32::NEG_INFINITY, 1.0]]).is_err(),
            "-inf"
        );
        assert!(validate_vectors(1, 2, &[vec![0.0, 0.0]]).is_err(), "zero");
        assert!(validate_vectors(0, 2, &[]).is_ok());
    }

    struct Recorder {
        sizes: Mutex<Vec<usize>>,
    }

    #[async_trait]
    impl EmbeddingProvider for Recorder {
        fn model(&self) -> &str {
            "rec"
        }
        fn dim(&self) -> usize {
            2
        }
        async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
            self.sizes.lock().unwrap().push(inputs.len());
            Ok(inputs
                .iter()
                .map(|s| vec![s.parse::<f32>().unwrap_or(0.0) + 1.0, 1.0])
                .collect())
        }
    }

    #[tokio::test]
    async fn batches_are_sequential_ordered_and_reported() {
        let p = Recorder {
            sizes: Mutex::new(vec![]),
        };
        let owned: Vec<String> = (0..70).map(|i| i.to_string()).collect();
        let inputs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let progress = Mutex::new(Vec::new());
        let BatchEmbedOutcome::Complete(out) = embed_in_batches(&p, &inputs, 32, |n| {
            progress.lock().unwrap().push(n);
            async { true }
        })
        .await
        .unwrap() else {
            panic!("expected Complete");
        };

        assert_eq!(*p.sizes.lock().unwrap(), vec![32, 32, 6]);
        assert_eq!(*progress.lock().unwrap(), vec![32, 64, 70]);
        assert_eq!(out.vectors.len(), 70);
        assert!(out.prompt_tokens >= 70);
        for (i, v) in out.vectors.iter().enumerate() {
            assert_eq!(v[0], i as f32 + 1.0);
        }
    }

    #[tokio::test]
    async fn stops_early_when_batch_control_returns_false() {
        let p = Recorder {
            sizes: Mutex::new(vec![]),
        };
        let owned: Vec<String> = (0..70).map(|i| i.to_string()).collect();
        let inputs: Vec<&str> = owned.iter().map(String::as_str).collect();
        let progress = Mutex::new(Vec::new());
        let out = embed_in_batches(&p, &inputs, 32, |n| {
            progress.lock().unwrap().push(n);
            async { false }
        })
        .await
        .unwrap();

        assert!(matches!(out, BatchEmbedOutcome::Stopped { .. }));
        assert_eq!(*p.sizes.lock().unwrap(), vec![32]);
        assert_eq!(*progress.lock().unwrap(), vec![32]);
    }

    #[tokio::test]
    async fn empty_input_makes_no_calls() {
        let p = Recorder {
            sizes: Mutex::new(vec![]),
        };
        let BatchEmbedOutcome::Complete(out) = embed_in_batches(&p, &[], 32, |_| async { true })
            .await
            .unwrap()
        else {
            panic!("expected Complete");
        };
        assert!(out.vectors.is_empty());
        assert_eq!(out.prompt_tokens, 0);
        assert!(p.sizes.lock().unwrap().is_empty());
    }

    struct FlakySecondBatchProvider {
        calls: Mutex<Vec<Vec<String>>>,
        failed_once: std::sync::atomic::AtomicBool,
    }

    #[async_trait]
    impl EmbeddingProvider for FlakySecondBatchProvider {
        fn provider_name(&self) -> &'static str {
            "flaky"
        }
        fn model(&self) -> &str {
            "m"
        }
        fn dim(&self) -> usize {
            2
        }
        async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
            self.calls.lock().unwrap().push(inputs.to_vec());
            if inputs.first().map(String::as_str) == Some("2")
                && !self
                    .failed_once
                    .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                return Err(EmbeddingError::Transient {
                    reason: "429".into(),
                    retry_after: Some(Duration::from_millis(5)),
                });
            }
            Ok(inputs
                .iter()
                .map(|s| vec![s.parse::<f32>().unwrap_or(0.0) + 1.0, 1.0])
                .collect())
        }
        async fn embed_with_usage(&self, inputs: &[String]) -> Result<EmbedOutput, EmbeddingError> {
            let vectors = self.embed(inputs).await?;
            Ok(EmbedOutput {
                vectors,
                prompt_tokens: Some(inputs.len() as u64 * 10),
            })
        }
    }

    #[tokio::test]
    async fn single_batch_429_retries_in_place_without_discarding_prior_batches() {
        let p = FlakySecondBatchProvider {
            calls: Mutex::new(Vec::new()),
            failed_once: std::sync::atomic::AtomicBool::new(false),
        };
        let owned: Vec<String> = (0..5).map(|i| i.to_string()).collect();
        let inputs: Vec<&str> = owned.iter().map(String::as_str).collect();

        let BatchEmbedOutcome::Complete(out) = embed_in_batches(&p, &inputs, 2, |_| async { true })
            .await
            .unwrap()
        else {
            panic!("expected Complete");
        };

        assert_eq!(out.vectors.len(), 5);
        assert_eq!(out.prompt_tokens, 50);
        // Batch 0 (`["0", "1"]`) was NOT re-called; only batch 1 (`["2", "3"]`) retried once.
        let calls = p.calls.lock().unwrap();
        assert_eq!(
            *calls,
            vec![
                vec!["0".to_string(), "1".to_string()],
                vec!["2".to_string(), "3".to_string()],
                vec!["2".to_string(), "3".to_string()],
                vec!["4".to_string()],
            ]
        );
    }

    #[tokio::test]
    async fn batches_respect_per_request_token_budget() {
        let p = Recorder {
            sizes: Mutex::new(Vec::new()),
        };
        // 150,000 ASCII chars ~ 50,000 estimated tokens -> 2 inputs would hit budget (~100k),
        // 3 inputs would exceed EMBED_BATCH_TOKEN_BUDGET even when batch_size = 32.
        let big = "a".repeat(150_000);
        let inputs = vec![big.as_str(), big.as_str(), big.as_str()];
        let BatchEmbedOutcome::Complete(out) =
            embed_in_batches(&p, &inputs, 32, |_| async { true })
                .await
                .unwrap()
        else {
            panic!("expected Complete");
        };
        assert_eq!(out.vectors.len(), 3);
        assert_eq!(*p.sizes.lock().unwrap(), vec![2, 1]);
    }
}
