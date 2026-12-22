//! Document CRUD repository.
//!
//! All functions take `&mut Tx` and rely on RLS for the tenant filter
//! rather than adding `WHERE tenant_id = …` manually.  The one exception
//! is `insert_pending`, which binds `tenant_id` because INSERT needs the
//! value in the row itself; the RLS `WITH CHECK` policy validates it.
//!
//! `storage_orphans` functions take a raw `&PgPool` because the reconciler
//! runs without a tenant context.

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::db_error::map_db_error;

// ── Row types ────────────────────────────────────────────────────────────────

/// Full document record.  Every column is present so the service layer never
/// needs a second query to fill a response DTO.
#[derive(Debug, FromRow)]
pub struct DocumentRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub uploaded_by: Option<Uuid>,
    pub title: String,
    pub original_filename: String,
    pub content_hash: String,
    pub object_key: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub status: String,
    pub failure_code: Option<String>,
    pub failure_detail: Option<String>,
    pub chunk_count: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
impl DocumentRow {
    pub(crate) fn test_stub(status: &str, failure_code: Option<&str>) -> Self {
        let now = Utc::now();
        Self {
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
}

/// Input to [`insert_pending`].
pub struct NewDocument {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub uploaded_by: Uuid,
    pub title: String,
    pub original_filename: String,
    pub content_hash: String,
    pub object_key: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

/// Result of [`insert_pending`].
#[derive(Debug)]
pub enum InsertOutcome {
    /// A new row was inserted and returned.
    Created(DocumentRow),
    /// A live document with the same `(tenant_id, content_hash)` already
    /// exists; the existing row is returned.
    Duplicate(DocumentRow),
}

/// Keyset pagination cursor for [`list_page`].
pub struct Cursor {
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

/// Row from `storage_orphans`.
#[derive(Debug, FromRow)]
pub struct OrphanRow {
    pub object_key: String,
    pub tenant_id: Option<Uuid>,
    pub reason: String,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub next_attempt_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// Aggregate live document count and stored bytes for quota enforcement (Phase 7).
#[derive(Debug, Clone, Copy, FromRow)]
pub struct DocumentStorageTotals {
    pub document_count: i64,
    pub total_bytes: i64,
}

// ── Document writes (tenant-scoped tx) ───────────────────────────────────────

/// Inserts a pending document, or returns the existing row when the same
/// content hash already exists for this tenant.
///
/// The partial unique index `documents_tenant_content_hash_uniq` is the
/// arbiter.  Because `ON CONFLICT … DO NOTHING` returns no row on
/// conflict, a second query reads the conflicting row.  In the extremely
/// rare window where a concurrent soft-delete removes the conflicting row
/// between the two statements, the function retries the INSERT once
/// before giving up with `AppError::Conflict`.
pub async fn insert_pending(tx: &mut Tx, new: NewDocument) -> Result<InsertOutcome, AppError> {
    // Try up to twice: on the first conflict, read the live duplicate; if a
    // concurrent soft-delete removed it between INSERT and SELECT, retry once.
    for attempt in 0..2 {
        let maybe_row = sqlx::query_as::<_, DocumentRow>(
            "INSERT INTO documents \
                 (id, tenant_id, uploaded_by, title, original_filename, \
                  content_hash, object_key, mime_type, size_bytes) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (tenant_id, content_hash) WHERE deleted_at IS NULL DO NOTHING \
             RETURNING id, tenant_id, uploaded_by, title, original_filename, \
                       content_hash, object_key, mime_type, size_bytes, \
                       status, failure_code, failure_detail, chunk_count, \
                       created_at, updated_at, deleted_at",
        )
        .bind(new.id)
        .bind(new.tenant_id)
        .bind(new.uploaded_by)
        .bind(&new.title)
        .bind(&new.original_filename)
        .bind(&new.content_hash)
        .bind(&new.object_key)
        .bind(&new.mime_type)
        .bind(new.size_bytes)
        .fetch_optional(&mut **tx)
        .await
        .map_err(map_db_error)?;

        if let Some(row) = maybe_row {
            return Ok(InsertOutcome::Created(row));
        }
        if attempt == 0 {
            if let Some(existing) = sqlx::query_as::<_, DocumentRow>(
                "SELECT id, tenant_id, uploaded_by, title, original_filename, \
                        content_hash, object_key, mime_type, size_bytes, \
                        status, failure_code, failure_detail, chunk_count, \
                        created_at, updated_at, deleted_at \
                   FROM documents \
                  WHERE content_hash = $1 AND deleted_at IS NULL",
            )
            .bind(&new.content_hash)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)?
            {
                return Ok(InsertOutcome::Duplicate(existing));
            }
        }
    }

    Err(AppError::Conflict {
        code: "CONTENT_HASH_CONFLICT",
        message: "A document with this content already exists.".into(),
    })
}

// ── Document reads (tenant-scoped tx) ────────────────────────────────────────

/// Fetches a single live document by content hash for the current tenant.
pub async fn find_live_by_content_hash(
    tx: &mut Tx,
    tenant_id: Uuid,
    content_hash: &str,
) -> Result<Option<DocumentRow>, AppError> {
    sqlx::query_as::<_, DocumentRow>(
        "SELECT id, tenant_id, uploaded_by, title, original_filename, \
                content_hash, object_key, mime_type, size_bytes, \
                status, failure_code, failure_detail, chunk_count, \
                created_at, updated_at, deleted_at \
           FROM documents \
          WHERE tenant_id = $1 AND content_hash = $2 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .bind(content_hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)
}

/// Aggregates live (`deleted_at IS NULL`) document count and stored bytes for `tenant_id`.
/// Enforces dual isolation: RLS + explicit `tenant_id = $1`.
pub async fn storage_totals(
    tx: &mut Tx,
    tenant_id: Uuid,
) -> Result<DocumentStorageTotals, AppError> {
    sqlx::query_as::<_, DocumentStorageTotals>(
        "SELECT COUNT(*)::bigint                     AS document_count, \
                COALESCE(SUM(size_bytes), 0)::bigint AS total_bytes \
           FROM documents \
          WHERE tenant_id = $1 AND deleted_at IS NULL",
    )
    .bind(tenant_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)
}

/// Fetches a single document by id.
///
/// RLS hides rows belonging to other tenants, so a cross-tenant id arrives
/// as `RowNotFound` → `AppError::NotFound` (concealment, no handler code).
pub async fn find_by_id(tx: &mut Tx, id: Uuid) -> Result<DocumentRow, AppError> {
    sqlx::query_as::<_, DocumentRow>(
        "SELECT id, tenant_id, uploaded_by, title, original_filename, \
                content_hash, object_key, mime_type, size_bytes, \
                status, failure_code, failure_detail, chunk_count, \
                created_at, updated_at, deleted_at \
           FROM documents \
          WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

/// Fetches a live document and locks its row until the transaction ends.
///
/// Serializes concurrent writers (two retry clicks): the second one waits,
/// then sees the row as the first one left it. Hidden or deleted rows are
/// `NotFound`, same as [`find_by_id`].
pub async fn lock_live(tx: &mut Tx, id: Uuid) -> Result<DocumentRow, AppError> {
    sqlx::query_as::<_, DocumentRow>(
        "SELECT id, tenant_id, uploaded_by, title, original_filename, \
                content_hash, object_key, mime_type, size_bytes, \
                status, failure_code, failure_detail, chunk_count, \
                created_at, updated_at, deleted_at \
           FROM documents \
          WHERE id = $1 AND deleted_at IS NULL \
            FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

/// Puts a failed document back to `pending` for a manual retry and clears
/// the failure fields. The caller has already locked the row and checked
/// that it is `failed`.
pub async fn reset_for_retry(tx: &mut Tx, id: Uuid) -> Result<DocumentRow, AppError> {
    sqlx::query_as::<_, DocumentRow>(
        "UPDATE documents \
            SET status = 'pending', failure_code = NULL, failure_detail = NULL \
          WHERE id = $1 \
          RETURNING id, tenant_id, uploaded_by, title, original_filename, \
                    content_hash, object_key, mime_type, size_bytes, \
                    status, failure_code, failure_detail, chunk_count, \
                    created_at, updated_at, deleted_at",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

/// Keyset-paginated list, newest first.
///
/// Uses `(created_at DESC, id DESC)` to match `documents_tenant_created_idx`.
/// Never uses `OFFSET`.
pub async fn list_page(
    tx: &mut Tx,
    cursor: Option<&Cursor>,
    limit: i64,
    status: Option<&str>,
) -> Result<Vec<DocumentRow>, AppError> {
    let (cursor_ts, cursor_id) = match cursor {
        Some(c) => (Some(c.created_at), Some(c.id)),
        None => (None, None),
    };

    sqlx::query_as::<_, DocumentRow>(
        "SELECT id, tenant_id, uploaded_by, title, original_filename, \
                content_hash, object_key, mime_type, size_bytes, \
                status, failure_code, failure_detail, chunk_count, \
                created_at, updated_at, deleted_at \
           FROM documents \
          WHERE deleted_at IS NULL \
            AND ($1::timestamptz IS NULL OR (created_at, id) < ($1, $2)) \
            AND ($3::text IS NULL OR status = $3) \
          ORDER BY created_at DESC, id DESC \
          LIMIT $4",
    )
    .bind(cursor_ts)
    .bind(cursor_id)
    .bind(status)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(map_db_error)
}

/// Transitions a document to `deleting` status (soft-delete step 1).
///
/// Returns the full row so the service layer knows the `object_key`.
/// Invisible rows (cross-tenant) → `NotFound`.
pub async fn mark_deleting(tx: &mut Tx, id: Uuid) -> Result<DocumentRow, AppError> {
    sqlx::query_as::<_, DocumentRow>(
        "UPDATE documents \
            SET status = 'deleting', deleted_at = now() \
          WHERE id = $1 AND deleted_at IS NULL \
          RETURNING id, tenant_id, uploaded_by, title, original_filename, \
                    content_hash, object_key, mime_type, size_bytes, \
                    status, failure_code, failure_detail, chunk_count, \
                    created_at, updated_at, deleted_at",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

/// Transitions a document from `deleting` to `deleted` (soft-delete step 2).
///
/// Called after the object has been removed from storage.
pub async fn mark_deleted(tx: &mut Tx, id: Uuid) -> Result<(), AppError> {
    let rows = sqlx::query(
        "UPDATE documents SET status = 'deleted' WHERE id = $1 AND status = 'deleting'",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?
    .rows_affected();

    if rows == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

// ── storage_orphans (no tenant scope, raw pool) ──────────────────────────────

const MAX_ORPHAN_ERROR_CHARS: usize = 500;

fn truncate_orphan_error(err: &str) -> String {
    err.chars().take(MAX_ORPHAN_ERROR_CHARS).collect()
}

/// Records a storage object that could not be cleaned up by the normal flow.
///
/// The reconciler will retry deletion later.  Upserts so that re-recording
/// the same key just bumps the error and timestamp.
pub async fn record_orphan(
    pool: &PgPool,
    key: &str,
    tenant_id: Uuid,
    reason: &str,
    err: &str,
) -> Result<(), AppError> {
    let err = truncate_orphan_error(err);
    sqlx::query(
        "INSERT INTO storage_orphans (object_key, tenant_id, reason, last_error) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (object_key) DO UPDATE \
            SET last_error = $4, \
                next_attempt_at = now()",
    )
    .bind(key)
    .bind(tenant_id)
    .bind(reason)
    .bind(err)
    .execute(pool)
    .await
    .map_err(map_db_error)?;
    Ok(())
}

/// Atomically claims up to `limit` due, non-dead-lettered orphan rows so
/// multiple worker replicas never delete/increment the same key concurrently.
pub async fn claim_due_orphans(
    pool: &PgPool,
    limit: i64,
    claim_secs: i32,
) -> Result<Vec<OrphanRow>, AppError> {
    sqlx::query_as::<_, OrphanRow>(
        "UPDATE storage_orphans \
            SET claimed_until = now() + make_interval(secs => $2) \
          WHERE object_key IN ( \
              SELECT object_key \
                FROM storage_orphans \
               WHERE dead_lettered_at IS NULL \
                 AND next_attempt_at <= now() \
                 AND (claimed_until IS NULL OR claimed_until < now()) \
               ORDER BY next_attempt_at \
               LIMIT $1 \
                 FOR UPDATE SKIP LOCKED \
          ) \
          RETURNING object_key, tenant_id, reason, attempts, last_error, \
                    next_attempt_at, created_at",
    )
    .bind(limit)
    .bind(claim_secs)
    .fetch_all(pool)
    .await
    .map_err(map_db_error)
}

/// Removes an orphan record after successful cleanup.
pub async fn clear_orphan(pool: &PgPool, key: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM storage_orphans WHERE object_key = $1")
        .bind(key)
        .execute(pool)
        .await
        .map_err(map_db_error)?;
    Ok(())
}

/// Defers an orphan for later retry after a cleanup failure.
///
/// Increments the attempt counter and pushes `next_attempt_at` forward
/// using exponential backoff (2^attempts minutes, capped at 24 hours).
pub async fn defer_orphan(pool: &PgPool, key: &str, err: &str) -> Result<(), AppError> {
    let err = truncate_orphan_error(err);
    sqlx::query(
        "UPDATE storage_orphans \
            SET attempts = attempts + 1, \
                last_error = $2, \
                claimed_until = NULL, \
                next_attempt_at = now() + \
                    LEAST(INTERVAL '1 minute' * power(2, attempts), INTERVAL '24 hours') \
          WHERE object_key = $1",
    )
    .bind(key)
    .bind(err)
    .execute(pool)
    .await
    .map_err(map_db_error)?;
    Ok(())
}

/// Marks an orphan as dead-lettered once retry attempts are exhausted,
/// preserving the audit trail instead of silently deleting the row.
pub async fn dead_letter_orphan(pool: &PgPool, key: &str, err: &str) -> Result<(), AppError> {
    let err = truncate_orphan_error(err);
    sqlx::query(
        "UPDATE storage_orphans \
            SET attempts = attempts + 1, \
                last_error = $2, \
                claimed_until = NULL, \
                dead_lettered_at = now() \
          WHERE object_key = $1",
    )
    .bind(key)
    .bind(err)
    .execute(pool)
    .await
    .map_err(map_db_error)?;
    Ok(())
}

/// Returns `true` if any live (`deleted_at IS NULL`) document still references `key`.
pub async fn is_object_key_live(pool: &PgPool, key: &str) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>("SELECT public.is_object_key_live($1)")
        .bind(key)
        .fetch_one(pool)
        .await
        .map_err(map_db_error)
}

/// Row returned by the narrow Pass-2 `claim_stuck_deleting_documents` helper.
#[derive(Debug, FromRow)]
pub struct StuckDeletingRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub object_key: String,
}

/// Claims documents stuck in `deleting` older than `min_age_secs` via the
/// narrow `SECURITY DEFINER` helper (works under `app_runtime`).
pub async fn claim_stuck_deleting_documents(
    pool: &PgPool,
    limit: i32,
    min_age_secs: i32,
) -> Result<Vec<StuckDeletingRow>, AppError> {
    sqlx::query_as::<_, StuckDeletingRow>(
        "SELECT id, tenant_id, object_key \
           FROM public.claim_stuck_deleting_documents($1, $2)",
    )
    .bind(limit)
    .bind(min_age_secs)
    .fetch_all(pool)
    .await
    .map_err(map_db_error)
}

/// Transitions a stuck-deleting document to `deleted` via the narrow
/// `SECURITY DEFINER` helper after its storage object has been removed.
pub async fn finalize_deleted_document(pool: &PgPool, document_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>("SELECT public.finalize_deleted_document($1)")
        .bind(document_id)
        .fetch_one(pool)
        .await
        .map_err(map_db_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_outcome_created_is_debug() {
        // Smoke test that the enum derives Debug without needing a DB.
        let _msg = format!("{:?}", InsertOutcome::Created(dummy_row()));
    }

    #[test]
    fn insert_outcome_duplicate_is_debug() {
        let _msg = format!("{:?}", InsertOutcome::Duplicate(dummy_row()));
    }

    fn dummy_row() -> DocumentRow {
        DocumentRow {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            uploaded_by: None,
            title: String::new(),
            original_filename: String::new(),
            content_hash: "a".repeat(64),
            object_key: String::new(),
            mime_type: String::new(),
            size_bytes: 0,
            status: "pending".into(),
            failure_code: None,
            failure_detail: None,
            chunk_count: 0,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: None,
        }
    }
}
