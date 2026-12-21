//! Shared fixtures, scripted LLM provider, and SSE parser for Phase 6 RAG tests.

use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use axum::http::StatusCode;
use common_messaging::IngestionEvent;
use futures_util::Stream;
use serde_json::Value;
use tenant_saas::{
    ai::{
        LlmCompletion, LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage,
    },
    services::ingestion_service::{self, IngestionDeps, ProcessOutcome},
};
use test_support::TestApp;
use tokio::sync::{mpsc, Notify};
use uuid::Uuid;

/// Uploads a document and runs the real ingestion pipeline so chunks are live.
pub async fn ingest_doc(
    app: &TestApp,
    tenant_id: Uuid,
    token: &str,
    filename: &str,
    title: &str,
    content: &[u8],
) -> Uuid {
    let (status, body) = app
        .upload_file(tenant_id, token, filename, content, Some(title))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "upload failed: {body}");
    let document_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let deps = IngestionDeps::new(app.state.clone(), format!("rag-test-{}", Uuid::new_v4()));
    let out =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, document_id))
            .await;
    assert!(
        matches!(out, ProcessOutcome::Succeeded { .. }),
        "ingestion failed: {out:?}"
    );
    document_id
}

/// Drops a dedicated test schema cleanly via `db_owner`.
pub async fn drop_schema(app: &TestApp, schema_name: &str) {
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(app.owner())
    .await
    .expect("drop test schema");
}

// ── ScriptedLlm ───────────────────────────────────────────────────────────────

pub enum CompleteStep {
    Ok {
        text: String,
        finish_reason: String,
        usage: Option<LlmUsage>,
    },
    /// Pauses after signalling `started`, resumes once `release` is notified.
    GatedOk {
        started: Arc<Notify>,
        release: Arc<Notify>,
        text: String,
    },
    Transient(Option<Duration>),
}

pub enum StreamStep {
    Events(Vec<Result<LlmStreamEvent, LlmError>>),
    Transient(Option<Duration>),
    /// Emits `first_text`, then parks until dropped (setting `dropped` + notifying).
    HangAfterFirst {
        first_text: String,
        dropped: Arc<AtomicBool>,
        drop_notify: Arc<Notify>,
    },
}

pub struct ScriptedLlm {
    model: String,
    complete_steps: Mutex<VecDeque<CompleteStep>>,
    stream_steps: Mutex<VecDeque<StreamStep>>,
    pub calls: AtomicUsize,
    pub requests: Mutex<Vec<LlmRequest>>,
}

impl ScriptedLlm {
    pub fn with_complete(steps: impl IntoIterator<Item = CompleteStep>) -> Arc<Self> {
        Arc::new(Self {
            model: "scripted-gpt".into(),
            complete_steps: Mutex::new(steps.into_iter().collect()),
            stream_steps: Mutex::new(VecDeque::new()),
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        })
    }

    pub fn with_stream(steps: impl IntoIterator<Item = StreamStep>) -> Arc<Self> {
        Arc::new(Self {
            model: "scripted-gpt".into(),
            complete_steps: Mutex::new(VecDeque::new()),
            stream_steps: Mutex::new(steps.into_iter().collect()),
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        })
    }

    pub fn with_complete_and_stream(
        complete: impl IntoIterator<Item = CompleteStep>,
        stream: impl IntoIterator<Item = StreamStep>,
    ) -> Arc<Self> {
        Arc::new(Self {
            model: "scripted-gpt".into(),
            complete_steps: Mutex::new(complete.into_iter().collect()),
            stream_steps: Mutex::new(stream.into_iter().collect()),
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        })
    }

    pub fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn captured_requests(&self) -> Vec<LlmRequest> {
        self.requests.lock().unwrap().clone()
    }
}

struct GuardedReceiverStream {
    rx: mpsc::Receiver<Result<LlmStreamEvent, LlmError>>,
    dropped: Option<(Arc<AtomicBool>, Arc<Notify>)>,
}

impl Stream for GuardedReceiverStream {
    type Item = Result<LlmStreamEvent, LlmError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

impl Drop for GuardedReceiverStream {
    fn drop(&mut self) {
        if let Some((flag, notify)) = self.dropped.take() {
            flag.store(true, Ordering::SeqCst);
            notify.notify_waiters();
        }
    }
}

#[async_trait]
impl LlmProvider for ScriptedLlm {
    fn provider_name(&self) -> &'static str {
        "scripted"
    }

    fn model(&self) -> &str {
        &self.model
    }

    async fn complete(&self, req: &LlmRequest) -> Result<LlmCompletion, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(req.clone());
        let step = self
            .complete_steps
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| CompleteStep::Ok {
                text: "Default scripted answer [1].".into(),
                finish_reason: "stop".into(),
                usage: Some(LlmUsage {
                    input_tokens: 40,
                    output_tokens: 10,
                }),
            });
        match step {
            CompleteStep::Ok {
                text,
                finish_reason,
                usage,
            } => Ok(LlmCompletion {
                text,
                finish_reason,
                usage,
            }),
            CompleteStep::GatedOk {
                started,
                release,
                text,
            } => {
                started.notify_waiters();
                release.notified().await;
                Ok(LlmCompletion {
                    text,
                    finish_reason: "stop".into(),
                    usage: Some(LlmUsage {
                        input_tokens: 50,
                        output_tokens: 12,
                    }),
                })
            }
            CompleteStep::Transient(retry_after) => Err(LlmError::Transient {
                reason: "scripted transient outage".into(),
                retry_after,
            }),
        }
    }

    async fn stream(&self, req: &LlmRequest) -> Result<LlmTokenStream, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(req.clone());
        let step = self
            .stream_steps
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                StreamStep::Events(vec![
                    Ok(LlmStreamEvent::Delta("Scripted ".into())),
                    Ok(LlmStreamEvent::Delta("stream [1].".into())),
                    Ok(LlmStreamEvent::Usage(LlmUsage {
                        input_tokens: 45,
                        output_tokens: 9,
                    })),
                    Ok(LlmStreamEvent::Done {
                        finish_reason: "stop".into(),
                    }),
                ])
            });
        match step {
            StreamStep::Events(events) => {
                let (tx, rx) = mpsc::channel(16);
                tokio::spawn(async move {
                    for ev in events {
                        if tx.send(ev).await.is_err() {
                            return;
                        }
                    }
                });
                Ok(Box::pin(GuardedReceiverStream { rx, dropped: None }))
            }
            StreamStep::Transient(retry_after) => Err(LlmError::Transient {
                reason: "scripted stream transient".into(),
                retry_after,
            }),
            StreamStep::HangAfterFirst {
                first_text,
                dropped,
                drop_notify,
            } => {
                let (tx, rx) = mpsc::channel(4);
                tokio::spawn(async move {
                    if tx
                        .send(Ok(LlmStreamEvent::Delta(first_text)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    // Park until receiver closes (client disconnect).
                    tx.closed().await;
                });
                Ok(Box::pin(GuardedReceiverStream {
                    rx,
                    dropped: Some((dropped, drop_notify)),
                }))
            }
        }
    }
}

// ── SSE Wire Parser ───────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct SseFrame {
    pub event: String,
    pub data: Value,
}

/// Parses an SSE response body into `(event, json_data)` frames, skipping
/// keep-alive comments (`: ...`).
pub fn parse_sse_frames(raw: &str) -> Vec<SseFrame> {
    let mut frames = Vec::new();
    let normalized = raw.replace("\r\n", "\n");
    for block in normalized.split("\n\n") {
        let mut event = String::new();
        let mut data_lines = Vec::new();
        for line in block.lines() {
            if line.starts_with(':') || line.trim().is_empty() {
                continue;
            }
            if let Some(ev) = line.strip_prefix("event:") {
                event = ev.trim().to_owned();
            } else if let Some(d) = line.strip_prefix("data:") {
                data_lines.push(d.trim());
            }
        }
        if !event.is_empty() && !data_lines.is_empty() {
            let joined = data_lines.join("\n");
            let data: Value = serde_json::from_str(&joined)
                .unwrap_or_else(|e| panic!("invalid JSON in SSE `{event}`: {e}: {joined}"));
            frames.push(SseFrame { event, data });
        }
    }
    frames
}
