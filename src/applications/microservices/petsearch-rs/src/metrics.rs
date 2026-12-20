//! The original's own metrics (`MetricEmitter`): meter `aws-otel` version `1.0` with
//! `apiBytesSent` and `petsReturned` counters and a `latency` histogram (ms), suffixed with
//! `_<INSTANCE_ID>` when that variable is set. They are exported over OTLP, as the ADOT
//! agent exports the original's `GlobalOpenTelemetry` metrics: when an OTLP endpoint is set
//! and `OTEL_METRICS_EXPORTER` is not `none`. There is no `/metrics` endpoint.

use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Counter, Histogram, MeterProvider as _};
use opentelemetry::{InstrumentationScope, KeyValue};
use opentelemetry_otlp::MetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};

pub const DIMENSION_API_NAME: &str = "apiName";
pub const DIMENSION_STATUS_CODE: &str = "statusCode";

struct AppMetrics {
    bytes_sent: Counter<u64>,
    latency: Histogram<u64>,
    pets_returned: Counter<u64>,
    provider: SdkMeterProvider,
}

static METRICS: OnceLock<AppMetrics> = OnceLock::new();

/// The metric name, with the `_<INSTANCE_ID>` suffix the original adds.
pub fn metric_name(base: &str, instance_id: Option<&str>) -> String {
    match instance_id.map(str::trim).filter(|s| !s.is_empty()) {
        // The original appends the untrimmed value.
        Some(_) => format!("{base}_{}", instance_id.unwrap_or_default()),
        None => base.to_string(),
    }
}

fn env_nonempty(name: &str) -> bool {
    std::env::var(name)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

pub fn init() {
    let exporter_kind = std::env::var("OTEL_METRICS_EXPORTER").unwrap_or_else(|_| "otlp".into());
    let disabled = std::env::var("OTEL_SDK_DISABLED")
        .map(|v| v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let endpoint_set = env_nonempty("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT")
        || env_nonempty("OTEL_EXPORTER_OTLP_ENDPOINT");
    if disabled || !endpoint_set || !exporter_kind.split(',').any(|e| e.trim() == "otlp") {
        return;
    }
    let protocol = std::env::var("OTEL_EXPORTER_OTLP_METRICS_PROTOCOL")
        .or_else(|_| std::env::var("OTEL_EXPORTER_OTLP_PROTOCOL"))
        .unwrap_or_else(|_| "http/protobuf".into());
    let built = match protocol.trim() {
        "grpc" => MetricExporter::builder().with_tonic().build(),
        "http/protobuf" => MetricExporter::builder().with_http().build(),
        other => {
            tracing::error!("unsupported OTLP protocol {other:?}; metrics are not exported");
            return;
        }
    };
    let exporter = match built {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("failed to build the OTLP metric exporter: {e}");
            return;
        }
    };
    let interval = std::env::var("OTEL_METRIC_EXPORT_INTERVAL")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(60));
    let provider = SdkMeterProvider::builder()
        .with_reader(
            PeriodicReader::builder(exporter)
                .with_interval(interval)
                .build(),
        )
        .with_resource(crate::appsignals::telemetry_resource())
        .build();
    let meter = provider.meter_with_scope(
        InstrumentationScope::builder("aws-otel")
            .with_version("1.0")
            .build(),
    );
    let instance = std::env::var("INSTANCE_ID").ok();
    let instance = instance.as_deref();
    let m = AppMetrics {
        bytes_sent: meter
            .u64_counter(metric_name("apiBytesSent", instance))
            .with_description("API request load sent in bytes")
            .with_unit("one")
            .build(),
        pets_returned: meter
            .u64_counter(metric_name("petsReturned", instance))
            .with_description("Number of pets returned by this service")
            .with_unit("one")
            .build(),
        latency: meter
            .u64_histogram(metric_name("latency", instance))
            .with_description("API latency time")
            .with_unit("ms")
            .build(),
        provider,
    };
    if METRICS.set(m).is_ok() {
        tracing::info!("exporting application metrics over OTLP");
    }
}

pub fn shutdown() {
    if let Some(m) = METRICS.get() {
        if let Err(e) = m.provider.shutdown() {
            tracing::warn!("application metrics shutdown: {e}");
        }
    }
}

/// What the original's `ApplicationFilter` records for each `/api/search` response.
pub fn record_request(api_name: &str, status: u16, latency: Duration, bytes: u64) {
    let Some(m) = METRICS.get() else { return };
    let attrs = [
        KeyValue::new(DIMENSION_API_NAME, api_name.to_string()),
        KeyValue::new(DIMENSION_STATUS_CODE, status.to_string()),
    ];
    m.latency.record(
        u64::try_from(latency.as_millis()).unwrap_or(u64::MAX),
        &attrs,
    );
    m.bytes_sent.add(bytes, &attrs);
}

pub fn record_pets_returned(count: usize) {
    if let Some(m) = METRICS.get() {
        m.pets_returned.add(count as u64, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_suffix() {
        assert_eq!(metric_name("latency", None), "latency");
        assert_eq!(metric_name("latency", Some("  ")), "latency");
        assert_eq!(metric_name("latency", Some("i-1")), "latency_i-1");
    }
}
