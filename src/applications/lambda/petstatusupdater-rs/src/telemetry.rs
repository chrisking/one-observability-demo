//! OpenTelemetry traces, exported the way the ADOT Lambda layer exports them.
//!
//! The original runs with the ADOT Node layer, which sends the spans of each invocation to the
//! X-Ray daemon address (`AWS_XRAY_DAEMON_ADDRESS`, default `127.0.0.1:2000`) as one UDP
//! datagram: `{"format":"json","version":1}`, a newline, `T1S` (sampled) or `T1U` (unsampled),
//! then the base64 of a protobuf OTLP `ExportTraceServiceRequest`. Spans are buffered during the
//! invocation and sent by [`Telemetry::flush`] before the handler returns. `service.name` comes
//! from `OTEL_SERVICE_NAME` (falling back to the function name) plus `OTEL_RESOURCE_ATTRIBUTES`.

use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use opentelemetry::trace::{SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState};
use opentelemetry::{global, Context, KeyValue};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::transform::common::tonic::ResourceAttributesWithSchema;
use opentelemetry_proto::transform::trace::tonic::group_spans_by_resource_and_scope;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{IdGenerator, Sampler, SdkTracerProvider, SpanData, SpanProcessor};
use opentelemetry_sdk::Resource;
use prost::Message;

/// Instrumentation scope name for the spans this function creates.
pub const SCOPE: &str = "petstatusupdater-rs";

/// Where the X-Ray daemon listens when `AWS_XRAY_DAEMON_ADDRESS` is not set.
const DEFAULT_DAEMON_ADDRESS: &str = "127.0.0.1:2000";

/// Collects ended spans until the invocation sends them.
#[derive(Debug, Clone, Default)]
struct BufferProcessor {
    spans: Arc<Mutex<Vec<SpanData>>>,
}

impl SpanProcessor for BufferProcessor {
    fn on_start(&self, _span: &mut opentelemetry_sdk::trace::Span, _cx: &Context) {}

    fn on_end(&self, span: SpanData) {
        if let Ok(mut spans) = self.spans.lock() {
            spans.push(span);
        }
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _timeout: std::time::Duration) -> OTelSdkResult {
        Ok(())
    }
}

/// Holds the tracer provider and the buffer of spans waiting to be sent.
pub struct Telemetry {
    provider: SdkTracerProvider,
    buffer: Arc<Mutex<Vec<SpanData>>>,
    resource: ResourceAttributesWithSchema,
    socket: Option<UdpSocket>,
    address: String,
}

impl Telemetry {
    /// Installs the global tracer provider with the buffering processor.
    pub fn init() -> Self {
        let processor = BufferProcessor::default();
        let buffer = processor.spans.clone();
        let resource = resource();
        let attrs = ResourceAttributesWithSchema::from(&resource);
        let provider = SdkTracerProvider::builder()
            .with_resource(resource)
            .with_id_generator(XrayIdGenerator)
            // Every invocation is recorded; the datagram prefix carries the sampled flag.
            .with_sampler(Sampler::AlwaysOn)
            .with_span_processor(processor)
            .build();
        global::set_tracer_provider(provider.clone());
        let socket = match UdpSocket::bind("0.0.0.0:0") {
            Ok(s) => Some(s),
            Err(err) => {
                tracing::warn!("cannot open UDP socket, running without export: {err}");
                None
            }
        };
        let address = std::env::var("AWS_XRAY_DAEMON_ADDRESS")
            .ok()
            .filter(|a| !a.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_DAEMON_ADDRESS.to_string());
        Self {
            provider,
            buffer,
            resource: attrs,
            socket,
            address,
        }
    }

    /// Sends the spans of the invocation that just ended as one datagram. Lambda may freeze the
    /// process as soon as the response is sent, so this runs before the handler returns.
    pub fn flush(&self, sampled: bool) {
        let spans = match self.buffer.lock() {
            Ok(mut b) => std::mem::take(&mut *b),
            Err(_) => return,
        };
        if spans.is_empty() {
            return;
        }
        let Some(socket) = &self.socket else { return };
        let request = ExportTraceServiceRequest {
            resource_spans: group_spans_by_resource_and_scope(spans, &self.resource),
        };
        let datagram = encode_datagram(&request, sampled);
        if let Err(err) = socket.send_to(&datagram, &self.address) {
            tracing::warn!("trace export to {} failed: {err}", self.address);
        }
    }

    pub fn shutdown(&self) {
        let _ = self.provider.shutdown();
    }
}

/// `{"format":"json","version":1}\n` + `T1S`/`T1U` + base64(protobuf request).
fn encode_datagram(request: &ExportTraceServiceRequest, sampled: bool) -> Vec<u8> {
    let prefix = if sampled { "T1S" } else { "T1U" };
    let body = base64::engine::general_purpose::STANDARD.encode(request.encode_to_vec());
    format!("{{\"format\":\"json\",\"version\":1}}\n{prefix}{body}").into_bytes()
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
    let mut builder = Resource::builder();
    if env("OTEL_SERVICE_NAME").is_none() {
        if let Some(name) = env("AWS_LAMBDA_FUNCTION_NAME") {
            builder = builder.with_service_name(name);
        }
    }
    builder.with_attributes(attrs).build()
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
    fn datagram_has_the_layer_framing() {
        let req = ExportTraceServiceRequest {
            resource_spans: vec![],
        };
        let sampled = String::from_utf8(encode_datagram(&req, true)).unwrap();
        assert_eq!(sampled, "{\"format\":\"json\",\"version\":1}\nT1S");
        let unsampled = String::from_utf8(encode_datagram(&req, false)).unwrap();
        assert!(unsampled.contains("\nT1U"));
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
