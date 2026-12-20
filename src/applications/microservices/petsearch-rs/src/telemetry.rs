//! OpenTelemetry tracing. The original is auto-instrumented by the ADOT Java agent; this exports
//! the equivalent spans (a SERVER span per request, the original's INTERNAL spans, and CLIENT
//! spans for DynamoDB and SSM) over OTLP when `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` or
//! `OTEL_EXPORTER_OTLP_ENDPOINT` is set. Transport (`grpc` or `http/protobuf`), sampler,
//! and resource (`OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`) come from the standard
//! environment variables. `OTEL_PROPAGATORS` supports `tracecontext`, `baggage`, `xray`
//! and `none`.

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use opentelemetry::propagation::text_map_propagator::FieldIter;
use opentelemetry::propagation::{
    Extractor, Injector, TextMapCompositePropagator, TextMapPropagator,
};
use opentelemetry::trace::{SpanContext, SpanId, TraceContextExt, TraceFlags, TraceId, TraceState};
use opentelemetry::{global, Context};
use opentelemetry_sdk::propagation::{BaggagePropagator, TraceContextPropagator};
use opentelemetry_sdk::trace::SdkTracerProvider;

/// The original asks for `otel.getTracer("petsearch")`.
pub const TRACER_NAME: &str = "petsearch";

pub struct HeaderExtractor<'a>(pub &'a HeaderMap);

impl Extractor for HeaderExtractor<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(|v| v.to_str().ok())
    }
    fn keys(&self) -> Vec<&str> {
        self.0.keys().map(HeaderName::as_str).collect()
    }
}

/// Used to test the X-Ray propagator (the service makes no outgoing HTTP calls).
#[cfg_attr(not(test), allow(dead_code))]
pub struct HeaderInjector<'a>(pub &'a mut HeaderMap);

impl Injector for HeaderInjector<'_> {
    fn set(&mut self, key: &str, value: String) {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(key.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            self.0.insert(name, val);
        }
    }
}

const XRAY_HEADER: &str = "x-amzn-trace-id";

/// AWS X-Ray propagation (`X-Amzn-Trace-Id`), as `OTEL_PROPAGATORS=xray` selects in ADOT.
#[derive(Debug)]
pub struct XrayPropagator {
    fields: [String; 1],
}

impl Default for XrayPropagator {
    fn default() -> Self {
        Self {
            fields: [XRAY_HEADER.to_string()],
        }
    }
}

/// Parse an `X-Amzn-Trace-Id` value into a remote span context.
pub fn parse_xray_header(value: &str) -> Option<SpanContext> {
    let (mut trace_id, mut parent, mut sampled) = (None, None, TraceFlags::default());
    for part in value.split(';') {
        let (k, v) = part.trim().split_once('=')?;
        match k.trim() {
            "Root" => {
                let mut it = v.trim().split('-');
                let (version, epoch, rest) = (it.next()?, it.next()?, it.next()?);
                if version != "1" || epoch.len() != 8 || rest.len() != 24 || it.next().is_some() {
                    return None;
                }
                trace_id = Some(TraceId::from_hex(&format!("{epoch}{rest}")).ok()?);
            }
            "Parent" => {
                let v = v.trim();
                if v.len() != 16 {
                    return None;
                }
                parent = Some(SpanId::from_hex(v).ok()?);
            }
            "Sampled" => {
                sampled = match v.trim() {
                    "1" | "d" => TraceFlags::SAMPLED,
                    "0" | "?" => TraceFlags::default(),
                    _ => return None,
                }
            }
            _ => {}
        }
    }
    let cx = SpanContext::new(trace_id?, parent?, sampled, true, TraceState::default());
    cx.is_valid().then_some(cx)
}

pub fn format_xray_header(cx: &SpanContext) -> String {
    let trace = format!("{:032x}", cx.trace_id());
    format!(
        "Root=1-{}-{};Parent={:016x};Sampled={}",
        &trace[..8],
        &trace[8..],
        cx.span_id(),
        if cx.is_sampled() { "1" } else { "0" }
    )
}

impl TextMapPropagator for XrayPropagator {
    fn inject_context(&self, cx: &Context, injector: &mut dyn Injector) {
        let span = cx.span();
        let sc = span.span_context();
        if sc.is_valid() {
            injector.set(XRAY_HEADER, format_xray_header(sc));
        }
    }

    fn extract_with_context(&self, cx: &Context, extractor: &dyn Extractor) -> Context {
        match extractor.get(XRAY_HEADER).and_then(parse_xray_header) {
            Some(sc) => cx.with_remote_span_context(sc),
            None => cx.clone(),
        }
    }

    fn fields(&self) -> FieldIter<'_> {
        FieldIter::new(&self.fields)
    }
}

fn propagators_from(spec: &str) -> Vec<Box<dyn TextMapPropagator + Send + Sync>> {
    let mut out: Vec<Box<dyn TextMapPropagator + Send + Sync>> = Vec::new();
    for name in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match name {
            "tracecontext" => out.push(Box::new(TraceContextPropagator::new())),
            "baggage" => out.push(Box::new(BaggagePropagator::new())),
            "xray" => out.push(Box::new(XrayPropagator::default())),
            "none" => return Vec::new(),
            other => tracing::warn!("unsupported propagator in OTEL_PROPAGATORS: {other}"),
        }
    }
    out
}

fn env_set(name: &str) -> bool {
    std::env::var(name)
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

/// Keeps the tracer provider alive; flushes spans on drop.
pub struct Telemetry {
    provider: Option<SdkTracerProvider>,
}

impl Telemetry {
    pub fn init() -> Self {
        let spec = std::env::var("OTEL_PROPAGATORS")
            .unwrap_or_else(|_| "baggage,xray,tracecontext".into()); // ADOT Java default
        global::set_text_map_propagator(TextMapCompositePropagator::new(propagators_from(&spec)));

        crate::appsignals::init();
        crate::metrics::init();

        let enabled =
            env_set("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT") || env_set("OTEL_EXPORTER_OTLP_ENDPOINT");
        let disabled = std::env::var("OTEL_SDK_DISABLED")
            .map(|v| v.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if !enabled || disabled {
            tracing::info!("OTLP endpoint not set; traces are not exported");
            return Self { provider: None };
        }
        let protocol = std::env::var("OTEL_EXPORTER_OTLP_TRACES_PROTOCOL")
            .or_else(|_| std::env::var("OTEL_EXPORTER_OTLP_PROTOCOL"))
            .unwrap_or_else(|_| "http/protobuf".into());
        let built = match protocol.trim() {
            "grpc" => opentelemetry_otlp::SpanExporter::builder()
                .with_tonic()
                .build(),
            "http/protobuf" => opentelemetry_otlp::SpanExporter::builder()
                .with_http()
                .build(),
            other => {
                tracing::error!("unsupported OTLP protocol {other:?}; traces are not exported");
                return Self { provider: None };
            }
        };
        match built {
            Ok(exporter) => {
                let provider = SdkTracerProvider::builder()
                    .with_batch_exporter(exporter)
                    .with_resource(crate::appsignals::telemetry_resource())
                    .build();
                global::set_tracer_provider(provider.clone());
                tracing::info!("exporting traces over OTLP");
                Self {
                    provider: Some(provider),
                }
            }
            Err(e) => {
                tracing::error!("failed to build the OTLP span exporter: {e}");
                Self { provider: None }
            }
        }
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        crate::appsignals::shutdown();
        crate::metrics::shutdown();
        if let Some(p) = self.provider.take() {
            if let Err(e) = p.shutdown() {
                tracing::warn!("tracer provider shutdown: {e}");
            }
        }
    }
}

pub fn tracer() -> global::BoxedTracer {
    global::tracer(TRACER_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xray_header_roundtrip() {
        let h = "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";
        let sc = parse_xray_header(h).unwrap();
        assert_eq!(
            format!("{:032x}", sc.trace_id()),
            "5759e988bd862e3fe1be46a994272793"
        );
        assert!(sc.is_sampled() && sc.is_remote());
        assert_eq!(format_xray_header(&sc), h);
    }

    #[test]
    fn xray_header_rejects_malformed() {
        assert!(parse_xray_header("Root=1-5759e988-bd86;Parent=53995c3f42cd8ad8").is_none());
        assert!(parse_xray_header("Root=1-5759e988-bd862e3fe1be46a994272793").is_none());
        assert!(parse_xray_header("garbage").is_none());
        let sc = parse_xray_header(
            "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=0;Lineage=a:1",
        )
        .unwrap();
        assert!(!sc.is_sampled());
    }

    #[test]
    fn xray_propagator_extract_and_inject() {
        let p = XrayPropagator::default();
        let mut headers = HeaderMap::new();
        headers.insert(
            XRAY_HEADER,
            HeaderValue::from_static(
                "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1",
            ),
        );
        let cx = p.extract_with_context(&Context::new(), &HeaderExtractor(&headers));
        assert!(cx.span().span_context().is_valid());
        let mut out = HeaderMap::new();
        p.inject_context(&cx, &mut HeaderInjector(&mut out));
        assert_eq!(out.get(XRAY_HEADER), headers.get(XRAY_HEADER));
    }

    #[test]
    fn propagator_spec() {
        assert_eq!(propagators_from("tracecontext,baggage").len(), 2);
        assert_eq!(propagators_from("xray").len(), 1);
        assert_eq!(propagators_from("xray,none").len(), 0);
        assert_eq!(propagators_from("b3").len(), 0);
    }
}
