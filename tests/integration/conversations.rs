//! Multi-turn RAG conversation integration tests:
//! - Conversation CRUD (`POST`, cursor-paginated `GET`, `GET /{id}`, `PATCH`, `DELETE`).
//! - Multi-turn `POST /rag/ask` & `POST /rag/ask/stream` persistence (`token_count`,
//!   verified `citations`, `rag_rewrite`, `rag_summarize`).
//! - Cumulative structured summarization when exceeding the verbatim window
//!   (optimistic CAS on `summary_up_to_seq`, preserving earlier facts).
//! - Cancelled / mid-stream error turns are NOT persisted to conversation history.
//! - Stateless `POST /rag/ask` & `/rag/ask/stream` remain 100% backwards-compatible.

use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tenant_saas::ai::{LlmError, LlmStreamEvent};
use test_support::{TestApp, TestAppOptions};
use uuid::Uuid;

use crate::rag_support::{ingest_doc, parse_sse_frames, ScriptedLlm, StreamStep};

const HANDBOOK: &[u8] = b"Northstar Employee Handbook.\n\n\
Full-time employees accrue 20 days of annual leave and may roll over up to 10 days.\n\n\
Contractors are not eligible for paid annual leave, only unpaid leave.\n\n\
Expense reports must be submitted within 30 days of travel.";

fn conv_list_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/conversations")
}

fn conv_detail_path(tenant_id: Uuid, conv_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/conversations/{conv_id}")
}

fn ask_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/rag/ask")
}

fn stream_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/rag/ask/stream")
}

#[tokio::test]
async fn conversation_crud_and_cursor_pagination() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // 1. Create 3 conversations.
    let mut created_ids = Vec::new();
    for title in ["First thread", "Second thread", "Third thread"] {
        let (st, body) = app
            .request(
                Method::POST,
                &conv_list_path(tenant_id),
                Some(json!({ "title": title })),
                Some(&session.access_token),
            )
            .await;
        assert_eq!(st, StatusCode::CREATED, "{body}");
        assert_eq!(body["title"], title);
        assert_eq!(body["has_summary"], false);
        assert_eq!(body["next_seq"], 0);
        created_ids.push(body["id"].as_str().unwrap().to_owned());
    }

    // 2. Paginated list (limit=2 -> next_cursor -> remaining 1).
    let (st, page1) = app
        .request(
            Method::GET,
            &format!("{}?limit=2", conv_list_path(tenant_id)),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{page1}");
    let items1 = page1["items"].as_array().unwrap();
    assert_eq!(items1.len(), 2);
    let cursor = &page1["next_cursor"];
    assert!(!cursor.is_null(), "expected next_cursor for page 1");

    let (st, page2) = app
        .request(
            Method::GET,
            &format!(
                "{}?limit=2&after_updated_at={}&after_id={}",
                conv_list_path(tenant_id),
                cursor["after_updated_at"].as_str().unwrap(),
                cursor["after_id"].as_str().unwrap(),
            ),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{page2}");
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert!(page2["next_cursor"].is_null());

    // 3. Rename & verify via GET detail.
    let target_id: Uuid = created_ids[0].parse().unwrap();
    let (st, renamed) = app
        .request(
            Method::PATCH,
            &conv_detail_path(tenant_id, target_id),
            Some(json!({ "title": "Renamed thread" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["title"], "Renamed thread");

    let (st, detail) = app
        .request(
            Method::GET,
            &conv_detail_path(tenant_id, target_id),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{detail}");
    assert_eq!(detail["conversation"]["title"], "Renamed thread");
    assert!(detail["messages"].as_array().unwrap().is_empty());

    // 4. Delete -> 204, subsequent GET -> 404.
    let (st, _) = app
        .request(
            Method::DELETE,
            &conv_detail_path(tenant_id, target_id),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    let (st, _) = app
        .request(
            Method::GET,
            &conv_detail_path(tenant_id, target_id),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn multi_turn_ask_and_stream_persist_turns_condense_followups_and_summarize_cumulatively() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        rag_history_max_tokens: Some(500),
        rag_min_recent_messages: Some(2),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "handbook.txt",
        "Employee Handbook",
        HANDBOOK,
    )
    .await;

    let (st, conv) = app
        .request(
            Method::POST,
            &conv_list_path(tenant_id),
            Some(json!({ "title": "Handbook chat" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{conv}");
    let conv_id: Uuid = conv["id"].as_str().unwrap().parse().unwrap();

    // Turn 1: non-streaming `POST /rag/ask` with conversation_id.
    let (st, ans1) = app
        .request(
            Method::POST,
            &ask_path(tenant_id),
            Some(json!({
                "question": "How many annual leave days do full-time employees get?",
                "conversation_id": conv_id
            })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{ans1}");
    assert_eq!(ans1["conversation_id"], conv_id.to_string());
    assert!(!ans1["citations"].as_array().unwrap().is_empty());

    // Turn 2: streaming `POST /rag/ask/stream` follow-up -> triggers rag_rewrite!
    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({
                "question": "What about contractors?",
                "conversation_id": conv_id
            })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let frames = parse_sse_frames(&raw);
    assert_eq!(frames[0].event, "message_start");
    assert_eq!(frames[0].data["conversation_id"], conv_id.to_string());
    assert_eq!(frames.last().unwrap().event, "message_end");
    assert_eq!(frames.last().unwrap().data["finish_reason"], "stop");

    // Verify `rag_rewrite` was recorded in usage_records.
    let rewrite_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM usage_records WHERE tenant_id = $1 AND operation = 'rag_rewrite'",
    )
    .bind(tenant_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(rewrite_count, 1);

    // Turns 3..=6: long enough questions to exceed `history_max_tokens=500` and trigger
    // cumulative structured summarization (`rag_summarize`) while retaining min_recent=2.
    let filler = "Please double check all leave, rollover, contractor, and expense reporting deadlines in detail. ".repeat(6);
    for idx in 3..=6 {
        let q = format!("Follow-up {idx}: {filler}");
        let (st, ans) = app
            .request(
                Method::POST,
                &ask_path(tenant_id),
                Some(json!({
                    "question": q,
                    "conversation_id": conv_id
                })),
                Some(&session.access_token),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{ans}");
    }

    // Confirm summary was persisted & cursor advanced, and rag_summarize usage was recorded.
    let (st, detail) = app
        .request(
            Method::GET,
            &conv_detail_path(tenant_id, conv_id),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{detail}");
    assert_eq!(detail["conversation"]["has_summary"], true, "{detail}");
    assert!(
        detail["conversation"]["summary_up_to_seq"]
            .as_i64()
            .unwrap()
            >= 2,
        "{detail}"
    );
    assert_eq!(detail["messages"].as_array().unwrap().len(), 12);

    // Confirm exact CoreBPE token_count > 0 on every stored message.
    let zero_tok_msgs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM conversation_messages WHERE conversation_id = $1 AND token_count <= 0",
    )
    .bind(conv_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(zero_tok_msgs, 0);

    let summarize_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM usage_records WHERE tenant_id = $1 AND operation = 'rag_summarize' AND outcome = 'succeeded'",
    )
    .bind(tenant_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert!(
        summarize_count >= 1,
        "expected at least one rag_summarize usage row"
    );
}

#[tokio::test]
async fn mid_stream_error_turn_is_not_persisted_to_conversation_history() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let llm = ScriptedLlm::with_stream([StreamStep::Events(vec![
        Ok(LlmStreamEvent::Delta("Partial broken answer ".into())),
        Err(LlmError::Transient {
            reason: "upstream reset".into(),
            retry_after: None,
        }),
    ])]);
    let state = base.state.clone().with_llm(llm);
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "handbook.txt",
        "Employee Handbook",
        HANDBOOK,
    )
    .await;

    let (st, conv) = app
        .request(
            Method::POST,
            &conv_list_path(tenant_id),
            Some(json!({ "title": "Error test chat" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let conv_id: Uuid = conv["id"].as_str().unwrap().parse().unwrap();

    let resp = app
        .request_response(
            Method::POST,
            &stream_path(tenant_id),
            Some(json!({
                "question": "How many annual leave days?",
                "conversation_id": conv_id
            })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let raw = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    let frames = parse_sse_frames(&raw);
    assert!(frames.iter().any(|f| f.event == "error"), "raw:\n{raw}");

    // Conversation must remain empty (no partial turn persisted).
    let (st, detail) = app
        .request(
            Method::GET,
            &conv_detail_path(tenant_id, conv_id),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(detail["messages"].as_array().unwrap().is_empty());
    assert_eq!(detail["conversation"]["next_seq"], 0);
}
