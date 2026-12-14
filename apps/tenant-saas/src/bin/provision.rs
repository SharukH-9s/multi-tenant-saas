//! `provision-schema` — operator CLI for dedicated-schema provisioning (Task 12).
//!
//! Implements Phase A + Phase B + Phase C of the provisioning protocol described
//! in `dedicated-schema-redesign-analysis.md §Task 12` and
//! `dedicated-schema-redesign-analysis.md §6 (Decision #2)`.
//!
//! ## Usage
//!
//! ```sh
//! # Provision a dedicated schema for a tenant
//! DB_OWNER_URL="postgres://db_owner:pwd@localhost/tenant_saas" \
//! DATABASE_URL="..." \           # still required by AppConfig
//! cargo run --bin provision-schema -- \
//!     --tenant-id  018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b \
//!     --schema-name tenant_018f1a2b3c4d5e6f7a8b9c0d1e2f3a4b
//!
//! # Roll back a failed or in-progress provisioning
//! DB_OWNER_URL="..." cargo run --bin provision-schema -- \
//!     --tenant-id 018f1a2b-... \
//!     --rollback
//!
//! # Check provisioning status (exit 0 = complete, 1 = incomplete)
//! DB_OWNER_URL="..." cargo run --bin provision-schema -- \
//!     --tenant-id 018f1a2b-... \
//!     --schema-name tenant_018f1a2b3c4d5e6f7a8b9c0d1e2f3a4b \
//!     --status
//! ```
//!
//! ## Environment Variables
//!
//! | Variable        | Required | Description |
//! |-----------------|----------|-------------|
//! | `DB_OWNER_URL`  | Yes      | PostgreSQL DSN for a `db_owner` account with DDL privileges |
//! | `DATABASE_URL`  | Yes      | PostgreSQL DSN for the `app_runtime` account (AppConfig) |
//! | Other `AppConfig` vars | Yes | Standard config (JWT_SECRET etc.) |
//!
//! ## Safety
//!
//! * `--schema-name` is validated against `^tenant_[a-z0-9_]{1,56}$` before
//!   any SQL is issued (Rust-side `ValidatedSchema::from_db`).
//! * The SQL function (`provision_dedicated_schema`) applies the same regex
//!   as a second-layer guard.
//! * `--rollback` only clears the `tenants` row; it never drops the schema.
//! * This binary runs as `db_owner`, not as `app_runtime`. It must never be
//!   embedded in the production API or worker binary.

use std::{env, process, time::Duration};

use common_config::AppConfig;
use common_errors::AppError;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tracing::{error, info};
use uuid::Uuid;

use tenant_saas::services::provision_service;

// ── Argument parsing ──────────────────────────────────────────────────────────

#[derive(Debug)]
struct Args {
    tenant_id: Uuid,
    schema_name: Option<String>,
    rollback: bool,
    status: bool,
}

fn parse_args() -> Result<Args, String> {
    let raw: Vec<String> = env::args().collect();
    let mut tenant_id: Option<Uuid> = None;
    let mut schema_name: Option<String> = None;
    let mut rollback = false;
    let mut status = false;

    let mut i = 1usize;
    while i < raw.len() {
        match raw[i].as_str() {
            "--tenant-id" => {
                i += 1;
                tenant_id = Some(
                    raw.get(i)
                        .ok_or("--tenant-id requires a value")?
                        .parse::<Uuid>()
                        .map_err(|_| format!("'{}' is not a valid UUID", raw[i]))?,
                );
            }
            "--schema-name" => {
                i += 1;
                schema_name = Some(raw.get(i).ok_or("--schema-name requires a value")?.clone());
            }
            "--rollback" => {
                rollback = true;
            }
            "--status" => {
                status = true;
            }
            "--help" | "-h" => {
                print_usage();
                process::exit(0);
            }
            unknown => {
                return Err(format!("Unknown argument: {unknown}"));
            }
        }
        i += 1;
    }

    let tenant_id = tenant_id.ok_or("--tenant-id is required")?;

    if rollback && status {
        return Err("--rollback and --status are mutually exclusive".to_string());
    }
    if !rollback && !status && schema_name.is_none() {
        return Err(
            "--schema-name is required for provisioning (omit only with --rollback or --status)"
                .to_string(),
        );
    }

    Ok(Args {
        tenant_id,
        schema_name,
        rollback,
        status,
    })
}

fn print_usage() {
    eprintln!(
        "provision-schema — dedicated-schema provisioner (Phase 5, Task 12)\n\
         \n\
         USAGE:\n\
         \n\
           # Provision:\n\
           provision-schema --tenant-id <UUID> --schema-name <tenant_xxx>\n\
         \n\
           # Roll back a failed provisioning:\n\
           provision-schema --tenant-id <UUID> --rollback\n\
         \n\
           # Check status (exit 0 = fully provisioned, 1 = not complete):\n\
           provision-schema --tenant-id <UUID> --schema-name <tenant_xxx> --status\n\
         \n\
         REQUIRED ENVIRONMENT VARIABLES:\n\
           DB_OWNER_URL   PostgreSQL DSN for the db_owner account\n\
           DATABASE_URL   PostgreSQL DSN for the app_runtime account\n\
           JWT_SECRET     Application JWT secret (AppConfig requirement)\n"
    );
}

// ── Main ──────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    // Initialise tracing before anything else so errors are visible.
    common_telemetry::init_tracing("info,provision_schema=info,tenant_saas=info");

    if let Err(e) = run().await {
        error!(error = %e, "provision-schema failed");
        process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Load .env if present (non-fatal).
    let _ = dotenvy::dotenv();

    // Parse CLI arguments.
    let args = parse_args().unwrap_or_else(|e| {
        eprintln!("Error: {e}\n");
        print_usage();
        process::exit(2);
    });

    // AppConfig is loaded to validate the standard environment (DATABASE_URL
    // etc.) even though we primarily use DB_OWNER_URL for DDL.
    let _config = AppConfig::load().map_err(|e| format!("config load failed: {e}"))?;

    // Build the owner pool from DB_OWNER_URL.
    let owner_url = env::var("DB_OWNER_URL").map_err(|_| {
        "DB_OWNER_URL is not set. \
         This must be a PostgreSQL DSN for the db_owner account with DDL privileges."
    })?;

    let owner_pool = build_owner_pool(&owner_url).await?;

    if args.rollback {
        return do_rollback(&owner_pool, args.tenant_id).await;
    }

    // Both --status and provisioning require a schema name.
    let schema_name = args.schema_name.as_deref().unwrap_or_else(|| {
        // Already validated in parse_args; this branch is unreachable.
        unreachable!("schema_name must be Some when not rolling back")
    });

    if args.status {
        return do_status(&owner_pool, args.tenant_id, schema_name).await;
    }

    // Default: full provisioning.
    do_provision(&owner_pool, args.tenant_id, schema_name).await
}

// ── Sub-command handlers ──────────────────────────────────────────────────────

async fn do_provision(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    info!(
        %tenant_id,
        schema_name,
        "provision-schema: starting full provisioning"
    );

    provision_service::provision_dedicated_schema(owner_pool, tenant_id, schema_name)
        .await
        .map_err(|e| format!("provisioning failed: {}", describe_app_error(&e)))?;

    info!(
        %tenant_id,
        schema_name,
        "provision-schema: provisioning complete ✓"
    );
    Ok(())
}

async fn do_rollback(
    owner_pool: &PgPool,
    tenant_id: Uuid,
) -> Result<(), Box<dyn std::error::Error>> {
    info!(%tenant_id, "provision-schema: rolling back provisioning");

    provision_service::rollback_provision(owner_pool, tenant_id)
        .await
        .map_err(|e| format!("rollback failed: {}", describe_app_error(&e)))?;

    info!(%tenant_id, "provision-schema: rollback complete ✓");
    Ok(())
}

/// Checks provisioning status and exits with code 0 (complete) or 1 (incomplete).
async fn do_status(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let schema_ok = provision_service::schema_exists(owner_pool, schema_name)
        .await
        .map_err(|e| format!("status check failed: {}", describe_app_error(&e)))?;

    let hnsw_ok = provision_service::hnsw_index_exists(owner_pool, schema_name)
        .await
        .map_err(|e| format!("status check failed: {}", describe_app_error(&e)))?;

    // Read the tenants row via a tenant-scoped owner transaction (public.tenants
    // has FORCE ROW LEVEL SECURITY).
    let (dedicated_schema, promotion_fenced) =
        provision_service::get_tenant_provision_state(owner_pool, tenant_id)
            .await
            .map_err(|e| format!("tenants query failed: {}", describe_app_error(&e)))?
            .unwrap_or((None, false));

    eprintln!("── Provisioning Status ──────────────────────────────");
    eprintln!("  tenant_id        : {tenant_id}");
    eprintln!("  schema_name      : {schema_name}");
    eprintln!("  schema exists    : {schema_ok}");
    eprintln!("  HNSW index built : {hnsw_ok}");
    eprintln!("  dedicated_schema : {:?}", dedicated_schema.as_deref());
    eprintln!("  promotion_fenced : {promotion_fenced}");

    let fully_complete = schema_ok
        && hnsw_ok
        && dedicated_schema.as_deref() == Some(schema_name)
        && !promotion_fenced;

    if fully_complete {
        eprintln!("  status           : ✓ COMPLETE");
        Ok(())
    } else {
        eprintln!("  status           : ⚠ INCOMPLETE");
        process::exit(1);
    }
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
