//! LLM completion and streaming abstraction shared by offline fake and
//! OpenAI-compatible backends (Phase 6, ADR-009 R2).

use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::Stream;
use tokio::sync::mpsc;

/// `reason` strings are constructed by our code and never contain raw provider
/// response bodies or API keys.
#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("llm provider unavailable: {reason}")]
    Transient {
        reason: String,
        retry_after: Option<Duration>,
    },
    #[error("llm request rejected: {reason}")]
    Permanent { reason: String },
    #[error("invalid llm response: {reason}")]
    InvalidResponse { reason: String },
}

impl LlmError {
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

/// Prompt + generation parameters handed to an [`LlmProvider`].
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub max_output_tokens: u32,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LlmUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone)]
pub struct LlmCompletion {
    pub text: String,
    pub finish_reason: String,
    pub usage: Option<LlmUsage>,
}

/// Events yielded by [`LlmProvider::stream`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmStreamEvent {
    Delta(String),
    Usage(LlmUsage),
    Done { finish_reason: String },
}

pub type LlmTokenStream = Pin<Box<dyn Stream<Item = Result<LlmStreamEvent, LlmError>> + Send>>;

#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn model(&self) -> &str;
    async fn complete(&self, req: &LlmRequest) -> Result<LlmCompletion, LlmError>;
    async fn stream(&self, req: &LlmRequest) -> Result<LlmTokenStream, LlmError>;
}

/// Minimal `Stream` adapter over `tokio::sync::mpsc::Receiver` so we need no
/// `tokio-stream` dependency. Dropping this stream closes the channel and
/// signals the upstream producer task to cancel immediately.
pub(crate) struct ReceiverStream<T>(pub(crate) mpsc::Receiver<T>);

impl<T> Stream for ReceiverStream<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}
