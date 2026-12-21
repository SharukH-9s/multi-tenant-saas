use std::sync::Arc;

use anyhow::Context;
use common_config::AppConfig;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tenant_saas::{app_state::AppState, routes};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = AppConfig::load()?;
    let mut telemetry_cfg = config.telemetry.clone();
    if telemetry_cfg.service_name == "tenant-saas" {
        telemetry_cfg.service_name = "tenant-saas-api".into();
    }
    let mut telemetry_guard =
        common_telemetry::init_telemetry(&config.app.rust_log, &telemetry_cfg);

    let is_reconcile = std::env::args().nth(1).as_deref() == Some("reconcile-orphans");
    let is_deep = is_reconcile && std::env::args().skip(2).any(|arg| arg == "--deep");

    // Migrations run in-process only in development. In production a separate
    // job runs them first, so replicas never race on the schema.
    if !is_reconcile && config.app.env == "development" {
        run_migrations(&config).await?;
    } else if !is_reconcile {
        tracing::info!("Skipping in-process migrations; run the migration job separately");
    }

    let db = common_database::create_pool(&config.database).await?;
    let state = AppState::new(db, Arc::new(config.clone()))?;

    if is_reconcile {
        tracing::info!(deep = is_deep, "Running storage orphan reconciliation");
        if is_deep {
            let url = config
                .database
                .migration_url
                .as_deref()
                .context("DATABASE_MIGRATION_URL is required for `reconcile-orphans --deep`")?;
            let owner_pool = PgPoolOptions::new()
                .max_connections(2)
                .connect(url)
                .await
                .context("connect owner pool for deep orphan sweep")?;
            let res =
                tenant_saas::services::storage_reconciler::reconcile_with_deep(&state, &owner_pool)
                    .await;
            owner_pool.close().await;
            res?;
        } else {
            tenant_saas::services::storage_reconciler::reconcile_runtime(&state).await?;
        }
        state.db.close().await;
        telemetry_guard.shutdown();
        return Ok(());
    }

    let addr = format!("{}:{}", config.app.host, config.app.port);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(address = %addr, "API listening");

    // Coordinated graceful shutdown: readiness drain -> stop accepting ->
    // drain in-flight HTTP & SSE -> close DB pools -> flush OTel spans.
    routes::serve_with_shutdown(listener, state, routes::shutdown_signal()).await?;

    telemetry_guard.shutdown();
    Ok(())
}

/// Migrations need DDL rights, so they use the `db_owner` account, never `app_runtime`.
async fn run_migrations(config: &AppConfig) -> anyhow::Result<()> {
    let url = config
        .database
        .migration_url
        .as_deref()
        .context("DATABASE_MIGRATION_URL is required to run migrations in development")?;

    tracing::info!("Running migrations (development mode)");
    let pool = PgPool::connect(url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    pool.close().await;

    Ok(())
}
