//! Phase 6 integration tests for SSE streaming `POST /tenants/{id}/rag/ask/stream`.
//!
//! Covers:
//! - Full ordered SSE wire format: `message_start` (with metadata-only `sources`
//!   preview) -> `token+` -> verified `citation+` (hallucinated `[99]` dropped)
//!   -> `usage` -> `message_end`.
//! - Zero-context stream short-circuits with 0 LLM calls.
//! - Mid-stream provider error emits safe `event: error` + `message_end(error)`
//!   and records `outcome = 'failed'`.
//! - Client disconnect drops upstream LLM stream immediately, frees the stream
//!   concurrency slot, and persists `outcome = 'cancelled'`.
//! - Concurrency cap (`with_rag_stream_slots(1)`) returns `429 RATE_LIMITED`
//!   with `Retry-After: 5` on concurrent overflow.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tenant_saas::{
    ai::{LlmError, LlmStreamEvent, LlmUsage},
    domain::rag::{NO_CONTEXT_ANSWER, PROMPT_VERSION},
};
use test_support::TestApp;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::rag_support::{ingest_doc, parse_sse_frames, ScriptedLlm, StreamStep};

const DOC_TEXT: &[u8] =
    b"Aurora security manual: TLS 1.3 is mandatory for all external endpoints and API keys rotate every 90 days.";

fn stream_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/rag/ask/stream")
}

#[tokio::test]
async fn stream_emits_ordered_sse_frames_with_sources_preview_and_verified_citations() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let llm = ScriptedLlm::with_stream([
        // Verify 1 pre-stream transient retry succeeds cleanly before tokens flow.
        StreamStep::Transient(Some(Duration::from_millis(10))),
        StreamStep::Events(vec![
            Ok(LlmStreamEvent::Delta("TLS 1.3 is mandatory ".into())),
            Ok(LlmStreamEvent::Delta(
                "per [S1] (ignore [S99] and [11]).".into(),
            )),
            Ok(LlmStreamEvent::Usage(LlmUsage {
                input_tokens: 90,
                output_tokens: 14,
            })),
            Ok(LlmStreamEvent::Done {
                finish_reason: "stop".into(),
            }),
        ]),
    ]);
    let state = base.state.clone().with_llm(llm.clone());
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let doc_id = ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "security.txt",
        "Security Manual",
        DOC_TEXT,
    )
    .await;

    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "What TLS version is required?" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.contains("text/event-stream"),
        "unexpected content-type: {ct}"
    );

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8(bytes.to_vec()).unwrap();
    let frames = parse_sse_frames(&raw);

    let names: Vec<&str> = frames.iter().map(|f| f.event.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "message_start",
            "token",
            "token",
            "citation",
            "usage",
            "message_end"
        ],
        "raw SSE:\n{raw}"
    );

    // 1. message_start contains metadata-only sources preview (no chunk text / no object_key).
    let start = &frames[0].data;
    assert_eq!(start["prompt_version"], PROMPT_VERSION);
    assert_eq!(start["retrieval_mode"], "hybrid");
    assert_eq!(start["model"], "scripted-gpt");
    let preview = start["sources"].as_array().unwrap();
    assert_eq!(preview.len(), 1);
    assert_eq!(preview[0]["index"], 1);
    assert_eq!(preview[0]["source_id"], "S1");
    assert_eq!(preview[0]["document_id"], doc_id.to_string());
    assert_eq!(preview[0]["title"], "Security Manual");
    assert!(preview[0].get("content").is_none());
    assert!(preview[0].get("object_key").is_none());
    assert!(
        !start.to_string().contains("TLS 1.3 is mandatory"),
        "message_start must never include chunk body text"
    );

    // 2. Concatenated token frames form the complete answer.
    let answer: String = frames
        .iter()
        .filter(|f| f.event == "token")
        .map(|f| f.data["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        answer,
        "TLS 1.3 is mandatory per [S1] (ignore [S99] and [11])."
    );

    // 3. Verified citation frame drops hallucinated [S99] and bare [11] and emits only [S1].
    let cite = &frames[3].data;
    assert_eq!(cite["index"], 1);
    assert_eq!(cite["source_id"], "S1");
    assert_eq!(cite["document_id"], doc_id.to_string());
    assert_eq!(cite["chunk_index"], 0);

    // 4. Usage + message_end.
    assert_eq!(frames[4].data["input_tokens"], 90);
    assert_eq!(frames[4].data["output_tokens"], 14);
    assert_eq!(frames[5].data["finish_reason"], "stop");
    assert_eq!(
        llm.call_count(),
        2,
        "expected 1 pre-stream retry + 1 success"
    );

    // 5. Usage row persisted asynchronously after stream completion.
    let request_id = start["request_id"].as_str().unwrap();
    // Wait until producer releases its slot (guaranteeing DB commit finished).
    let _permits = tokio::time::timeout(
        Duration::from_secs(3),
        app.state
            .rag_stream_slots
            .acquire_many(app.state.config.rag.max_concurrent_streams as u32),
    )
    .await
    .expect("producer must finish and release slot")
    .unwrap();

    let (op, outcome, in_tok, out_tok): (String, String, i32, i32) = sqlx::query_as(
        "SELECT operation, outcome, input_tokens, output_tokens \
           FROM usage_records WHERE tenant_id = $1 AND request_id = $2",
    )
    .bind(tenant_id)
    .bind(request_id)
    .fetch_one(app.owner())
    .await
    .expect("stream usage_records row must exist");
    assert_eq!(op, "rag_stream");
    assert_eq!(outcome, "succeeded");
    assert_eq!(in_tok, 90);
    assert_eq!(out_tok, 14);
}

#[tokio::test]
async fn stream_zero_context_short_circuits_without_calling_llm() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let llm = ScriptedLlm::with_stream([]);
    let state = base.state.clone().with_llm(llm.clone());
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "Any secret info?" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let frames = parse_sse_frames(std::str::from_utf8(&bytes).unwrap());
    let names: Vec<&str> = frames.iter().map(|f| f.event.as_str()).collect();
    assert_eq!(
        names,
        vec!["message_start", "token", "usage", "message_end"]
    );
    assert_eq!(frames[0].data["sources"], json!([]));
    assert_eq!(frames[1].data["text"], NO_CONTEXT_ANSWER);
    assert_eq!(frames[3].data["finish_reason"], "no_context");
    assert_eq!(llm.call_count(), 0);
}

#[tokio::test]
async fn stream_mid_stream_provider_error_emits_safe_error_and_records_failed() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let llm = ScriptedLlm::with_stream([StreamStep::Events(vec![
        Ok(LlmStreamEvent::Delta("Partial token ".into())),
        Err(LlmError::Transient {
            reason: "upstream-secret-diagnostic-string".into(),
            retry_after: None,
        }),
    ])]);
    let state = base.state.clone().with_llm(llm).with_rag_stream_slots(1);
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let _doc = ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "security.txt",
        "Security Manual",
        DOC_TEXT,
    )
    .await;

    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "TLS version" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        !raw.contains("upstream-secret-diagnostic-string"),
        "internal error detail must never leak to SSE client: {raw}"
    );
    let frames = parse_sse_frames(&raw);
    let names: Vec<&str> = frames.iter().map(|f| f.event.as_str()).collect();
    assert_eq!(
        names,
        vec!["message_start", "token", "error", "message_end"]
    );
    assert_eq!(frames[2].data["code"], "LLM_UNAVAILABLE");
    assert_eq!(frames[3].data["finish_reason"], "error");

    // Wait for producer to release its slot -> usage_records row committed.
    let _permit =
        tokio::time::timeout(Duration::from_secs(3), app.state.rag_stream_slots.acquire())
            .await
            .expect("slot released")
            .unwrap();

    let request_id = frames[0].data["request_id"].as_str().unwrap();
    let outcome: String = sqlx::query_scalar(
        "SELECT outcome FROM usage_records WHERE tenant_id = $1 AND request_id = $2",
    )
    .bind(tenant_id)
    .bind(request_id)
    .fetch_one(app.owner())
    .await
    .expect("failed stream usage row");
    assert_eq!(outcome, "failed");
}

#[tokio::test]
async fn stream_client_disconnect_cancels_upstream_and_records_cancelled() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let dropped = Arc::new(AtomicBool::new(false));
    let drop_notify = Arc::new(Notify::new());
    let llm = ScriptedLlm::with_stream([StreamStep::HangAfterFirst {
        first_text: "First chunk ".into(),
        dropped: dropped.clone(),
        drop_notify: drop_notify.clone(),
    }]);
    let state = base.state.clone().with_llm(llm).with_rag_stream_slots(1);
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let _doc = ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "security.txt",
        "Security Manual",
        DOC_TEXT,
    )
    .await;

    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "TLS version" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    // Read incrementally until the first token arrives, then drop the body
    // to simulate client disconnect mid-stream.
    let mut body = resp.into_body();
    let mut received = String::new();
    while !received.contains("First chunk ") {
        let frame = tokio::time::timeout(Duration::from_secs(3), body.frame())
            .await
            .expect("timed out waiting for first SSE token")
            .expect("stream ended unexpectedly")
            .expect("body frame ok");
        if let Ok(data) = frame.into_data() {
            received.push_str(std::str::from_utf8(&data).unwrap());
        }
    }
    let frames_so_far = parse_sse_frames(&received);
    let request_id = frames_so_far[0].data["request_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Disconnect client.
    drop(body);

    // Upstream LLM stream must be dropped promptly.
    if !dropped.load(Ordering::SeqCst) {
        tokio::time::timeout(Duration::from_secs(2), drop_notify.notified())
            .await
            .expect("upstream LLM stream must be cancelled promptly on disconnect");
    }
    assert!(dropped.load(Ordering::SeqCst));

    // Acquiring the sole semaphore slot proves the producer finished
    // `finish_cancelled` (usage persistence) and did not leak the permit.
    let _permit =
        tokio::time::timeout(Duration::from_secs(3), app.state.rag_stream_slots.acquire())
            .await
            .expect("stream slot must be released after disconnect")
            .unwrap();

    let (op, outcome, in_tok, out_tok): (String, String, i32, i32) = sqlx::query_as(
        "SELECT operation, outcome, input_tokens, output_tokens \
           FROM usage_records WHERE tenant_id = $1 AND request_id = $2",
    )
    .bind(tenant_id)
    .bind(&request_id)
    .fetch_one(app.owner())
    .await
    .expect("cancelled usage_records row must exist");
    assert_eq!(op, "rag_stream");
    assert_eq!(outcome, "cancelled");
    assert!(in_tok > 0);
    assert!(out_tok > 0);
}

#[tokio::test]
async fn stream_concurrency_cap_returns_429_with_retry_after() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let dropped = Arc::new(AtomicBool::new(false));
    let drop_notify = Arc::new(Notify::new());
    let llm = ScriptedLlm::with_stream([
        StreamStep::HangAfterFirst {
            first_text: "Holding slot ".into(),
            dropped: dropped.clone(),
            drop_notify: drop_notify.clone(),
        },
        StreamStep::Events(vec![
            Ok(LlmStreamEvent::Delta("Recovered [S1].".into())),
            Ok(LlmStreamEvent::Done {
                finish_reason: "stop".into(),
            }),
        ]),
    ]);
    let state = base.state.clone().with_llm(llm).with_rag_stream_slots(1);
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let _doc = ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "security.txt",
        "Security Manual",
        DOC_TEXT,
    )
    .await;

    // 1. Open stream #1 and read its first chunk so it actively holds the single slot.
    let resp1 = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "TLS version" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp1.status(), StatusCode::OK);
    let mut body1 = resp1.into_body();
    let _first_frame = tokio::time::timeout(Duration::from_secs(3), body1.frame())
        .await
        .expect("stream #1 starts")
        .unwrap()
        .unwrap();

    // 2. Concurrent stream #2 hits the concurrency cap -> 429 + Retry-After: 5.
    let (status2, err2, headers2) = app
        .request_full(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "TLS version" })),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status2, StatusCode::TOO_MANY_REQUESTS, "{err2}");
    assert_eq!(err2["error"]["code"], "RATE_LIMITED");
    assert_eq!(
        headers2.get("retry-after").and_then(|v| v.to_str().ok()),
        Some("5")
    );

    // 3. Drop stream #1, wait for slot release, confirm stream #3 succeeds.
    drop(body1);
    let permit = tokio::time::timeout(Duration::from_secs(3), app.state.rag_stream_slots.acquire())
        .await
        .expect("slot freed after stream #1 ends")
        .unwrap();
    drop(permit);

    let resp3 = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({ "question": "TLS version" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp3.status(), StatusCode::OK);
}
