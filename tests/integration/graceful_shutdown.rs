//! Phase 7 integration tests for `tenant-saas-api` coordinated graceful shutdown
//! (`routes::serve_with_shutdown`, ADR-010 H8, design §16.5).
//!
//! Verifies over a real TCP listener:
//! 1. Shutdown signal immediately flips `/health/ready` → `503 {"status": "draining"}`
//!    while `/health/live` stays `200 {"status": "ok"}`.
//! 2. An in-flight HTTP request finishes cleanly within the drain/grace window (`200 OK`).
//! 3. A long-lived hanging SSE stream receives a clean terminal `message_end`
//!    (`finish_reason = "shutdown"`), drops its upstream LLM, and releases its stream slot
//!    when the grace deadline expires.
//! 4. PostgreSQL pools are closed cleanly when `serve_with_shutdown` returns.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use serde_json::{json, Value};
use tenant_saas::routes::serve_with_shutdown;
use test_support::{TestApp, TestAppOptions};
use tokio::sync::Notify;

use crate::rag_support::{ingest_doc, parse_sse_frames, CompleteStep, ScriptedLlm, StreamStep};

#[tokio::test]
async fn graceful_shutdown_flips_readiness_drains_http_cancels_sse_and_closes_db_pool() {
    let Some(base) = TestApp::spawn_with_options(TestAppOptions {
        shutdown_readiness_drain_secs: Some(1),
        shutdown_grace_secs: Some(1),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let ask_started = Arc::new(Notify::new());
    let ask_release = Arc::new(Notify::new());
    let sse_dropped = Arc::new(AtomicBool::new(false));
    let sse_drop_notify = Arc::new(Notify::new());

    let llm = ScriptedLlm::with_complete_and_stream(
        [CompleteStep::GatedOk {
            started: Arc::clone(&ask_started),
            release: Arc::clone(&ask_release),
            text: "Drained cleanly [1].".into(),
        }],
        [StreamStep::HangAfterFirst {
            first_text: "Streaming before shutdown ".into(),
            dropped: Arc::clone(&sse_dropped),
            drop_notify: Arc::clone(&sse_drop_notify),
        }],
    );

    let state = base.state.clone().with_llm(llm);
    let app = base.with_state(state.clone());

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "shutdown.txt",
        "Shutdown Runbook",
        b"Graceful shutdown drains active HTTP requests before closing pools.",
    )
    .await;

    // Bind ephemeral local TCP port and start the real Axum server.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let shutdown_notify = Arc::new(Notify::new());
    let trigger = Arc::clone(&shutdown_notify);
    let server_state = state.clone();
    let server_task = tokio::spawn(async move {
        serve_with_shutdown(listener, server_state, async move {
            trigger.notified().await;
        })
        .await
    });

    let client = reqwest::Client::new();

    // 0. Sanity: /health/ready is 200 BEFORE shutdown.
    let ready_before = client
        .get(format!("{base_url}/health/ready"))
        .send()
        .await
        .unwrap();
    assert_eq!(ready_before.status(), 200);

    // 1. Start an in-flight slow HTTP request (holds until ask_release fires).
    let ask_client = client.clone();
    let ask_url = format!("{base_url}/api/v1/tenants/{tenant_id}/rag/ask");
    let ask_token = session.access_token.clone();
    let ask_handle = tokio::spawn(async move {
        ask_client
            .post(ask_url)
            .bearer_auth(ask_token)
            .json(&json!({ "question": "How does graceful shutdown drain?" }))
            .send()
            .await
            .expect("ask request must complete during drain")
    });
    tokio::time::timeout(Duration::from_secs(5), ask_started.notified())
        .await
        .expect("in-flight /rag/ask should reach LLM");

    // 2. Start an active hanging SSE stream.
    let sse_client = client.clone();
    let sse_url = format!("{base_url}/api/v1/tenants/{tenant_id}/rag/ask/stream");
    let sse_token = session.access_token.clone();
    let sse_handle = tokio::spawn(async move {
        let resp = sse_client
            .post(sse_url)
            .bearer_auth(sse_token)
            .json(&json!({ "question": "How does graceful shutdown drain?" }))
            .send()
            .await
            .expect("sse connect");
        assert_eq!(resp.status(), 200);
        resp.text().await.expect("read full sse body")
    });

    // Wait until the SSE stream is actively holding its per-tenant slot.
    tokio::time::timeout(Duration::from_secs(5), async {
        while state.tenant_stream_slots.total_active() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("SSE stream should become active");

    // 3. Trigger graceful shutdown!
    shutdown_notify.notify_waiters();

    // Wait briefly for shutdown coordinator to flip the atomic flag.
    tokio::time::timeout(Duration::from_secs(2), async {
        while !state.is_shutting_down() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("shutting_down flag must flip immediately");

    // 4. During readiness drain window: /health/ready -> 503 {"status": "draining"}, /health/live -> 200.
    let ready_draining = client
        .get(format!("{base_url}/health/ready"))
        .send()
        .await
        .unwrap();
    assert_eq!(ready_draining.status(), 503);
    let ready_json: Value = ready_draining.json().await.unwrap();
    assert_eq!(ready_json["status"], "draining");

    let live_draining = client
        .get(format!("{base_url}/health/live"))
        .send()
        .await
        .unwrap();
    assert_eq!(live_draining.status(), 200);

    // 5. Release the in-flight /rag/ask request and assert it finishes with 200 OK!
    ask_release.notify_waiters();
    let ask_resp = tokio::time::timeout(Duration::from_secs(5), ask_handle)
        .await
        .expect("in-flight HTTP request must finish cleanly")
        .unwrap();
    assert_eq!(ask_resp.status(), 200);
    let ask_body: Value = ask_resp.json().await.unwrap();
    assert_eq!(ask_body["answer"], "Drained cleanly [1].");

    // 6. Wait for the SSE stream to be closed cleanly at the grace deadline.
    let sse_body = tokio::time::timeout(Duration::from_secs(5), sse_handle)
        .await
        .expect("SSE stream must close cleanly on grace deadline")
        .unwrap();
    let frames = parse_sse_frames(&sse_body);
    assert!(
        frames
            .iter()
            .any(|f| f.event == "message_end" && f.data["finish_reason"] == "shutdown"),
        "expected message_end(shutdown) frame, got:\n{sse_body}"
    );
    assert!(
        sse_dropped.load(Ordering::SeqCst),
        "upstream LLM stream must be dropped on shutdown"
    );

    // 7. Server exits cleanly and closes the DB pool.
    let server_res = tokio::time::timeout(Duration::from_secs(5), server_task)
        .await
        .expect("server must exit after draining")
        .unwrap();
    assert!(
        server_res.is_ok(),
        "serve_with_shutdown returned error: {server_res:?}"
    );
    assert!(
        state.db.is_closed(),
        "PostgreSQL pool must be closed on API shutdown"
    );
}
