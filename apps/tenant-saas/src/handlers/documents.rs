//! `/documents` — upload, list, get, status, and delete documents.
//!
//! Merged into the existing `{tenant_id}` sub-router in `routes.rs` so the
//! `TenantCtx` extractor resolves the membership from the path parameter.

use axum::{
    extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use common_auth::Permission;
use common_errors::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::{client_ip::RequestAuditMeta, extractors::TenantCtx},
    domain::document::{DocumentStatus, DocumentTitle, OriginalFilename, SupportedFormat},
    repositories::document_repo::{Cursor, DocumentRow},
    services::{
        document_service::{self, ListQuery, StagedUpload},
        rate_limiter::{with_rate_limit_headers, RateLimitClass},
    },
};

/// 1 MiB headroom above `max_upload_bytes` for multipart overhead (boundary,
/// headers, `title` field).
const BODY_LIMIT_HEADROOM: u64 = 1_048_576;

/// Bounds the `title` multipart part so a malicious client cannot force a
/// multi-megabyte allocation in RAM before `DocumentTitle::parse` runs.
const MAX_TITLE_FIELD_BYTES: usize = 4096;

/// Extractor that enforces validation checks 1 and 2 before parsing the body:
///
/// 1. Content-Type must be `multipart/form-data` (415 `UNSUPPORTED_MEDIA_TYPE`).
/// 2. Declared `Content-Length` must be within `max_upload_bytes + 1 MiB` (413 `PAYLOAD_TOO_LARGE`).
pub struct MultipartUpload(pub Multipart);

impl FromRequest<AppState> for MultipartUpload {
    type Rejection = AppError;

    async fn from_request(req: Request, state: &AppState) -> Result<Self, Self::Rejection> {
        let content_type = req
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");

        let essence = content_type.split(';').next().unwrap_or("").trim();
        if !essence.eq_ignore_ascii_case("multipart/form-data") {
            return Err(AppError::UnsupportedMediaType {
                accepted: "multipart/form-data",
            });
        }

        let max_allowed = state.config.storage.max_upload_bytes + BODY_LIMIT_HEADROOM;
        if let Some(cl_header) = req.headers().get(axum::http::header::CONTENT_LENGTH) {
            if let Ok(cl_str) = cl_header.to_str() {
                if let Ok(cl) = cl_str.parse::<u64>() {
                    if cl > max_allowed {
                        return Err(AppError::PayloadTooLarge);
                    }
                }
            }
        }

        let multipart = Multipart::from_request(req, state).await.map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                AppError::PayloadTooLarge
            } else {
                AppError::UnsupportedMediaType {
                    accepted: "multipart/form-data",
                }
            }
        })?;

        Ok(MultipartUpload(multipart))
    }
}

pub fn router(state: &AppState) -> Router<AppState> {
    let max_upload = state.config.storage.max_upload_bytes;

    // Route-local body limit for the upload endpoint (timeout is handled by
    // `middleware::enforce_route_timeout` at 120 s with the JSON error envelope).
    let upload_route = post(upload_document).layer(DefaultBodyLimit::max(
        (max_upload + BODY_LIMIT_HEADROOM) as usize,
    ));

    Router::new()
        .route("/documents", upload_route.get(list_documents))
        .route(
            "/documents/{document_id}",
            get(get_document).delete(delete_document),
        )
        .route("/documents/{document_id}/status", get(get_status))
        .route("/documents/{document_id}/retry", post(retry_document))
}

// ── Response DTOs ────────────────────────────────────────────────────────────

/// Fields exposed to clients.  Deliberately omits storage key,
/// `failure_detail`, and `deleted_at`.  `content_hash` is included so a
/// client can detect a duplicate locally before uploading.
#[derive(Serialize)]
struct DocumentResponse {
    id: Uuid,
    title: String,
    original_filename: String,
    content_hash: String,
    mime_type: String,
    size_bytes: i64,
    status: String,
    failure_code: Option<String>,
    chunk_count: i32,
    uploaded_by: Option<Uuid>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

/// Small body for the status polling endpoint.
#[derive(Serialize)]
struct DocumentStatusResponse {
    id: Uuid,
    status: String,
    chunk_count: i32,
    failure_code: Option<String>,
    updated_at: DateTime<Utc>,
}

// ── Query types ──────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct ListDocumentsQuery {
    after_created_at: Option<DateTime<Utc>>,
    after_id: Option<Uuid>,
    #[serde(default = "default_limit")]
    limit: i64,
    status: Option<String>,
}

fn default_limit() -> i64 {
    50
}

// ── Helpers ──────────────────────────────────────────────────────────────────

impl From<DocumentRow> for DocumentStatusResponse {
    fn from(row: DocumentRow) -> Self {
        Self {
            id: row.id,
            status: row.status,
            chunk_count: row.chunk_count,
            failure_code: row.failure_code,
            updated_at: row.updated_at,
        }
    }
}

fn doc_response(row: DocumentRow) -> DocumentResponse {
    DocumentResponse {
        id: row.id,
        title: row.title,
        original_filename: row.original_filename,
        content_hash: row.content_hash,
        mime_type: row.mime_type,
        size_bytes: row.size_bytes,
        status: row.status,
        failure_code: row.failure_code,
        chunk_count: row.chunk_count,
        uploaded_by: row.uploaded_by,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

/// Maps axum's `MultipartError` into `AppError` so the body keeps the
/// JSON error envelope.
fn multipart_err(e: axum::extract::multipart::MultipartError) -> AppError {
    // axum returns 413 for body-too-large multipart errors
    let status = e.status();
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge
    } else {
        AppError::Validation(format!("multipart error: {e}"))
    }
}

// ── Handlers ─────────────────────────────────────────────────────────────────

/// `POST /documents` — single-pass streaming multipart upload.
///
/// Returns **202** for a new document, **200** for a duplicate.
///
/// Streams incoming `file` chunks directly through `UploadValidator` into
/// `ObjectWriter` without buffering the whole file in RAM.
async fn upload_document(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    RequestAuditMeta(meta): RequestAuditMeta,
    MultipartUpload(mut multipart): MultipartUpload,
) -> Response {
    if let Err(err) = ctx.require(Permission::DocumentsUpload) {
        return err.into_response();
    }

    let rl = match state
        .rate_limiter
        .check_tenant(RateLimitClass::Upload, ctx.tenant_id(), ctx.plan)
        .await
    {
        Ok(info) => info,
        Err(rej) => return rej.into_response(),
    };

    let _upload_permit = match state.upload_slots.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            return with_rate_limit_headers(
                rl,
                Err::<StatusCode, AppError>(AppError::TooManyRequests {
                    retry_after_secs: 5,
                }),
            );
        }
    };

    let mut title_parsed: Option<DocumentTitle> = None;
    let mut staged: Option<(OriginalFilename, StagedUpload)> = None;

    let parse_result: Result<(), AppError> = async {
        while let Some(mut field) = multipart.next_field().await.map_err(multipart_err)? {
            let field_name = field.name().unwrap_or("").to_owned();

            match field_name.as_str() {
                "title" => {
                    if title_parsed.is_some() {
                        return Err(AppError::Validation(
                            "only one title part is allowed".into(),
                        ));
                    }
                    let mut buf = Vec::new();
                    while let Some(chunk) = field.chunk().await.map_err(multipart_err)? {
                        if buf.len() + chunk.len() > MAX_TITLE_FIELD_BYTES {
                            return Err(AppError::Validation(
                                "title field exceeds maximum allowed length".into(),
                            ));
                        }
                        buf.extend_from_slice(&chunk);
                    }
                    let text = String::from_utf8(buf).map_err(|_| {
                        AppError::Validation("title field must be valid UTF-8".into())
                    })?;
                    title_parsed = Some(DocumentTitle::parse(&text)?);
                }
                "file" => {
                    // A second `file` field is 422.
                    if staged.is_some() {
                        return Err(AppError::Validation("only one file part is allowed".into()));
                    }

                    // Extract and validate the filename.
                    let raw_filename =
                        field.file_name().map(|s| s.to_owned()).ok_or_else(|| {
                            AppError::Validation("file part must have a filename".into())
                        })?;

                    let filename = OriginalFilename::parse(&raw_filename)?;
                    let ext = filename.extension().ok_or_else(|| {
                        AppError::Validation("filename must have an extension".into())
                    })?;
                    let format = SupportedFormat::from_extension(ext)?;

                    let mut streamer =
                        document_service::begin_upload_stream(&state, &ctx, format).await?;

                    loop {
                        match field.chunk().await {
                            Ok(Some(chunk)) => streamer.push_chunk(chunk).await?,
                            Ok(None) => break,
                            Err(e) => {
                                streamer.abort().await;
                                return Err(multipart_err(e));
                            }
                        }
                    }

                    let uploaded = streamer.finish().await?;
                    staged = Some((filename, uploaded));
                }
                _ => {
                    // Unknown field — skip without reading.
                }
            }
        }
        Ok(())
    }
    .await;

    if let Err(err) = parse_result {
        if let Some((_, uploaded)) = staged.take() {
            uploaded.discard("insert_failed").await;
        }
        return with_rate_limit_headers(rl, Err::<StatusCode, AppError>(err));
    }

    let Some((original_filename, uploaded)) = staged.take() else {
        return with_rate_limit_headers(
            rl,
            Err::<StatusCode, AppError>(AppError::Validation("a 'file' part is required".into())),
        );
    };

    // Derive title: explicit title or fall back to filename stem.
    let title = title_parsed.unwrap_or_else(|| DocumentTitle::from_filename(&original_filename));

    let res = document_service::finalize_upload(
        &state,
        &ctx,
        uploaded,
        title.into_string(),
        original_filename.as_str().to_owned(),
        &meta,
    )
    .await
    .map(|result| {
        let status_code = if result.deduplicated {
            StatusCode::OK
        } else {
            StatusCode::ACCEPTED
        };
        (status_code, Json(doc_response(result.document)))
    });

    with_rate_limit_headers(rl, res)
}

/// `GET /documents` — keyset-paginated list, newest first.
async fn list_documents(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Query(query): Query<ListDocumentsQuery>,
) -> Result<Json<Vec<DocumentResponse>>, AppError> {
    let limit = query.limit.clamp(1, 100);

    let cursor = match (query.after_created_at, query.after_id) {
        (Some(ts), Some(id)) => Some(Cursor { created_at: ts, id }),
        (None, None) => None,
        _ => {
            return Err(AppError::Validation(
                "after_created_at and after_id must both be provided together".into(),
            ));
        }
    };

    if let Some(ref st) = query.status {
        let allowed = st
            .parse::<DocumentStatus>()
            .ok()
            .is_some_and(|s| !matches!(s, DocumentStatus::Deleting | DocumentStatus::Deleted));
        if !allowed {
            return Err(AppError::Validation(format!(
                "invalid status filter '{st}'"
            )));
        }
    }

    let rows = document_service::list(
        &state,
        &ctx,
        ListQuery {
            cursor,
            limit,
            status: query.status,
        },
    )
    .await?;

    Ok(Json(rows.into_iter().map(doc_response).collect()))
}

/// `GET /documents/{document_id}` — single document.
async fn get_document(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Path((_tenant_id, document_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<DocumentResponse>, AppError> {
    let row = document_service::get(&state, &ctx, document_id).await?;
    Ok(Json(doc_response(row)))
}

/// `GET /documents/{document_id}/status` — lightweight polling endpoint.
async fn get_status(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Path((_tenant_id, document_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<DocumentStatusResponse>, AppError> {
    let row = document_service::get(&state, &ctx, document_id).await?;
    Ok(Json(row.into()))
}

/// `POST /documents/{document_id}/retry` — re-queue a failed document.
///
/// Returns **202** with the status body, **409** `DOCUMENT_NOT_RETRYABLE` when
/// the document is not `failed`.
async fn retry_document(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    RequestAuditMeta(meta): RequestAuditMeta,
    Path((_tenant_id, document_id)): Path<(Uuid, Uuid)>,
) -> Response {
    if !ctx.has(Permission::DocumentsDeleteAny) {
        if let Err(err) = ctx.require(Permission::DocumentsUpload) {
            return err.into_response();
        }
    }

    let rl = match state
        .rate_limiter
        .check_tenant(RateLimitClass::Upload, ctx.tenant_id(), ctx.plan)
        .await
    {
        Ok(info) => info,
        Err(rej) => return rej.into_response(),
    };

    let res = document_service::retry(&state, &ctx, document_id, &meta)
        .await
        .map(|row| {
            (
                StatusCode::ACCEPTED,
                Json(DocumentStatusResponse::from(row)),
            )
        });
    with_rate_limit_headers(rl, res)
}

/// `DELETE /documents/{document_id}` — soft-delete + storage cleanup.
async fn delete_document(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    RequestAuditMeta(meta): RequestAuditMeta,
    Path((_tenant_id, document_id)): Path<(Uuid, Uuid)>,
) -> Result<impl IntoResponse, AppError> {
    document_service::delete(&state, &ctx, document_id, &meta).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(status: &str, failure_code: Option<&str>) -> DocumentRow {
        let now = Utc::now();
        DocumentRow {
            id: Uuid::new_v4(),
            tenant_id: Uuid::new_v4(),
            uploaded_by: None,
            title: "document".into(),
            original_filename: "document.txt".into(),
            content_hash: "hash".into(),
            object_key: "object".into(),
            mime_type: "text/plain".into(),
            size_bytes: 1,
            status: status.into(),
            failure_code: failure_code.map(str::to_owned),
            failure_detail: None,
            chunk_count: 0,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        }
    }

    #[test]
    fn document_list_response_exposes_safe_failure_code() {
        let healthy = serde_json::to_value(doc_response(row("ready", None))).unwrap();
        assert!(healthy["failure_code"].is_null());

        let failed =
            serde_json::to_value(doc_response(row("failed", Some("PARSE_FAILED")))).unwrap();
        assert_eq!(failed["failure_code"], "PARSE_FAILED");
    }
}
