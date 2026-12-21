//! Document lifecycle: upload, get, list, delete.
//!
//! Permission checks happen **before** any transaction opens, matching the
//! `tenant_service` pattern.  The upload transaction covers `insert_pending`
//! and `enqueue` (three INSERTs, no I/O) — no storage I/O, hashing, or Redis
//! touches happen while a transaction is open (see §7.3.1).
//!
//! # Upload flow (D7)
//!
//! 1. Permission check (`DocumentsUpload`).
//! 2. Validate + hash + stream to object storage (no tx open).
//! 3. Open a short-lived tx → `insert_pending` → `enqueue` (job + outbox
//!    event, new documents only) → commit.
//! 4. If deduplicated, delete the just-written object.
//! 5. Audit log.
//!
//! Every exit path between `begin_write` and `finish` aborts the writer
//! via the [`write_validated_stream`] helper.

use std::sync::Arc;

use bytes::Bytes;
use common_auth::{Permission, TenantContext};
use common_database::begin_tenant_tx;
use common_errors::AppError;
use common_storage::{FileStorage, ObjectWriter, StorageError};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::RequestContext,
    domain::{
        audit::{AuditAction, AuditEntry, AuditMetadata, AuditRequestMeta, AuditResourceType},
        document::{ContentHash, DocumentStatus, SupportedFormat},
        quota::{check_storage_quota, QuotaKind, StorageUsage, TenantPlan},
    },
    repositories::{
        chunk_repo,
        db_error::map_db_error,
        document_repo::{self, Cursor, DocumentRow, InsertOutcome, NewDocument},
        ingestion_repo,
        tenant_repo::{self, ChunkWriteTarget},
    },
    services::{
        audit_service, check_monthly_ai_quota_in_tx, log_quota_decision, object_key,
        upload_validator::UploadValidator,
    },
};

// ── Public types ─────────────────────────────────────────────────────────────

/// Returned by [`finalize_upload`] so the handler knows whether to respond 202 or 200.
pub struct UploadResult {
    pub document: DocumentRow,
    pub deduplicated: bool,
}

/// Validated, hashed object already committed to object storage, awaiting DB
/// metadata insert.
///
/// Armed with a cancellation-safe `Drop` guard: if dropped before [`disarm`]
/// or [`discard`] (for example due to client disconnect or request timeout),
/// it spawns an async cleanup task so objects cannot silently leak.
pub struct StagedUpload {
    storage: Arc<dyn FileStorage>,
    db: PgPool,
    tenant_id: Uuid,
    pub document_id: Uuid,
    key: Option<String>,
    pub hash: ContentHash,
    pub size_bytes: u64,
    pub format: SupportedFormat,
}

impl StagedUpload {
    /// Synchronously deletes the staged object from storage, recording an orphan
    /// row if storage deletion fails. Disarms the drop guard.
    pub async fn discard(mut self, reason: &'static str) {
        if let Some(key) = self.key.take() {
            cleanup_object_or_orphan(
                &self.storage,
                &self.db,
                &key,
                self.tenant_id,
                self.document_id,
                reason,
            )
            .await;
        }
    }

    /// Transfers ownership of the stored object to the caller without deleting it.
    fn disarm(mut self) -> String {
        self.key.take().unwrap_or_default()
    }
}

impl Drop for StagedUpload {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            let storage = Arc::clone(&self.storage);
            let db = self.db.clone();
            let tenant_id = self.tenant_id;
            let document_id = self.document_id;
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    cleanup_object_or_orphan(
                        &storage,
                        &db,
                        &key,
                        tenant_id,
                        document_id,
                        "insert_failed",
                    )
                    .await;
                });
            }
        }
    }
}

/// Single-pass streaming validator + hasher + storage writer used by the multipart
/// upload handler so file bytes are never buffered into a `Vec<Bytes>` in RAM.
pub struct UploadStreamWriter {
    storage: Arc<dyn FileStorage>,
    db: PgPool,
    tenant_id: Uuid,
    document_id: Uuid,
    key: String,
    format: SupportedFormat,
    writer: Option<Box<dyn ObjectWriter>>,
    validator: UploadValidator,
}

impl UploadStreamWriter {
    /// Validates and hashes one incoming chunk and writes the validated slice
    /// directly to object storage. Aborts the writer on any error.
    pub async fn push_chunk(&mut self, chunk: Bytes) -> Result<(), AppError> {
        let validated = match self.validator.push(chunk) {
            Ok(v) => v,
            Err(e) => {
                self.abort().await;
                return Err(e);
            }
        };
        if !validated.is_empty() {
            if let Some(writer) = self.writer.as_mut() {
                if let Err(e) = writer.write(validated).await {
                    self.abort().await;
                    return Err(storage_err_to_app(e));
                }
            }
        }
        Ok(())
    }

    /// Finalizes validation, flushes any sniff tail, and commits the storage object.
    pub async fn finish(mut self) -> Result<StagedUpload, AppError> {
        let mut writer = self
            .writer
            .take()
            .ok_or_else(|| AppError::Internal("upload writer already closed".into()))?;

        let (hash, total, tail) = match self.validator.finish() {
            Ok(res) => res,
            Err(e) => {
                let _ = writer.abort().await;
                return Err(e);
            }
        };

        if !tail.is_empty() {
            if let Err(e) = writer.write(tail).await {
                let _ = writer.abort().await;
                return Err(storage_err_to_app(e));
            }
        }

        writer.finish().await.map_err(storage_err_to_app)?;

        Ok(StagedUpload {
            storage: self.storage,
            db: self.db,
            tenant_id: self.tenant_id,
            document_id: self.document_id,
            key: Some(self.key),
            hash,
            size_bytes: total,
            format: self.format,
        })
    }

    /// Aborts any in-flight multipart upload cleanly.
    pub async fn abort(&mut self) {
        if let Some(mut writer) = self.writer.take() {
            if let Err(e) = writer.abort().await {
                tracing::warn!(
                    tenant_id = %self.tenant_id,
                    document_id = %self.document_id,
                    error = %e,
                    "failed to abort storage writer"
                );
            }
        }
    }
}

/// Query parameters for [`list`].
pub struct ListQuery {
    pub cursor: Option<Cursor>,
    pub limit: i64,
    pub status: Option<String>,
}

// ── Service functions ────────────────────────────────────────────────────────

/// Opens a streaming storage writer and validator for a new document upload.
/// No DB transaction is opened here (§7.3.1).
pub async fn begin_upload_stream(
    state: &AppState,
    ctx: &RequestContext,
    format: SupportedFormat,
) -> Result<UploadStreamWriter, AppError> {
    ctx.require(Permission::DocumentsUpload)?;

    let max_bytes = state.config.storage.max_upload_bytes;
    let document_id = Uuid::new_v4();
    let key = object_key::for_document(ctx.tenant_id(), document_id);
    let writer = state
        .storage
        .begin_write(&key)
        .await
        .map_err(storage_err_to_app)?;

    Ok(UploadStreamWriter {
        storage: Arc::clone(&state.storage),
        db: state.db.clone(),
        tenant_id: ctx.tenant_id(),
        document_id,
        key,
        format,
        writer: Some(writer),
        validator: UploadValidator::new(format, max_bytes),
    })
}

/// Finalizes an already-streamed upload in PostgreSQL: dedup check,
/// advisory-locked storage quota check, `insert_pending`, and outbox `enqueue`.
pub async fn finalize_upload(
    state: &AppState,
    ctx: &RequestContext,
    staged: StagedUpload,
    title: String,
    original_filename: String,
    meta: &AuditRequestMeta,
) -> Result<UploadResult, AppError> {
    // ── 1. Permission gate ───────────────────────────────────────────────
    ctx.require(Permission::DocumentsUpload)?;

    // ── 2. Short-lived transaction: dedup, locked quota check, insert + enqueue ─
    let mut denied_quota: Option<(QuotaKind, TenantPlan)> = None;
    let outcome = {
        let mut tx = match begin_tenant_tx(&state.db, ctx).await {
            Ok(tx) => tx,
            Err(e) => {
                staged.discard("insert_failed").await;
                return Err(e);
            }
        };

        let document_id = staged.document_id;
        let key = staged.key.clone().unwrap_or_default();
        let size_bytes = staged.size_bytes;
        let new_document = NewDocument {
            id: document_id,
            tenant_id: ctx.tenant_id(),
            uploaded_by: ctx.user_id(),
            title,
            original_filename,
            content_hash: staged.hash.as_str().to_owned(),
            object_key: key.clone(),
            mime_type: staged.format.mime_type().to_owned(),
            size_bytes: size_bytes as i64,
        };
        let outcome: Result<InsertOutcome, AppError> = async {
            // Deduplicated re-uploads add zero documents and zero stored bytes.
            let outcome = if let Some(existing) = document_repo::find_live_by_content_hash(
                &mut tx,
                ctx.tenant_id(),
                &new_document.content_hash,
            )
            .await?
            {
                InsertOutcome::Duplicate(existing)
            } else {
                // Serialize storage quota accounting per tenant so concurrent uploads
                // cannot bypass max_documents or max_storage_bytes (TOCTOU fix).
                // Uses a dedicated 'storage_quota' tag independent of Option B.1 promotion locks.
                sqlx::query(
                    "SELECT pg_catalog.pg_advisory_xact_lock(\
                         pg_catalog.hashtext('storage_quota'), \
                         pg_catalog.hashtext($1::text))",
                )
                .bind(ctx.tenant_id())
                .execute(&mut *tx)
                .await
                .map_err(map_db_error)?;

                let current_plan = tenant_repo::get_plan_in_tx(&mut tx, ctx.tenant_id()).await?;
                let totals = document_repo::storage_totals(&mut tx, ctx.tenant_id()).await?;
                let limits = current_plan.limits(&state.config.quota);
                let usage = StorageUsage {
                    document_count: totals.document_count.max(0) as u64,
                    total_bytes: totals.total_bytes.max(0) as u64,
                };
                if let Err((kind, message)) = log_quota_decision(
                    ctx.tenant_id(),
                    current_plan,
                    check_storage_quota(current_plan, &limits, usage, size_bytes),
                ) {
                    denied_quota = Some((kind, current_plan));
                    return Err(AppError::QuotaExceeded(message));
                }

                if let Err((kind, message)) = check_monthly_ai_quota_in_tx(
                    &mut tx,
                    ctx.tenant_id(),
                    current_plan,
                    &state.config.quota,
                )
                .await?
                {
                    denied_quota = Some((kind, current_plan));
                    return Err(AppError::QuotaExceeded(message));
                }

                let outcome = document_repo::insert_pending(&mut tx, new_document).await?;
                if let InsertOutcome::Created(row) = &outcome {
                    ingestion_repo::enqueue(
                        &mut tx,
                        ctx.tenant_id(),
                        row.id,
                        state.config.ingestion.job_max_attempts,
                    )
                    .await?;
                }
                outcome
            };

            let (doc, deduplicated) = match &outcome {
                InsertOutcome::Created(row) => (row, false),
                InsertOutcome::Duplicate(existing) => (existing, true),
            };
            audit_service::record_in_tx(
                &mut tx,
                &AuditEntry {
                    tenant_id: ctx.tenant_id(),
                    actor_user_id: Some(ctx.user_id()),
                    action: AuditAction::DocumentUploaded,
                    resource_type: AuditResourceType::Document,
                    resource_id: Some(doc.id.to_string()),
                    request_id: meta.request_id.clone(),
                    source_ip: meta.source_ip.clone(),
                    metadata: AuditMetadata::document_uploaded(
                        &doc.mime_type,
                        doc.size_bytes,
                        deduplicated,
                    ),
                },
            )
            .await?;
            Ok(outcome)
        }
        .await;

        match outcome {
            Ok(o) => match tx.commit().await {
                Ok(()) => o,
                Err(commit_err) => {
                    // Ambiguous commit: PostgreSQL may have committed despite a
                    // transport error. Record in storage_orphans (Pass 1 checks
                    // `is_object_key_live` before deleting) instead of deleting
                    // blindly from S3.
                    let key = staged.disarm();
                    record_orphan_logged(
                        &state.db,
                        &key,
                        ctx.tenant_id(),
                        "insert_failed",
                        &commit_err.to_string(),
                    )
                    .await;
                    return Err(commit_err.into());
                }
            },
            Err(e) => {
                // Insert or enqueue failed before commit — guaranteed rolled back.
                drop(tx);
                staged.discard("insert_failed").await;
                if let Some((kind, plan)) = denied_quota {
                    audit_service::record_quota_exceeded_best_effort(state, ctx, kind, plan, meta)
                        .await;
                }
                return Err(e);
            }
        }
    };

    // ── 3. Handle outcome ────────────────────────────────────────────────
    let (document, deduplicated) = match outcome {
        InsertOutcome::Created(row) => {
            staged.disarm();
            (row, false)
        }
        InsertOutcome::Duplicate(existing) => {
            // Delete the just-written object — the existing row has the
            // canonical copy.  A failure becomes a `storage_orphans` row,
            // but the request still returns 200 because the client's view
            // of the world is correct either way.
            staged.discard("duplicate_cleanup_failed").await;
            (existing, true)
        }
    };

    tracing::info!(
        target: "audit",
        event = "document.uploaded",
        tenant_id = %ctx.tenant_id(),
        document_id = %document.id,
        actor = %ctx.user_id(),
        size_bytes = document.size_bytes,
        mime_type = %document.mime_type,
        deduplicated,
    );
    Ok(UploadResult {
        document,
        deduplicated,
    })
}

/// Returns a single document by id.
pub async fn get(state: &AppState, ctx: &TenantContext, id: Uuid) -> Result<DocumentRow, AppError> {
    ctx.require(Permission::DocumentsSearch)?;

    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let row = document_repo::find_by_id(&mut tx, id).await?;
    tx.commit().await?;
    Ok(row)
}

/// Lists documents with keyset pagination.
pub async fn list(
    state: &AppState,
    ctx: &TenantContext,
    query: ListQuery,
) -> Result<Vec<DocumentRow>, AppError> {
    ctx.require(Permission::DocumentsSearch)?;

    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let rows = document_repo::list_page(
        &mut tx,
        query.cursor.as_ref(),
        query.limit,
        query.status.as_deref(),
    )
    .await?;
    tx.commit().await?;
    Ok(rows)
}

/// Soft-deletes a document and removes its object from storage.
///
/// # Permission rules (D11)
///
/// - `DocumentsDeleteAny`: Owner and Admin can delete any document.
/// - `DocumentsDeleteOwn`: Member can delete only documents they uploaded.
/// - Viewer: 403 (no delete permission at all).
///
/// Returning 403 rather than 404 for "not your document" is deliberate:
/// concealment protects *other tenants*; this document is inside the
/// caller's own tenant, so hiding it would only confuse a legitimate member.
pub async fn delete(
    state: &AppState,
    ctx: &RequestContext,
    id: Uuid,
    meta: &AuditRequestMeta,
) -> Result<(), AppError> {
    // ── Permission: check delete-any first, then fall back to delete-own ─
    if !ctx.has(Permission::DocumentsDeleteAny) {
        ctx.require(Permission::DocumentsDeleteOwn)?; // Viewer stops here with 403
    }

    // ── Step 1: mark_deleting (sets status + deleted_at in one UPDATE) ───
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;

    // Lock-free ownership pre-check for delete-own callers before taking an
    // exclusive row lock and generating dead tuples in `mark_deleting`.
    // 403, not 404: the row is in the caller's own tenant — concealment
    // protects other tenants, not same-tenant members.
    if !ctx.has(Permission::DocumentsDeleteAny) {
        let existing = document_repo::find_by_id(&mut tx, id).await?;
        if existing.uploaded_by != Some(ctx.user_id()) {
            return Err(AppError::Forbidden);
        }
    }

    // Acquire the shared promotion advisory lock FIRST (lock order D4) and
    // resolve the fresh chunk target inside this transaction so a concurrent
    // promotion cutover cannot route the delete to the wrong table.
    let chunk_target =
        match tenant_repo::acquire_chunk_write_target(&mut tx, ctx.tenant_id()).await? {
            ChunkWriteTarget::Ready(target) => target,
            ChunkWriteTarget::Fenced => {
                tx.rollback().await?;
                return Err(AppError::ExternalService("tenant_promotion".into()));
            }
        };

    let document = document_repo::mark_deleting(&mut tx, id).await?;
    // Chunks go in the same commit as `deleting`, and any active ingestion
    // jobs are cancelled immediately (D4: documents lock -> ingestion_jobs) so
    // in-flight workers stop embedding on the next batch.
    chunk_repo::delete_for_document(&mut tx, &chunk_target, ctx.tenant_id(), id).await?;
    ingestion_repo::cancel_for_document(&mut tx, ctx.tenant_id(), id).await?;
    audit_service::record_in_tx(
        &mut tx,
        &AuditEntry {
            tenant_id: ctx.tenant_id(),
            actor_user_id: Some(ctx.user_id()),
            action: AuditAction::DocumentDeleted,
            resource_type: AuditResourceType::Document,
            resource_id: Some(id.to_string()),
            request_id: meta.request_id.clone(),
            source_ip: meta.source_ip.clone(),
            metadata: AuditMetadata::document_deleted(&document.mime_type, document.size_bytes),
        },
    )
    .await?;
    tx.commit().await?;

    // ── Step 2: delete the object from storage ──────────────────────────
    let storage_deleted = match state.storage.delete(&document.object_key).await {
        Ok(()) => true,
        Err(del_err) => {
            tracing::warn!(
                tenant_id = %ctx.tenant_id(),
                document_id = %id,
                error = %del_err,
                "failed to delete object from storage"
            );
            record_orphan_logged(
                &state.db,
                &document.object_key,
                ctx.tenant_id(),
                "delete_failed",
                &del_err.to_string(),
            )
            .await;
            false
        }
    };

    // ── Step 3: mark_deleted (only when S3 delete succeeded) ────────────
    // Best-effort: if DB fails here, Pass 2 of storage_reconciler finalizes it.
    if storage_deleted {
        if let Ok(mut tx) = begin_tenant_tx(&state.db, ctx).await {
            if let Err(e) = document_repo::mark_deleted(&mut tx, id).await {
                tracing::warn!(tenant_id = %ctx.tenant_id(), document_id = %id, error = %e, "failed to mark document deleted; reconciler will finalize");
            } else if let Err(e) = tx.commit().await {
                tracing::warn!(tenant_id = %ctx.tenant_id(), document_id = %id, error = %e, "failed to commit mark_deleted; reconciler will finalize");
            }
        } else {
            tracing::warn!(tenant_id = %ctx.tenant_id(), document_id = %id, "failed to open tx for mark_deleted; reconciler will finalize");
        }
    }

    tracing::info!(
        target: "audit",
        event = "document.deleted",
        tenant_id = %ctx.tenant_id(),
        document_id = %id,
        actor = %ctx.user_id(),
        size_bytes = document.size_bytes,
        mime_type = %document.mime_type,
        deduplicated = false,
    );

    Ok(())
}

/// Re-queues a `failed` document for ingestion.
///
/// # Permission rules
///
/// Same shape as delete: `DocumentsDeleteAny` (Owner, Admin) can retry any
/// document, `DocumentsUpload` (Member) only their own, Viewer never.
/// "Not your document" is 403, not 404, for the reason given on [`delete`].
///
/// The row lock plus the `status = 'failed'` check serialize double clicks:
/// the second request waits for the lock, then sees `pending` and gets 409.
pub async fn retry(
    state: &AppState,
    ctx: &TenantContext,
    id: Uuid,
    meta: &AuditRequestMeta,
) -> Result<DocumentRow, AppError> {
    let any = ctx.has(Permission::DocumentsDeleteAny);
    if !any {
        ctx.require(Permission::DocumentsUpload)?; // Viewer stops here with 403
    }

    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let document = document_repo::lock_live(&mut tx, id).await?;

    if !any && document.uploaded_by != Some(ctx.user_id()) {
        return Err(AppError::Forbidden); // dropping the tx rolls it back
    }
    if document.status != DocumentStatus::Failed.as_str() {
        return Err(AppError::Conflict {
            code: "DOCUMENT_NOT_RETRYABLE",
            message: "Only failed documents can be retried.".into(),
        });
    }

    let current_plan = tenant_repo::get_plan_in_tx(&mut tx, ctx.tenant_id()).await?;
    if let Err((kind, message)) =
        check_monthly_ai_quota_in_tx(&mut tx, ctx.tenant_id(), current_plan, &state.config.quota)
            .await?
    {
        drop(tx);
        audit_service::record_quota_exceeded_best_effort(state, ctx, kind, current_plan, meta)
            .await;
        return Err(AppError::QuotaExceeded(message));
    }

    let document = document_repo::reset_for_retry(&mut tx, id).await?;
    ingestion_repo::enqueue(
        &mut tx,
        ctx.tenant_id(),
        id,
        state.config.ingestion.job_max_attempts,
    )
    .await?;
    audit_service::record_in_tx(
        &mut tx,
        &AuditEntry {
            tenant_id: ctx.tenant_id(),
            actor_user_id: Some(ctx.user_id()),
            action: AuditAction::DocumentRetried,
            resource_type: AuditResourceType::Document,
            resource_id: Some(id.to_string()),
            request_id: meta.request_id.clone(),
            source_ip: meta.source_ip.clone(),
            metadata: AuditMetadata::document_retried(),
        },
    )
    .await?;
    tx.commit().await?;

    tracing::info!(
        target: "audit",
        event = "document.retry_requested",
        tenant_id = %ctx.tenant_id(),
        document_id = %id,
        actor = %ctx.user_id(),
    );

    Ok(document)
}

// ── Private helpers ──────────────────────────────────────────────────────────

async fn cleanup_object_or_orphan(
    storage: &Arc<dyn FileStorage>,
    db: &PgPool,
    key: &str,
    tenant_id: Uuid,
    document_id: Uuid,
    reason: &'static str,
) {
    if let Err(del_err) = storage.delete(key).await {
        tracing::warn!(
            tenant_id = %tenant_id,
            document_id = %document_id,
            reason,
            error = %del_err,
            "failed to delete staged storage object"
        );
        record_orphan_logged(db, key, tenant_id, reason, &del_err.to_string()).await;
    }
}

async fn record_orphan_logged(pool: &PgPool, key: &str, tenant_id: Uuid, reason: &str, err: &str) {
    if let Err(rec_err) = document_repo::record_orphan(pool, key, tenant_id, reason, err).await {
        metrics::counter!("storage_orphan_record_failures_total").increment(1);
        tracing::error!(
            tenant_id = %tenant_id,
            reason,
            error = %rec_err,
            "failed to record storage orphan row"
        );
    }
}

/// Maps `StorageError` to `AppError` without leaking internal endpoints,
/// bucket names, or `object_key`s to HTTP clients (nor raw URLs/keys into logs).
fn storage_err_to_app(e: StorageError) -> AppError {
    match e {
        StorageError::Unavailable(_) => {
            tracing::warn!("storage backend unavailable");
            AppError::ExternalService("storage".into())
        }
        StorageError::NotFound => AppError::NotFound,
        StorageError::InvalidKey(_) | StorageError::WriterClosed | StorageError::Backend(_) => {
            tracing::error!("storage backend operation failed");
            AppError::Internal("storage operation failed".into())
        }
    }
}
