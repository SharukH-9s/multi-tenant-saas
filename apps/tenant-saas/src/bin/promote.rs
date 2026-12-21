//! `promote-tenant` — sole operator CLI for Option B.1 dedicated-schema
//! lifecycle (promotion, status, emergency fencing, zero-data-loss rollback,
//! and Phase 5 deferred cleanup).
//!
//! Runs with `db_owner` credentials (`DB_OWNER_URL`) and must never be embedded
//! in the production API or worker processes.
//!
//! ## Usage
//!
//! ```sh
//! # 1. Promote an empty or populated tenant (Phases 0–4; leaves public rows intact)
//! DB_OWNER_URL="postgres://db_owner:pwd@localhost/tenant_saas" \
//! cargo run --bin promote-tenant -- \
//!     --tenant-id 018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b [--schema-name tenant_xxx]
//!
//! # 2. Check status (exit 0 = promoted, unfenced, valid GIN & HNSW; exit 1 otherwise)
//! DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
//!     --tenant-id 018f1a2b-... --status
//!
//! # 3. Emergency manual write-fence / unfence (drains in-flight writers)
//! DB_OWNER_URL="..." cargo run --bin promote-tenant -- --tenant-id 018f1a2b-... --fence
//! DB_OWNER_URL="..." cargo run --bin promote-tenant -- --tenant-id 018f1a2b-... --unfence
//!
//! # 4. Zero-data-loss rollback (reverse-syncs post-cutover writes; never drops schema)
//! DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
//!     --tenant-id 018f1a2b-... --rollback
//!
//! # 5. Phase 5 deferred batched cleanup (run after 24h observation window)
//! DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
//!     --tenant-id 018f1a2b-... --cleanup [--dry-run | --reindex-public] [--batch-size 5000] [--pause-ms 100]
//! ```

use std::{env, process, time::Duration};

use common_errors::AppError;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tracing::{error, info};
use uuid::Uuid;

use tenant_saas::{
    domain::chunk::ValidatedSchema,
    services::promotion_service::{self, PromotionOptions},
};

// ── Argument parsing ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Promote,
    Status,
    Fence,
    Unfence,
    Rollback,
    Cleanup,
}

#[derive(Debug, PartialEq, Eq)]
struct Args {
    tenant_id: Uuid,
    schema_name: String,
    mode: Mode,
    dry_run: bool,
    reindex_public: bool,
    batch_size: i64,
    pause_ms: u64,
    lock_timeout_secs: u64,
}

enum ParseOutcome {
    Args(Args),
    Help,
}

fn parse_args_from<I>(iter: I) -> Result<ParseOutcome, String>
where
    I: IntoIterator<Item = String>,
{
    let raw: Vec<String> = iter.into_iter().collect();
    let mut tenant_id: Option<Uuid> = None;
    let mut schema_name: Option<String> = None;
    let mut mode: Option<Mode> = None;
    let mut dry_run = false;
    let mut reindex_public = false;
    let mut batch_size = promotion_service::DEFAULT_COPY_BATCH_SIZE;
    let mut pause_ms = promotion_service::DEFAULT_CLEANUP_PAUSE.as_millis() as u64;
    let mut lock_timeout_secs = promotion_service::DEFAULT_LOCK_TIMEOUT.as_secs();

    let set_mode = |slot: &mut Option<Mode>, next: Mode| -> Result<(), String> {
        if slot.is_some() {
            return Err(
                "--status, --fence, --unfence, --rollback, and --cleanup are mutually exclusive"
                    .into(),
            );
        }
        *slot = Some(next);
        Ok(())
    };

    let mut i = 1usize;
    while i < raw.len() {
        match raw[i].as_str() {
            "--tenant-id" => {
                i += 1;
                let val = raw.get(i).ok_or("--tenant-id requires a value")?;
                tenant_id = Some(
                    val.parse::<Uuid>()
                        .map_err(|_| format!("'{val}' is not a valid UUID"))?,
                );
            }
            "--schema-name" => {
                i += 1;
                schema_name = Some(raw.get(i).ok_or("--schema-name requires a value")?.clone());
            }
            "--status" => set_mode(&mut mode, Mode::Status)?,
            "--fence" => set_mode(&mut mode, Mode::Fence)?,
            "--unfence" => set_mode(&mut mode, Mode::Unfence)?,
            "--rollback" => set_mode(&mut mode, Mode::Rollback)?,
            "--cleanup" => set_mode(&mut mode, Mode::Cleanup)?,
            "--dry-run" => dry_run = true,
            "--reindex-public" => reindex_public = true,
            "--batch-size" => {
                i += 1;
                let val = raw.get(i).ok_or("--batch-size requires a value")?;
                batch_size = val
                    .parse::<i64>()
                    .map_err(|_| format!("'{val}' is not a valid integer for --batch-size"))?;
            }
            "--pause-ms" => {
                i += 1;
                let val = raw.get(i).ok_or("--pause-ms requires a value")?;
                pause_ms = val
                    .parse::<u64>()
                    .map_err(|_| format!("'{val}' is not a valid integer for --pause-ms"))?;
            }
            "--lock-timeout-secs" => {
                i += 1;
                let val = raw.get(i).ok_or("--lock-timeout-secs requires a value")?;
                lock_timeout_secs = val.parse::<u64>().map_err(|_| {
                    format!("'{val}' is not a valid integer for --lock-timeout-secs")
                })?;
            }
            "--help" | "-h" => return Ok(ParseOutcome::Help),
            unknown => return Err(format!("Unknown argument: {unknown}")),
        }
        i += 1;
    }

    let tenant_id = tenant_id.ok_or("--tenant-id is required")?;
    let mode = mode.unwrap_or(Mode::Promote);

    if dry_run && mode != Mode::Cleanup {
        return Err("--dry-run is only valid with --cleanup".into());
    }
    if reindex_public && mode != Mode::Cleanup {
        return Err("--reindex-public is only valid with --cleanup".into());
    }
    if dry_run && reindex_public {
        return Err("--dry-run and --reindex-public are mutually exclusive".into());
    }

    let schema_name = schema_name.unwrap_or_else(|| {
        ValidatedSchema::default_for_tenant(tenant_id)
            .as_str()
            .to_owned()
    });

    Ok(ParseOutcome::Args(Args {
        tenant_id,
        schema_name,
        mode,
        dry_run,
        reindex_public,
        batch_size,
        pause_ms,
        lock_timeout_secs,
    }))
}

fn print_usage() {
    eprintln!(
        "promote-tenant — Option B.1 dedicated-schema lifecycle CLI\n\
         \n\
         USAGE:\n\
         \n\
           # Promote an empty or populated tenant (Phases 0-4; keeps public rows intact):\n\
           promote-tenant --tenant-id <UUID> [--schema-name <tenant_xxx>] [--batch-size 5000] [--lock-timeout-secs 30]\n\
         \n\
           # Check promotion status (exit 0 = promoted, unfenced, valid GIN & HNSW; 1 = not ready):\n\
           promote-tenant --tenant-id <UUID> [--schema-name <tenant_xxx>] --status\n\
         \n\
           # Emergency manual write-fence / unfence (drains in-flight writers cleanly):\n\
           promote-tenant --tenant-id <UUID> --fence   [--lock-timeout-secs 30]\n\
           promote-tenant --tenant-id <UUID> --unfence [--lock-timeout-secs 30]\n\
         \n\
           # Zero-data-loss rollback to public.document_chunks (reverse-syncs post-cutover writes):\n\
           promote-tenant --tenant-id <UUID> --rollback [--batch-size 5000] [--lock-timeout-secs 30]\n\
         \n\
           # Phase 5 deferred batched cleanup (run after 24h observation window):\n\
           promote-tenant --tenant-id <UUID> --cleanup [--dry-run | --reindex-public] [--batch-size 5000] [--pause-ms 100]\n\
         \n\
         REQUIRED ENVIRONMENT VARIABLES:\n\
           DB_OWNER_URL   PostgreSQL DSN for the db_owner account\n"
    );
}

// ── Main ──────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    common_telemetry::init_tracing("info,promote_tenant=info,tenant_saas=info");

    if let Err(e) = run().await {
        error!(error = %e, "promote-tenant failed");
        process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _ = dotenvy::dotenv();

    let args = match parse_args_from(env::args()) {
        Ok(ParseOutcome::Args(args)) => args,
        Ok(ParseOutcome::Help) => {
            print_usage();
            return Ok(());
        }
        Err(e) => {
            eprintln!("Error: {e}\n");
            print_usage();
            process::exit(2);
        }
    };

    let owner_url = env::var("DB_OWNER_URL").map_err(|_| {
        "DB_OWNER_URL is not set. \
         This must be a PostgreSQL DSN for the db_owner account with DDL privileges."
    })?;
    let owner_pool = build_owner_pool(&owner_url).await?;

    let opts = PromotionOptions {
        copy_batch_size: args.batch_size,
        cleanup_batch_size: args.batch_size,
        cleanup_batch_pause: Duration::from_millis(args.pause_ms),
        lock_timeout: Duration::from_secs(args.lock_timeout_secs),
    };

    match args.mode {
        Mode::Promote => do_promote(&owner_pool, &args, &opts).await,
        Mode::Status => do_status(&owner_pool, &args).await,
        Mode::Fence => do_fence(&owner_pool, &args, &opts, true).await,
        Mode::Unfence => do_fence(&owner_pool, &args, &opts, false).await,
        Mode::Rollback => do_rollback(&owner_pool, &args, &opts).await,
        Mode::Cleanup => do_cleanup(&owner_pool, &args, &opts).await,
    }
}

// ── Sub-command handlers ──────────────────────────────────────────────────────

async fn do_promote(
    owner_pool: &PgPool,
    args: &Args,
    opts: &PromotionOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    info!(
        tenant_id = %args.tenant_id,
        schema_name = %args.schema_name,
        "promote-tenant: starting Phases 0-4"
    );

    let report =
        promotion_service::promote_tenant(owner_pool, args.tenant_id, &args.schema_name, opts)
            .await
            .map_err(|e| format!("promotion failed: {}", describe_app_error(&e)))?;

    eprintln!("── Promotion Complete ───────────────────────────────");
    eprintln!("  tenant_id            : {}", report.tenant_id);
    eprintln!("  schema_name          : {}", report.schema_name);
    eprintln!("  already_promoted     : {}", report.already_promoted);
    eprintln!(
        "  pre-copy rows        : {} ({} batches)",
        report.pre_copy_rows, report.pre_copy_batches
    );
    eprintln!(
        "  catch-up (Phase 1c)  : inserted={} pruned={}",
        report.catchup_inserted_rows, report.catchup_pruned_rows
    );
    eprintln!(
        "  cutover delta (P2/3) : inserted={} pruned={}",
        report.delta_inserted_rows, report.delta_pruned_rows
    );
    eprintln!(
        "  public chunks        : {} (preserved for rollback)",
        report.public_chunk_count
    );
    eprintln!("  dedicated chunks     : {}", report.dedicated_chunk_count);
    eprintln!(
        "  timings (ms)         : ddl={} pre_copy={} gin={} hnsw={} catchup={} cutover={} total={}",
        report.phase0_ddl_ms,
        report.phase1_pre_copy_ms,
        report.phase1b_gin_ms,
        report.phase1b_hnsw_ms,
        report.phase1c_catchup_ms,
        report.phase2_3_cutover_ms,
        report.total_ms
    );
    eprintln!("  next step            : observe health (24h), then run --cleanup");
    Ok(())
}

async fn do_status(owner_pool: &PgPool, args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let st = promotion_service::get_promotion_status(owner_pool, args.tenant_id, &args.schema_name)
        .await
        .map_err(|e| format!("status check failed: {}", describe_app_error(&e)))?;

    eprintln!("── Promotion Status ─────────────────────────────────");
    eprintln!("  tenant_id        : {}", st.tenant_id);
    eprintln!("  target schema    : {}", st.schema_name);
    eprintln!("  dedicated_schema : {:?}", st.dedicated_schema.as_deref());
    eprintln!("  promotion_fenced : {}", st.promotion_fenced);
    eprintln!("  schema exists    : {}", st.schema_exists);
    eprintln!("  GIN index valid  : {}", st.gin_index_valid);
    eprintln!("  HNSW index valid : {}", st.hnsw_index_valid);
    eprintln!("  public chunks    : {}", st.public_chunk_count);
    eprintln!("  dedicated chunks : {:?}", st.dedicated_chunk_count);

    let ready = st.schema_exists
        && st.gin_index_valid
        && st.hnsw_index_valid
        && st.dedicated_schema.as_deref() == Some(st.schema_name.as_str())
        && !st.promotion_fenced;

    if ready {
        eprintln!("  status           : ✓ PROMOTED");
        Ok(())
    } else {
        eprintln!("  status           : ⚠ NOT PROMOTED");
        process::exit(1);
    }
}

async fn do_fence(
    owner_pool: &PgPool,
    args: &Args,
    opts: &PromotionOptions,
    fenced: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let report = promotion_service::set_promotion_fence(owner_pool, args.tenant_id, fenced, opts)
        .await
        .map_err(|e| format!("fence update failed: {}", describe_app_error(&e)))?;

    eprintln!("── Promotion Write-Fence Updated ────────────────────");
    eprintln!("  tenant_id        : {}", report.tenant_id);
    eprintln!("  previous_fenced  : {}", report.previous_fenced);
    eprintln!("  promotion_fenced : {}", report.promotion_fenced);
    eprintln!("  duration (ms)    : {}", report.duration_ms);
    Ok(())
}

async fn do_rollback(
    owner_pool: &PgPool,
    args: &Args,
    opts: &PromotionOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let report = promotion_service::rollback_promotion(owner_pool, args.tenant_id, opts)
        .await
        .map_err(|e| format!("rollback failed: {}", describe_app_error(&e)))?;

    eprintln!("── Rollback Complete ────────────────────────────────");
    eprintln!("  tenant_id          : {}", report.tenant_id);
    eprintln!(
        "  previous_schema    : {:?}",
        report.previous_schema.as_deref()
    );
    eprintln!("  pre-copied rows    : {}", report.pre_copied_rows);
    eprintln!("  pruned public rows : {}", report.pruned_public_rows);
    eprintln!("  restored rows      : {}", report.restored_rows);
    eprintln!("  duration (ms)      : {}", report.duration_ms);
    eprintln!("  routing            : public.document_chunks (dedicated schema preserved)");
    Ok(())
}

async fn do_cleanup(
    owner_pool: &PgPool,
    args: &Args,
    opts: &PromotionOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let report =
        promotion_service::cleanup_public_chunks(owner_pool, args.tenant_id, opts, args.dry_run)
            .await
            .map_err(|e| format!("cleanup failed: {}", describe_app_error(&e)))?;

    eprintln!("── Phase 5 Cleanup ──────────────────────────────────");
    eprintln!("  tenant_id             : {}", report.tenant_id);
    eprintln!("  dedicated_schema      : {}", report.schema_name);
    eprintln!("  dry_run               : {}", report.dry_run);
    eprintln!(
        "  deleted public rows   : {} ({} batches)",
        report.deleted_rows, report.batches
    );
    eprintln!("  remaining public rows : {}", report.remaining_public_rows);
    eprintln!("  duration (ms)         : {}", report.duration_ms);

    if args.reindex_public {
        let reclaim = promotion_service::reclaim_public_index(owner_pool)
            .await
            .map_err(|e| format!("--reindex-public failed: {}", describe_app_error(&e)))?;
        eprintln!("── Shared HNSW Reclaim (--reindex-public) ───────────");
        eprintln!(
            "  REINDEX CONCURRENTLY public HNSW (ms)        : {}",
            reclaim.reindex_ms
        );
        eprintln!(
            "  VACUUM public.document_chunks (ms)           : {}",
            reclaim.vacuum_ms
        );
        eprintln!(
            "  total reclaim (ms)                           : {}",
            reclaim.total_ms
        );
    } else if !report.dry_run && report.deleted_rows > 0 {
        eprintln!(
            "  note                  : to reclaim dead HNSW graph memory in public, re-run with \
             --reindex-public or run:\n\
             \x20                         REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx;\n\
             \x20                         VACUUM public.document_chunks;"
        );
    }
    Ok(())
}

// ── Helpers ───────────────────────────────────────────────────────────────────

async fn build_owner_pool(url: &str) -> Result<PgPool, Box<dyn std::error::Error>> {
    PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(10))
        .connect(url)
        .await
        .map_err(|e| format!("cannot connect to DB_OWNER_URL: {e}").into())
}

fn describe_app_error(e: &AppError) -> String {
    match e {
        AppError::NotFound => "tenant not found".to_string(),
        AppError::Conflict { code, message } => format!("conflict [{code}]: {message}"),
        AppError::Validation(msg) => format!("validation: {msg}"),
        AppError::Internal(msg) => format!("internal: {msg}"),
        other => format!("{other}"),
    }
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn to_strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn default_promote_uses_tenant_uuid_schema_name() {
        let tid = "018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b";
        let ParseOutcome::Args(args) =
            parse_args_from(to_strings(&["promote-tenant", "--tenant-id", tid])).unwrap()
        else {
            panic!("expected Args");
        };
        assert_eq!(args.mode, Mode::Promote);
        assert_eq!(args.schema_name, "tenant_018f1a2b3c4d5e6f7a8b9c0d1e2f3a4b");
        assert!(!args.dry_run);
        assert!(!args.reindex_public);
        assert_eq!(args.batch_size, promotion_service::DEFAULT_COPY_BATCH_SIZE);
    }

    #[test]
    fn cleanup_with_dry_run_and_custom_knobs_parses() {
        let tid = "018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b";
        let ParseOutcome::Args(args) = parse_args_from(to_strings(&[
            "promote-tenant",
            "--tenant-id",
            tid,
            "--cleanup",
            "--dry-run",
            "--batch-size",
            "1000",
            "--pause-ms",
            "50",
        ]))
        .unwrap() else {
            panic!("expected Args");
        };
        assert_eq!(args.mode, Mode::Cleanup);
        assert!(args.dry_run);
        assert!(!args.reindex_public);
        assert_eq!(args.batch_size, 1000);
        assert_eq!(args.pause_ms, 50);
    }

    #[test]
    fn fence_unfence_and_reindex_public_parse_cleanly() {
        let tid = "018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b";
        let ParseOutcome::Args(fenced) = parse_args_from(to_strings(&[
            "promote-tenant",
            "--tenant-id",
            tid,
            "--fence",
        ]))
        .unwrap() else {
            panic!("expected Args");
        };
        assert_eq!(fenced.mode, Mode::Fence);

        let ParseOutcome::Args(unfenced) = parse_args_from(to_strings(&[
            "promote-tenant",
            "--tenant-id",
            tid,
            "--unfence",
        ]))
        .unwrap() else {
            panic!("expected Args");
        };
        assert_eq!(unfenced.mode, Mode::Unfence);

        let ParseOutcome::Args(clean_reidx) = parse_args_from(to_strings(&[
            "promote-tenant",
            "--tenant-id",
            tid,
            "--cleanup",
            "--reindex-public",
        ]))
        .unwrap() else {
            panic!("expected Args");
        };
        assert_eq!(clean_reidx.mode, Mode::Cleanup);
        assert!(clean_reidx.reindex_public);
        assert!(!clean_reidx.dry_run);
    }

    #[test]
    fn conflicting_modes_and_misplaced_flags_are_rejected() {
        let tid = "018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b";
        for bad in [
            &[
                "promote-tenant",
                "--tenant-id",
                tid,
                "--rollback",
                "--cleanup",
            ][..],
            &["promote-tenant", "--tenant-id", tid, "--fence", "--unfence"][..],
            &["promote-tenant", "--tenant-id", tid, "--fence", "--status"][..],
            &["promote-tenant", "--tenant-id", tid, "--dry-run"][..],
            &["promote-tenant", "--tenant-id", tid, "--reindex-public"][..],
            &[
                "promote-tenant",
                "--tenant-id",
                tid,
                "--cleanup",
                "--dry-run",
                "--reindex-public",
            ][..],
        ] {
            assert!(
                parse_args_from(to_strings(bad)).is_err(),
                "expected error for {bad:?}"
            );
        }
    }
}
