//! Structured JSON logging, optional OpenTelemetry OTLP trace export, and
//! low-cardinality Prometheus metrics recording (Phase 7, design §18, ADR-010 H6).

use std::sync::OnceLock;

use common_config::TelemetryConfig;
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{SpanExporter, WithExportConfig};
use opentelemetry_sdk::{trace::SdkTracerProvider, Resource};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

pub use metrics;
pub use metrics_exporter_prometheus::PrometheusHandle as MetricsHandle;

static PROMETHEUS_HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();

/// Installs (or returns the already-installed) global Prometheus metrics recorder.
/// Safe to call multiple times across integration tests.
pub fn init_prometheus() -> PrometheusHandle {
    PROMETHEUS_HANDLE
        .get_or_init(|| {
            PrometheusBuilder::new()
                .install_recorder()
                .expect("failed to install Prometheus metrics recorder")
        })
        .clone()
}

/// Guard holding the optional OpenTelemetry tracer provider and Prometheus handle.
/// Call [`TelemetryGuard::shutdown`] during graceful shutdown to flush pending spans.
pub struct TelemetryGuard {
    tracer_provider: Option<SdkTracerProvider>,
    prometheus: PrometheusHandle,
}

impl TelemetryGuard {
    pub fn prometheus_handle(&self) -> PrometheusHandle {
        self.prometheus.clone()
    }

    pub fn render_metrics(&self) -> String {
        self.prometheus.render()
    }

    /// Flushes pending OTel spans and shuts down the tracer provider cleanly.
    pub fn shutdown(&mut self) {
        if let Some(provider) = self.tracer_provider.take() {
            if let Err(e) = provider.shutdown() {
                tracing::warn!(error = %e, "OpenTelemetry tracer provider shutdown reported an error");
            }
        }
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Initializes structured JSON logging, the Prometheus metrics recorder, and
/// (when `OTEL_EXPORTER_OTLP_ENDPOINT` is configured) OpenTelemetry OTLP trace export.
///
/// Uses `try_init()` so repeated calls in tests never panic.
pub fn init_telemetry(rust_log: &str, cfg: &TelemetryConfig) -> TelemetryGuard {
    let prometheus = init_prometheus();
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(rust_log));

    let tracer_provider = cfg
        .otlp_endpoint
        .as_deref()
        .and_then(|endpoint| build_tracer_provider(endpoint, &cfg.service_name));

    if let Some(ref provider) = tracer_provider {
        opentelemetry::global::set_tracer_provider(provider.clone());
        let tracer = provider.tracer(cfg.service_name.clone());
        let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);
        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .json()
                    .with_current_span(true),
            )
            .with(otel_layer)
            .try_init();
    } else {
        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .json()
                    .with_current_span(true),
            )
            .try_init();
    }

    TelemetryGuard {
        tracer_provider,
        prometheus,
    }
}

/// Backwards-compatible JSON logging initializer (installs Prometheus recorder too).
pub fn init_tracing(rust_log: &str) {
    let _ = init_telemetry(rust_log, &TelemetryConfig::default());
}

fn build_tracer_provider(endpoint: &str, service_name: &str) -> Option<SdkTracerProvider> {
    let traces_endpoint = normalize_otlp_traces_endpoint(endpoint);
    let exporter = match SpanExporter::builder()
        .with_http()
        .with_endpoint(&traces_endpoint)
        .build()
    {
        Ok(exp) => exp,
        Err(e) => {
            eprintln!(
                "common-telemetry: failed to build OTLP span exporter for {traces_endpoint}: {e}"
            );
            return None;
        }
    };

    let resource = Resource::builder()
        .with_service_name(service_name.to_owned())
        .build();

    Some(
        SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .with_resource(resource)
            .build(),
    )
}

/// Normalizes a base OTLP HTTP URL (e.g. `http://localhost:4318`) to `/v1/traces`.
pub fn normalize_otlp_traces_endpoint(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1/traces") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/v1/traces")
    }
}

/// Maps an HTTP status code to a strictly low-cardinality class (`2xx`, `4xx`, `5xx`, etc.).
pub fn status_class(code: u16) -> &'static str {
    match code {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        500..=599 => "5xx",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_telemetry_is_idempotent_and_renders_prometheus() {
        let mut guard = init_telemetry("info", &TelemetryConfig::default());
        metrics::counter!("telemetry_unit_test_total", "outcome" => "ok").increment(1);
        let rendered = guard.render_metrics();
        assert!(rendered.contains("telemetry_unit_test_total"));
        guard.shutdown();

        // Calling a second time never panics.
        init_tracing("debug");
    }

    #[test]
    fn normalize_otlp_endpoint_appends_v1_traces_once() {
        assert_eq!(
            normalize_otlp_traces_endpoint("http://localhost:4318"),
            "http://localhost:4318/v1/traces"
        );
        assert_eq!(
            normalize_otlp_traces_endpoint("http://otel-collector:4318/"),
            "http://otel-collector:4318/v1/traces"
        );
        assert_eq!(
            normalize_otlp_traces_endpoint("http://localhost:4318/v1/traces"),
            "http://localhost:4318/v1/traces"
        );
    }

    #[test]
    fn status_class_buckets_codes_cleanly() {
        assert_eq!(status_class(200), "2xx");
        assert_eq!(status_class(202), "2xx");
        assert_eq!(status_class(404), "4xx");
        assert_eq!(status_class(429), "4xx");
        assert_eq!(status_class(503), "5xx");
    }
}
