//! `tenant-saas-worker`: outbox publisher, ingestion consumer, sweeper and
//! storage reconciler in one process.
//!
//! It never runs migrations. The API (development) or the migration job
//! (production) owns the schema.

use std::sync::Arc;

use axum::{routing::get, Router};
use common_config::AppConfig;
use common_messaging::{StreamClient, StreamConfig};
use tenant_saas::{app_state::AppState, handlers, workers::supervisor};
use tokio_util::sync::CancellationToken;

/// Publisher, sweeper and reconciler each use a connection besides the
/// `WORKER_CONCURRENCY` jobs.
const BACKGROUND_CONNECTIONS: u32 = 3;

fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--internal-parse-pdf") {
        return tenant_saas::ingestion::parser::run_pdf_subprocess_main();
    }

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async_main())
}

async fn async_main() -> anyhow::Result<()> {
    let config = AppConfig::load()?;
    let mut telemetry_cfg = config.telemetry.clone();
    if telemetry_cfg.service_name == "tenant-saas" {
        telemetry_cfg.service_name = "tenant-saas-worker".into();
    }
    let mut telemetry_guard =
        common_telemetry::init_telemetry(&config.app.rust_log, &telemetry_cfg);

    let needed = config.ingestion.worker_concurrency as u32 + BACKGROUND_CONNECTIONS;
    if config.database.max_connections < needed {
        tracing::warn!(
            max_connections = config.database.max_connections,
            needed,
            "DATABASE_MAX_CONNECTIONS is below WORKER_CONCURRENCY + 3; jobs may wait for a connection"
        );
    }

    let db = common_database::create_pool(&config.database).await?;
    let state = AppState::new(db, Arc::new(config.clone()))?;

    let streams = Arc::new(StreamClient::new_lazy(StreamConfig::new(
        config.redis.url.clone(),
        config.ingestion.stream.clone(),
        config.ingestion.group.clone(),
    ))?);

    let cancel = CancellationToken::new();
    let shutdown_cancel = cancel.clone();
    tokio::spawn(async move {
        tenant_saas::routes::shutdown_signal().await;
        tracing::info!("shutdown signal received");
        shutdown_cancel.cancel();
    });

    let metrics_task = config.telemetry.worker_metrics_port.map(|port| {
        let metrics_state = state.clone();
        let metrics_cancel = cancel.clone();
        let host = config.app.host.clone();
        tokio::spawn(async move {
            let addr = format!("{host}:{port}");
            match tokio::net::TcpListener::bind(&addr).await {
                Ok(listener) => {
                    tracing::info!(address = %addr, "worker metrics listening");
                    let app = Router::new()
                        .route("/metrics", get(handlers::metrics::prometheus))
                        .with_state(metrics_state);
                    if let Err(e) = axum::serve(listener, app)
                        .with_graceful_shutdown(async move {
                            metrics_cancel.cancelled().await;
                        })
                        .await
                    {
                        tracing::warn!(error = %e, "worker metrics server exited with error");
                    }
                }
                Err(e) => {
                    tracing::warn!(address = %addr, error = %e, "failed to bind worker metrics port");
                }
            }
        })
    });

    let res = supervisor::run(state.clone(), streams, cancel).await;
    if let Some(handle) = metrics_task {
        let _ = handle.await;
    }
    state.db.close().await;
    telemetry_guard.shutdown();
    res
}
