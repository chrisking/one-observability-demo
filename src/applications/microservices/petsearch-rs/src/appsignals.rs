//! AWS Application Signals, as ADOT's `AwsSpanMetricsProcessor` produces them for the
//! original under the ADOT Java agent: `Latency` (ms), `Error` and `Fault` delta exponential
//! histograms, one series per local-root operation and one per client dependency call,
//! exported over OTLP http/protobuf to `OTEL_AWS_APPLICATION_SIGNALS_EXPORTER_ENDPOINT`.
//! The same `aws.*` attributes are put on the spans.

use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::metrics::{Histogram, MeterProvider as _};
use opentelemetry::KeyValue;
use opentelemetry_otlp::{MetricExporter, Protocol, WithExportConfig};
use opentelemetry_sdk::metrics::{
    Aggregation, Instrument, PeriodicReader, SdkMeterProvider, Stream, Temporality,
};
use opentelemetry_sdk::Resource;

pub const SCOPE: &str = "AwsSpanMetricsProcessor";
const DEFAULT_ENDPOINT: &str = "http://localhost:4316/v1/metrics";

tokio::task_local! {
    /// The `aws.local.operation` of the request being served.
    pub static LOCAL_OPERATION: String;
}

struct Signals {
    latency: Histogram<f64>,
    error: Histogram<f64>,
    fault: Histogram<f64>,
    provider: SdkMeterProvider,
}

static SIGNALS: OnceLock<Signals> = OnceLock::new();

/// How a call ended, as the metrics processor classifies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    /// HTTP 4xx
    Error,
    /// HTTP 5xx, or a failure without a response
    Fault,
}

impl Outcome {
    /// From an HTTP status code (4xx error, 5xx fault).
    pub fn from_status(status: u16) -> Self {
        match status {
            400..=499 => Outcome::Error,
            500..=599 => Outcome::Fault,
            _ => Outcome::Ok,
        }
    }
}

/// A remote dependency of a CLIENT span.
#[derive(Debug, Clone)]
pub struct Remote {
    pub service: String,
    pub operation: String,
    /// Further `aws.remote.*` attributes (resource type, identifiers, ...).
    pub attributes: Vec<KeyValue>,
}

impl Remote {
    pub fn new(service: impl Into<String>, operation: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            operation: operation.into(),
            attributes: Vec::new(),
        }
    }

    pub fn with(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.attributes.push(KeyValue::new(key, value.into()));
        self
    }

    fn span_attributes(&self) -> Vec<KeyValue> {
        let mut out = vec![
            KeyValue::new("aws.remote.service", self.service.clone()),
            KeyValue::new("aws.remote.operation", self.operation.clone()),
        ];
        out.extend(self.attributes.iter().cloned());
        out
    }
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Resource shared by the meter and trace providers: the `OTEL_RESOURCE_ATTRIBUTES` (read
/// by the SDK's environment detector), `service.name`, and the `aws.local.service`
/// attribute that ADOT sets.
pub fn telemetry_resource() -> Resource {
    let name = service_name();
    Resource::builder()
        .with_attribute(KeyValue::new("service.name", name.clone()))
        .with_attribute(KeyValue::new("aws.local.service", name))
        .build()
}

/// `service.name` from `OTEL_SERVICE_NAME` or `OTEL_RESOURCE_ATTRIBUTES`.
pub fn service_name() -> String {
    parse_service_name(
        std::env::var("OTEL_SERVICE_NAME").ok().as_deref(),
        std::env::var("OTEL_RESOURCE_ATTRIBUTES").ok().as_deref(),
    )
}

fn parse_service_name(service_name: Option<&str>, resource_attributes: Option<&str>) -> String {
    if let Some(n) = service_name.map(str::trim).filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    for kv in resource_attributes.unwrap_or("").split(',') {
        if let Some((k, v)) = kv.split_once('=') {
            if k.trim() == "service.name" && !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    // What the ADOT Java agent reports when no name is configured.
    "unknown_service:java".to_string()
}

/// Start the Application Signals metric pipeline when `OTEL_AWS_APPLICATION_SIGNALS_ENABLED`
/// is true.
pub fn init() {
    if !env_flag("OTEL_AWS_APPLICATION_SIGNALS_ENABLED") || env_flag("OTEL_SDK_DISABLED") {
        return;
    }
    let endpoint = std::env::var("OTEL_AWS_APPLICATION_SIGNALS_EXPORTER_ENDPOINT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
    let exporter = match MetricExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(endpoint.trim())
        .with_temporality(Temporality::Delta)
        .build()
    {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("failed to build the Application Signals exporter: {e}");
            return;
        }
    };
    let interval = std::env::var("OTEL_METRIC_EXPORT_INTERVAL")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0)
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(60));
    let reader = PeriodicReader::builder(exporter)
        .with_interval(interval)
        .build();
    let view = |i: &Instrument| {
        if i.scope().name() == SCOPE {
            Stream::builder()
                .with_aggregation(Aggregation::Base2ExponentialHistogram {
                    max_size: 160,
                    max_scale: 20,
                    record_min_max: true,
                })
                .build()
                .ok()
        } else {
            None
        }
    };
    let provider = SdkMeterProvider::builder()
        .with_reader(reader)
        .with_view(view)
        .with_resource(telemetry_resource())
        .build();
    let meter = provider.meter(SCOPE);
    let signals = Signals {
        latency: meter
            .f64_histogram("Latency")
            .with_unit("Milliseconds")
            .build(),
        error: meter.f64_histogram("Error").build(),
        fault: meter.f64_histogram("Fault").build(),
        provider,
    };
    if SIGNALS.set(signals).is_ok() {
        tracing::info!("exporting Application Signals metrics to {endpoint}");
    }
}

/// Flush and stop the metric pipeline.
pub fn shutdown() {
    if let Some(s) = SIGNALS.get() {
        if let Err(e) = s.provider.shutdown() {
            tracing::warn!("Application Signals shutdown: {e}");
        }
    }
}

pub fn enabled() -> bool {
    SIGNALS.get().is_some()
}

/// `aws.local.*` attributes for a span of the current request.
pub fn local_attributes(operation: &str, kind: &'static str) -> Vec<KeyValue> {
    vec![
        KeyValue::new("aws.local.service", service_name_cached()),
        KeyValue::new("aws.local.operation", operation.to_string()),
        KeyValue::new("aws.span.kind", kind),
    ]
}

fn service_name_cached() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(service_name).clone()
}

pub fn current_operation() -> Option<String> {
    LOCAL_OPERATION.try_with(Clone::clone).ok()
}

/// Attributes for a CLIENT span of the current request (empty outside a request).
pub fn client_span_attributes(remote: &Remote) -> Vec<KeyValue> {
    let Some(op) = current_operation() else {
        return Vec::new();
    };
    let mut out = local_attributes(&op, "CLIENT");
    out.extend(remote.span_attributes());
    out
}

fn record(attrs: &[KeyValue], latency_ms: f64, outcome: Outcome) {
    let Some(s) = SIGNALS.get() else { return };
    s.latency.record(latency_ms, attrs);
    s.error
        .record(if outcome == Outcome::Error { 1.0 } else { 0.0 }, attrs);
    s.fault
        .record(if outcome == Outcome::Fault { 1.0 } else { 0.0 }, attrs);
}

/// One LOCAL_ROOT sample for the request's route.
pub fn record_root(operation: &str, latency: Duration, outcome: Outcome) {
    if SIGNALS.get().is_none() {
        return;
    }
    let attrs = local_attributes(operation, "LOCAL_ROOT");
    record(&attrs, latency.as_secs_f64() * 1000.0, outcome);
}

/// One CLIENT sample for a dependency call made while serving the current request.
pub fn record_client(remote: &Remote, latency: Duration, outcome: Outcome) {
    if SIGNALS.get().is_none() {
        return;
    }
    let Some(op) = current_operation() else {
        return;
    };
    let mut attrs = local_attributes(&op, "CLIENT");
    attrs.extend(remote.span_attributes());
    record(&attrs, latency.as_secs_f64() * 1000.0, outcome);
}

/// Run one dependency call as a CLIENT span (child of the current context) plus
/// Application Signals samples. `classify` maps the error to the HTTP-like outcome.
pub async fn observe<T, E, F>(
    name: &'static str,
    remote: &Remote,
    extra: Vec<KeyValue>,
    fut: F,
    classify: impl Fn(&E) -> Outcome,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    use opentelemetry::trace::{
        FutureExt as _, SpanKind, Status, TraceContextExt as _, Tracer as _,
    };
    let tracer = crate::telemetry::tracer();
    let mut attrs = client_span_attributes(remote);
    attrs.extend(extra);
    let span = tracer
        .span_builder(name)
        .with_kind(SpanKind::Client)
        .with_attributes(attrs)
        .start(&tracer);
    let cx = opentelemetry::Context::current_with_span(span);
    let start = std::time::Instant::now();
    let result = fut.with_context(cx.clone()).await;
    let outcome = match &result {
        Ok(_) => Outcome::Ok,
        Err(e) => {
            let span = cx.span();
            span.set_status(Status::error(e.to_string()));
            classify(e)
        }
    };
    record_client(remote, start.elapsed(), outcome);
    cx.span().end();
    result
}

/// The `aws.remote.*` description of an SSM `GetParameter` call. The ADOT Java agent names
/// the service after the v1 SDK's client (`AWSSimpleSystemsManagement`) and adds no
/// resource attributes for it.
pub fn ssm_get_parameter_remote() -> Remote {
    Remote::new("AWS::AWSSimpleSystemsManagement", "GetParameter")
}

/// The `aws.remote.*` description of a DynamoDB `Scan` of `table`, made with `access_key`.
pub fn dynamodb_scan_remote(table: &str, access_key: Option<&str>) -> Remote {
    let mut r = Remote::new("AWS::DynamoDB", "Scan")
        .with("aws.remote.resource.type", "AWS::DynamoDB::Table")
        .with("aws.remote.resource.identifier", table)
        .with("aws.remote.resource.cfn.primary.identifier", table);
    if let Some(key) = access_key.filter(|k| !k.is_empty()) {
        r = r.with("aws.remote.resource.account.access_key", key);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes() {
        assert_eq!(Outcome::from_status(200), Outcome::Ok);
        assert_eq!(Outcome::from_status(404), Outcome::Error);
        assert_eq!(Outcome::from_status(503), Outcome::Fault);
    }

    #[test]
    fn dynamodb_remote_attributes() {
        let r = dynamodb_scan_remote("Pets", Some("AKIA"));
        let keys: Vec<&str> = r.attributes.iter().map(|kv| kv.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "aws.remote.resource.type",
                "aws.remote.resource.identifier",
                "aws.remote.resource.cfn.primary.identifier",
                "aws.remote.resource.account.access_key"
            ]
        );
        assert_eq!(dynamodb_scan_remote("Pets", None).attributes.len(), 3);
    }

    #[test]
    fn ssm_remote_matches_java_sdk_name() {
        let r = ssm_get_parameter_remote();
        assert_eq!(r.service, "AWS::AWSSimpleSystemsManagement");
        assert_eq!(r.operation, "GetParameter");
        assert!(r.attributes.is_empty());
    }

    #[test]
    fn service_name_resolution() {
        assert_eq!(
            parse_service_name(None, Some("a=b, service.name = svc ,c=d")),
            "svc"
        );
        assert_eq!(
            parse_service_name(Some("own"), Some("service.name=svc")),
            "own"
        );
        assert_eq!(parse_service_name(Some(" "), None), "unknown_service:java");
    }
}
