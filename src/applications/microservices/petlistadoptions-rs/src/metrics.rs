//! The original's Prometheus metrics (prometheus_client defaults: same names, labels,
//! histogram buckets, and the `_created` gauges the Python client exposes).

use std::time::Duration;

use prometheus::{
    CounterVec, Encoder, GaugeVec, HistogramOpts, HistogramVec, Opts, Registry, TextEncoder,
};

/// `prometheus_client.CONTENT_TYPE_LATEST`
pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// `prometheus_client.Histogram.DEFAULT_BUCKETS` (+Inf is implicit).
pub const PY_DEFAULT_BUCKETS: [f64; 14] = [
    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
];

pub struct Metrics {
    registry: Registry,
    requests: CounterVec,
    requests_created: GaugeVec,
    latency: HistogramVec,
    latency_created: GaugeVec,
}

impl Metrics {
    pub fn new() -> prometheus::Result<Self> {
        let labels = &["endpoint", "error"];
        let requests = CounterVec::new(
            Opts::new(
                "petlistadoptions_requests_total",
                "Number of requests received",
            ),
            labels,
        )?;
        let requests_created = GaugeVec::new(
            Opts::new(
                "petlistadoptions_requests_created",
                "Number of requests received",
            ),
            labels,
        )?;
        let latency = HistogramVec::new(
            HistogramOpts::new(
                "petlistadoptions_requests_latency_seconds",
                "Request durations in seconds",
            )
            .buckets(PY_DEFAULT_BUCKETS.to_vec()),
            labels,
        )?;
        let latency_created = GaugeVec::new(
            Opts::new(
                "petlistadoptions_requests_latency_seconds_created",
                "Request durations in seconds",
            ),
            labels,
        )?;
        let registry = Registry::new();
        registry.register(Box::new(requests.clone()))?;
        registry.register(Box::new(requests_created.clone()))?;
        registry.register(Box::new(latency.clone()))?;
        registry.register(Box::new(latency_created.clone()))?;
        Ok(Self {
            registry,
            requests,
            requests_created,
            latency,
            latency_created,
        })
    }

    /// Count one call and observe its duration, like the original's
    /// `REQUEST_COUNT.labels(...).inc()` + `REQUEST_LATENCY.labels(...).observe(...)`.
    pub fn record(&self, endpoint: &str, error: bool, duration: Duration) {
        let labels = [endpoint, if error { "true" } else { "false" }];
        let now = crate::config::unix_now();
        for created in [&self.requests_created, &self.latency_created] {
            let g = created.with_label_values(&labels);
            if g.get() == 0.0 {
                g.set(now);
            }
        }
        self.requests.with_label_values(&labels).inc();
        self.latency
            .with_label_values(&labels)
            .observe(duration.as_secs_f64());
    }

    pub fn render(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        if let Err(e) = TextEncoder::new().encode(&self.registry.gather(), &mut buf) {
            tracing::error!("failed to encode metrics: {e}");
        }
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_counter_and_histogram_with_labels() {
        let m = Metrics::new().unwrap();
        m.record("adoptionlist", false, Duration::from_millis(80));
        m.record("adoptionlist", false, Duration::from_millis(3));
        m.record("health_check", true, Duration::from_millis(1));
        let text = String::from_utf8(m.render()).unwrap();
        assert!(text.contains("# TYPE petlistadoptions_requests_total counter"));
        assert!(text.contains("# TYPE petlistadoptions_requests_latency_seconds histogram"));
        assert!(text.contains(
            "petlistadoptions_requests_total{endpoint=\"adoptionlist\",error=\"false\"} 2"
        ));
        assert!(text.contains(
            "petlistadoptions_requests_total{endpoint=\"health_check\",error=\"true\"} 1"
        ));
        assert!(text.contains(
            "petlistadoptions_requests_latency_seconds_bucket{endpoint=\"adoptionlist\",error=\"false\",le=\"0.075\"} 1"
        ));
        assert!(text.contains(
            "petlistadoptions_requests_latency_seconds_count{endpoint=\"adoptionlist\",error=\"false\"} 2"
        ));
        assert!(text.contains("# TYPE petlistadoptions_requests_created gauge"));
    }
}
