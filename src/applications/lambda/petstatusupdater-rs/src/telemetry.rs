//! OpenTelemetry traces over OTLP.
//!
//! In production the original runs with the ADOT Node.js layer, which exports a SERVER span per
//! invocation (child of the X-Ray trace header Lambda passes in) and a CLIENT span per AWS SDK
//! call. This module does the same when `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` or
//! `OTEL_EXPORTER_OTLP_ENDPOINT` is set; otherwise no exporter is built and every span is a
//! no-op. Endpoint, protocol, headers and timeouts come from the standard `OTEL_EXPORTER_OTLP_*`
//! variables; `service.name` from `OTEL_SERVICE_NAME` (plus `OTEL_RESOURCE_ATTRIBUTES`).

use std::time::{SystemTime, UNIX_EPOCH};

use opentelemetry::trace::{SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState};
use opentelemetry::{global, Context, KeyValue};
use opentelemetry_sdk::trace::{IdGenerator, SdkTracerProvider};
use opentelemetry_sdk::Resource;

/// Instrumentation scope name for the spans this function creates.
pub const SCOPE: &str = "petstatusupdater-rs";

/// True when an OTLP traces endpoint is configured.
pub fn export_enabled(get: impl Fn(&str) -> Option<String>) -> bool {
    [
        "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
        "OTEL_EXPORTER_OTLP_ENDPOINT",
    ]
    .iter()
    .any(|k| get(k).is_some_and(|v| !v.trim().is_empty()))
}

/// Holds the tracer provider so each invocation can flush before Lambda freezes the process.
pub struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

impl Telemetry {
    /// Builds the OTLP exporter if an endpoint is configured and installs the global tracer
    /// provider. Without one, the global provider stays the no-op default.
    pub fn init() -> Self {
        if !export_enabled(|k| std::env::var(k).ok()) {
            return Self { provider: None };
        }
        let exporter = match opentelemetry_otlp::SpanExporter::builder().build() {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!("OTLP trace exporter not built, running without export: {err}");
                return Self { provider: None };
            }
        };
        let provider = SdkTracerProvider::builder()
            .with_resource(resource())
            .with_id_generator(XrayIdGenerator)
            .with_batch_exporter(exporter)
            .build();
        global::set_tracer_provider(provider.clone());
        Self {
            provider: Some(provider),
        }
    }

    /// Exports the spans of the invocation that just ended. Lambda may freeze the process as
    /// soon as the response is sent, so this runs before the handler returns.
    pub async fn flush(&self) {
        if let Some(provider) = self.provider.clone() {
            let res = tokio::task::spawn_blocking(move || provider.force_flush()).await;
            match res {
                Ok(Ok(())) => {}
                Ok(Err(err)) => tracing::warn!("trace export failed: {err}"),
                Err(err) => tracing::warn!("trace flush task failed: {err}"),
            }
        }
    }

    pub fn shutdown(&self) {
        if let Some(provider) = &self.provider {
            let _ = provider.shutdown();
        }
    }
}

/// The resource: the SDK's defaults (`OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, telemetry
/// SDK) plus the cloud and FaaS attributes the ADOT Lambda layer reports.
fn resource() -> Resource {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut attrs = vec![
        KeyValue::new("cloud.provider", "aws"),
        KeyValue::new("cloud.platform", "aws_lambda"),
    ];
    if let Some(region) = env("AWS_REGION") {
        attrs.push(KeyValue::new("cloud.region", region));
    }
    if let Some(name) = env("AWS_LAMBDA_FUNCTION_NAME") {
        attrs.push(KeyValue::new("faas.name", name));
    }
    if let Some(version) = env("AWS_LAMBDA_FUNCTION_VERSION") {
        attrs.push(KeyValue::new("faas.version", version));
    }
    if let Some(stream) = env("AWS_LAMBDA_LOG_STREAM_NAME") {
        attrs.push(KeyValue::new("faas.instance", stream));
    }
    if let Some(mem) = env("AWS_LAMBDA_FUNCTION_MEMORY_SIZE").and_then(|m| m.parse::<i64>().ok()) {
        attrs.push(KeyValue::new("faas.max_memory", mem * 1024 * 1024));
    }
    if let Some(group) = env("AWS_LAMBDA_LOG_GROUP_NAME") {
        attrs.push(KeyValue::new("aws.log.group.names", group));
    }
    Resource::builder().with_attributes(attrs).build()
}

/// Trace ids X-Ray accepts: the first 32 bits are the epoch seconds (as ADOT's
/// `AWSXRayIdGenerator`), the rest random.
#[derive(Debug, Default)]
pub struct XrayIdGenerator;

impl IdGenerator for XrayIdGenerator {
    fn new_trace_id(&self) -> TraceId {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let random = uuid::Uuid::new_v4().as_u128();
        TraceId::from((u128::from(secs as u32) << 96) | (random & ((1u128 << 96) - 1)))
    }

    fn new_span_id(&self) -> SpanId {
        loop {
            let id = uuid::Uuid::new_v4().as_u64_pair().0;
            if id != 0 {
                return SpanId::from(id);
            }
        }
    }
}

/// Parent context from Lambda's X-Ray trace header
/// (`Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1`), as the ADOT
/// layer's X-Ray Lambda propagator does. Returns an empty context when absent or malformed.
pub fn parent_from_xray(header: Option<&str>) -> Context {
    match header.and_then(parse_xray_header) {
        Some(sc) => Context::new().with_remote_span_context(sc),
        None => Context::new(),
    }
}

pub fn parse_xray_header(header: &str) -> Option<SpanContext> {
    let mut trace_id = None;
    let mut parent = None;
    let mut sampled = false;
    for part in header.split(';') {
        let (k, v) = part.trim().split_once('=')?;
        match k {
            "Root" => {
                let mut it = v.split('-');
                let (version, epoch, rest) = (it.next()?, it.next()?, it.next()?);
                if version != "1" || it.next().is_some() || epoch.len() != 8 || rest.len() != 24 {
                    return None;
                }
                trace_id = Some(TraceId::from_hex(&format!("{epoch}{rest}")).ok()?);
            }
            "Parent" => {
                if v.len() != 16 {
                    return None;
                }
                parent = Some(SpanId::from_hex(v).ok()?);
            }
            "Sampled" => sampled = v == "1",
            _ => {}
        }
    }
    let (trace_id, parent) = (trace_id?, parent?);
    if trace_id == TraceId::INVALID || parent == SpanId::INVALID {
        return None;
    }
    let flags = if sampled {
        TraceFlags::SAMPLED
    } else {
        TraceFlags::default()
    };
    Some(SpanContext::new(
        trace_id,
        parent,
        flags,
        true,
        TraceState::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_needs_an_endpoint() {
        assert!(!export_enabled(|_| None));
        assert!(!export_enabled(|_| Some(" ".into())));
        assert!(export_enabled(
            |k| (k == "OTEL_EXPORTER_OTLP_ENDPOINT").then(|| "http://c:4318".into())
        ));
        assert!(export_enabled(|k| {
            (k == "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT").then(|| "http://c:4318/v1/traces".into())
        }));
    }

    #[test]
    fn parses_lambda_xray_header() {
        let sc = parse_xray_header(
            "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1;Lineage=a:1",
        )
        .unwrap();
        assert_eq!(
            sc.trace_id().to_string(),
            "5759e988bd862e3fe1be46a994272793"
        );
        assert_eq!(sc.span_id().to_string(), "53995c3f42cd8ad8");
        assert!(sc.is_sampled());
        assert!(sc.is_remote());

        let unsampled = parse_xray_header(
            "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=0",
        )
        .unwrap();
        assert!(!unsampled.is_sampled());
    }

    #[test]
    fn rejects_malformed_xray_headers() {
        for h in [
            "",
            "Root=1-5759e988-bd862e3fe1be46a994272793",
            "Parent=53995c3f42cd8ad8;Sampled=1",
            "Root=2-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8",
            "Root=1-5759e988-zz862e3fe1be46a994272793;Parent=53995c3f42cd8ad8",
            "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=0000000000000000",
        ] {
            assert!(parse_xray_header(h).is_none(), "{h}");
        }
        assert!(!parent_from_xray(None).has_active_span());
    }

    #[test]
    fn trace_ids_start_with_the_epoch() {
        let id = XrayIdGenerator.new_trace_id().to_string();
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let epoch = u64::from_str_radix(&id[..8], 16).unwrap();
        assert!(secs.abs_diff(epoch) < 5);
        assert_ne!(XrayIdGenerator.new_span_id(), SpanId::INVALID);
    }
}
