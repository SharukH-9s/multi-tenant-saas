//! Storage orphan reconciler.
//!
//! Runs three passes to close gaps in the normal upload/delete flows:
//!
//! | Pass | What it does | Role |
//! |------|--------------|------|
//! | 1    | Retry recorded orphans (`storage_orphans`) whose backoff expired. | `app_runtime` |
//! | 2    | Finalize documents stuck in `deleting` for >1 minute. | `app_runtime` (via narrow `SECURITY DEFINER` helpers) |
//! | 3    | Deep sweep: stream bucket objects and remove aged unreferenced keys. | `db_owner` (one-shot `reconcile-orphans --deep` CLI) |
//!
//! Runtime API and worker servers never hold `db_owner` credentials; Pass 1
//! and Pass 2 run autonomously inside `tenant-saas-worker` using `app_runtime`.

use std::collections::HashSet;

use chrono::{Duration, Utc};
use common_errors::AppError;
use futures_util::StreamExt;
use sqlx::PgPool;
use tracing::{error, info, warn};

use crate::{
    app_state::AppState,
    repositories::document_repo::{
        claim_due_orphans, claim_stuck_deleting_documents, clear_orphan, dead_letter_orphan,
        defer_orphan, finalize_deleted_document, is_object_key_live, record_orphan,
    },
};

// ── Constants ────────────────────────────────────────────────────────────────

/// Move an orphan to dead-letter status after this many failed delete attempts.
const MAX_ORPHAN_ATTEMPTS: i32 = 10;

/// Lease window while one worker replica is deleting a Pass 1 orphan key.
const ORPHAN_CLAIM_SECS: i32 = 300;

/// Maximum Pass 1 batches per reconcile tick (10 × 100 = 1,000 keys/tick).
const MAX_PASS1_BATCHES: usize = 10;

/// A document must have been stuck in `deleting` for at least this long before
/// the reconciler finalizes it. Prevents racing with the normal delete path.
const STUCK_DELETING_MINS: i64 = 1;

/// Number of aged keys checked per batched `ANY($1)` SQL query in Pass 3.
const PASS3_LOOKUP_BATCH: usize = 500;

// ── Report ───────────────────────────────────────────────────────────────────

/// Summary returned (and logged) after each reconcile run.
#[derive(Debug, Default)]
pub struct ReconcileReport {
    /// Orphan rows from `storage_orphans` attempted this run.
    pub retried: usize,
    /// Of those, keys successfully deleted from storage (or cleared because live).
    pub deleted: usize,
    /// Of those, keys that failed again (deferred or dead-lettered).
    pub still_failing: usize,
    /// Of `still_failing`, rows moved to `dead_lettered_at` after max attempts.
    pub dead_lettered: usize,
    /// Documents finalized from `deleting` → `deleted` by Pass 2.
    pub finalized: usize,
    /// Objects examined by the deep sweep (Pass 3).
    pub swept: usize,
    /// Unreferenced aged objects removed by the deep sweep (Pass 3).
    pub deep_deleted: usize,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Runs Pass 1 and Pass 2 using `state.db` (`app_runtime` only, zero `db_owner` pool).
pub async fn reconcile_runtime(state: &AppState) -> Result<ReconcileReport, AppError> {
    reconcile_inner(state, None).await
}

/// Runs Pass 1, Pass 2, and Pass 3 (`deep` bucket sweep).
///
/// Intended only for the one-shot `reconcile-orphans --deep` operator CLI/CronJob
/// passing an explicit `db_owner` pool.
pub async fn reconcile_with_deep(
    state: &AppState,
    owner_pool: &PgPool,
) -> Result<ReconcileReport, AppError> {
    reconcile_inner(state, Some(owner_pool)).await
}

async fn reconcile_inner(
    state: &AppState,
    owner_pool: Option<&PgPool>,
) -> Result<ReconcileReport, AppError> {
    let mut report = ReconcileReport::default();

    pass1_retry_orphans(state, &mut report).await?;
    pass2_finalize_stuck_deleting(state, &mut report).await?;
    if let Some(pool) = owner_pool {
        pass3_deep_sweep(state, pool, &mut report).await?;
    }

    info!(
        deep = owner_pool.is_some(),
        retried = report.retried,
        deleted = report.deleted,
        still_failing = report.still_failing,
        dead_lettered = report.dead_lettered,
        finalized = report.finalized,
        swept = report.swept,
        deep_deleted = report.deep_deleted,
        "storage reconcile complete"
    );
    Ok(report)
}

// ── Pass 1: retry recorded orphans (100% Rust under app_runtime) ─────────────

async fn pass1_retry_orphans(
    state: &AppState,
    report: &mut ReconcileReport,
) -> Result<(), AppError> {
    for _ in 0..MAX_PASS1_BATCHES {
        let orphans = claim_due_orphans(&state.db, 100, ORPHAN_CLAIM_SECS).await?;
        let batch_len = orphans.len();

        for row in orphans {
            report.retried += 1;

            // Safety guard (especially for ambiguous `tx.commit()` failures):
            // never delete a key from storage if a live document row owns it.
            match is_object_key_live(&state.db, &row.object_key).await {
                Ok(true) => {
                    warn!(
                        tenant_id = ?row.tenant_id,
                        "pass1: orphan key belongs to a live document; clearing orphan row without deleting object"
                    );
                    if let Err(e) = clear_orphan(&state.db, &row.object_key).await {
                        warn!(tenant_id = ?row.tenant_id, error = %e, "pass1: failed to clear live-key orphan");
                    }
                    continue;
                }
                Ok(false) => {}
                Err(e) => {
                    warn!(tenant_id = ?row.tenant_id, error = %e, "pass1: live-key check failed; skipping row");
                    continue;
                }
            }

            match state.storage.delete(&row.object_key).await {
                Ok(()) => {
                    if let Err(e) = clear_orphan(&state.db, &row.object_key).await {
                        warn!(tenant_id = ?row.tenant_id, error = %e, "pass1: failed to clear deleted orphan");
                        continue;
                    }
                    report.deleted += 1;
                }
                Err(e) => {
                    report.still_failing += 1;
                    let err_str = e.to_string();

                    if row.attempts + 1 >= MAX_ORPHAN_ATTEMPTS {
                        error!(
                            tenant_id = ?row.tenant_id,
                            attempts = row.attempts + 1,
                            err = %err_str,
                            "orphan exceeded max attempts; moving to dead letter"
                        );
                        if let Err(db_err) =
                            dead_letter_orphan(&state.db, &row.object_key, &err_str).await
                        {
                            warn!(tenant_id = ?row.tenant_id, error = %db_err, "pass1: failed to dead-letter orphan");
                            continue;
                        }
                        metrics::counter!("storage_orphans_dead_lettered_total").increment(1);
                        report.dead_lettered += 1;
                    } else if let Err(db_err) =
                        defer_orphan(&state.db, &row.object_key, &err_str).await
                    {
                        warn!(tenant_id = ?row.tenant_id, error = %db_err, "pass1: failed to defer orphan");
                    }
                }
            }
        }

        if batch_len < 100 {
            break;
        }
    }

    Ok(())
}

// ── Pass 2: finalize documents stuck in `deleting` (via SECURITY DEFINER) ────

async fn pass2_finalize_stuck_deleting(
    state: &AppState,
    report: &mut ReconcileReport,
) -> Result<(), AppError> {
    let min_age_secs = (STUCK_DELETING_MINS * 60) as i32;
    let stuck = claim_stuck_deleting_documents(&state.db, 100, min_age_secs).await?;

    for row in stuck {
        // Delete the storage object first. If this fails, record + defer it in
        // `storage_orphans` so exponential backoff applies and Pass 2 skips it
        // until the backoff elapses.
        if let Err(e) = state.storage.delete(&row.object_key).await {
            let err_str = e.to_string();
            warn!(
                doc_id = %row.id,
                tenant_id = %row.tenant_id,
                err = %err_str,
                "pass2: failed to delete storage object; deferring via storage_orphans"
            );
            if record_orphan(
                &state.db,
                &row.object_key,
                row.tenant_id,
                "delete_failed",
                &err_str,
            )
            .await
            .is_ok()
            {
                let _ = defer_orphan(&state.db, &row.object_key, &err_str).await;
            }
            continue;
        }

        match finalize_deleted_document(&state.db, row.id).await {
            Ok(true) => {
                info!(
                    doc_id = %row.id,
                    tenant_id = %row.tenant_id,
                    "pass2: finalized stuck-deleting document"
                );
                report.finalized += 1;
            }
            Ok(false) => {}
            Err(e) => {
                warn!(
                    doc_id = %row.id,
                    tenant_id = %row.tenant_id,
                    error = %e,
                    "pass2: failed to finalize deleted document"
                );
            }
        }
    }

    Ok(())
}

// ── Pass 3: deep sweep (streamed listing + batched object_key index lookup) ─

async fn pass3_deep_sweep(
    state: &AppState,
    owner_pool: &PgPool,
    report: &mut ReconcileReport,
) -> Result<(), AppError> {
    let retention_secs = state.config.storage.orphan_retention_secs as i64;
    let mut stream = state
        .storage
        .list_stream("tenants/")
        .await
        .map_err(|e| AppError::Internal(format!("reconciler list failed: {e}")))?;

    let mut aged_batch: Vec<String> = Vec::with_capacity(PASS3_LOOKUP_BATCH);

    while let Some(item) = stream.next().await {
        let obj = item.map_err(|e| AppError::Internal(format!("reconciler list failed: {e}")))?;
        report.swept += 1;

        // ⚠️  AGE GUARD — this is the ONLY protection against deleting objects
        // that are still being written.  An in-flight upload can keep an object
        // key in storage for up to `max_upload_bytes / network_speed` seconds
        // before the `insert_pending` row appears.  We therefore refuse to
        // touch any object whose `last_modified` timestamp is more recent than
        // `orphan_retention_secs` ago.  Lowering this value below the maximum
        // expected upload duration WILL cause data loss.  Do not remove this
        // guard without a thorough audit.
        let age_cutoff = Utc::now() - Duration::seconds(retention_secs);
        if obj.last_modified > age_cutoff {
            continue;
        }

        aged_batch.push(obj.key);
        if aged_batch.len() >= PASS3_LOOKUP_BATCH {
            flush_pass3_batch(state, owner_pool, &mut aged_batch, report).await?;
        }
    }

    if !aged_batch.is_empty() {
        flush_pass3_batch(state, owner_pool, &mut aged_batch, report).await?;
    }

    Ok(())
}

async fn flush_pass3_batch(
    state: &AppState,
    owner_pool: &PgPool,
    batch: &mut Vec<String>,
    report: &mut ReconcileReport,
) -> Result<(), AppError> {
    let live_keys: Vec<String> = sqlx::query_scalar(
        "SELECT object_key \
           FROM public.documents \
          WHERE object_key = ANY($1) \
            AND deleted_at IS NULL",
    )
    .bind(&*batch)
    .fetch_all(owner_pool)
    .await
    .map_err(|e| AppError::Internal(format!("reconciler sweep query failed: {e}")))?;

    let live_set: HashSet<String> = live_keys.into_iter().collect();

    for key in batch.drain(..) {
        if live_set.contains(&key) {
            continue;
        }
        match state.storage.delete(&key).await {
            Ok(()) => {
                info!("pass3: removed unreferenced orphan object");
                report.deep_deleted += 1;
            }
            Err(e) => {
                warn!(err = %e, "pass3: failed to delete orphan object");
            }
        }
    }

    Ok(())
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_default_is_all_zeros() {
        let r = ReconcileReport::default();
        assert_eq!(r.retried, 0);
        assert_eq!(r.deleted, 0);
        assert_eq!(r.still_failing, 0);
        assert_eq!(r.dead_lettered, 0);
        assert_eq!(r.finalized, 0);
        assert_eq!(r.swept, 0);
        assert_eq!(r.deep_deleted, 0);
    }

    #[test]
    fn report_is_debug() {
        let _ = format!("{:?}", ReconcileReport::default());
    }

    #[test]
    fn stuck_deleting_mins_is_positive() {
        const { assert!(STUCK_DELETING_MINS > 0) };
    }

    #[test]
    fn max_orphan_attempts_is_reasonable() {
        assert!((3..=100).contains(&MAX_ORPHAN_ATTEMPTS));
    }
}
