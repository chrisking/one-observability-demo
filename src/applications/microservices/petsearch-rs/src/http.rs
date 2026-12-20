//! HTTP with Spring Boot 2.7's observable behavior for the original's two routes:
//! - `GET /api/search` and `GET /health/status`, each also with one trailing slash; paths
//!   are case-sensitive and matched after percent-decoding;
//! - HEAD is answered like GET, without a body; OPTIONS with `Allow: GET,HEAD,OPTIONS`;
//! - another method on a route: 405, `Allow: GET`, Spring's error body;
//! - anything else: 404 with Spring's error body `{timestamp, status, error, path}`;
//! - a failed search: 500 with Spring's error body.

use std::sync::Arc;
use std::time::Instant;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::Response;
use axum::Router;
use opentelemetry::trace::{FutureExt as _, SpanKind, Status, TraceContextExt as _, Tracer as _};
use opentelemetry::{global, KeyValue};
use serde_json::json;

use crate::appsignals::{self, Outcome};
use crate::query::{percent_decode, SearchParams};
use crate::search::{Backend, SearchResult, SearchService};
use crate::telemetry::{tracer, HeaderExtractor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Search,
    Health,
}

impl Route {
    pub fn pattern(self) -> &'static str {
        match self {
            Route::Search => "/api/search",
            Route::Health => "/health/status",
        }
    }

    /// The route of a decoded path; one trailing slash is accepted.
    pub fn match_path(path: &str) -> Option<Route> {
        let path = path.strip_suffix('/').unwrap_or(path);
        [Route::Search, Route::Health]
            .into_iter()
            .find(|r| r.pattern() == path)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch {
    Handle(Route),
    Options(Route),
    MethodNotAllowed(Route),
    NotFound,
    BadRequest,
}

/// Whether the request path is one Tomcat rejects before routing: an encoded slash, backslash or
/// NUL anywhere in it, or dot segments (also percent-encoded) that climb above the root.
/// The path is as received, not decoded.
pub fn is_malformed_target(raw_path: &str) -> bool {
    let lower = raw_path.to_ascii_lowercase();
    if ["%2f", "%5c", "%00"].iter().any(|e| lower.contains(e)) {
        return true;
    }
    let mut depth: i64 = 0;
    for seg in lower.split('/').filter(|s| !s.is_empty()) {
        match seg.replace("%2e", ".").as_str() {
            "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => depth += 1,
        }
    }
    false
}

pub fn dispatch(method: &Method, decoded_path: &str) -> Dispatch {
    match Route::match_path(decoded_path) {
        None => Dispatch::NotFound,
        Some(r) if method == Method::GET || method == Method::HEAD => Dispatch::Handle(r),
        Some(r) if method == Method::OPTIONS => Dispatch::Options(r),
        Some(r) => Dispatch::MethodNotAllowed(r),
    }
}

/// Spring's error timestamp: milliseconds and `+00:00`.
pub fn spring_timestamp(now: chrono::DateTime<chrono::Utc>) -> String {
    now.format("%Y-%m-%dT%H:%M:%S%.3f+00:00").to_string()
}

/// Jackson's ISO `LocalDateTime`: seconds always, then the fraction without trailing zeros.
pub fn local_date_time(now: chrono::NaiveDateTime) -> String {
    use chrono::Timelike as _;
    let mut out = now.format("%Y-%m-%dT%H:%M:%S").to_string();
    let nanos = now.nanosecond() % 1_000_000_000;
    if nanos != 0 {
        let frac = format!("{nanos:09}");
        out.push('.');
        out.push_str(frac.trim_end_matches('0'));
    }
    out
}

fn json_response(status: StatusCode, body: Vec<u8>) -> Response {
    let mut res = Response::new(Body::from(body));
    *res.status_mut() = status;
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    res
}

/// Spring Boot's default error body.
pub fn spring_error(status: StatusCode, path: &str) -> Response {
    let body = json!({
        "timestamp": spring_timestamp(chrono::Utc::now()),
        "status": status.as_u16(),
        "error": status.canonical_reason().unwrap_or(""),
        "path": path,
    });
    json_response(status, body.to_string().into_bytes())
}

/// The original's own `ErrorResponse` for an unknown pet type.
pub fn unknown_pet_type(message: &str) -> Response {
    let body = json!({
        "timestamp": local_date_time(chrono::Utc::now().naive_utc()),
        "status": 404,
        "error": message,
        "message": message,
        "path": "/api/search",
    });
    json_response(StatusCode::NOT_FOUND, body.to_string().into_bytes())
}

pub struct AppState<B: Backend> {
    pub search: SearchService<B>,
    pub port: u16,
}

/// Fixed route for the span name, `http.route` and the Application Signals operation. A request
/// matching no route is `/**`, as Spring reports under the ADOT Java agent (decided by Chris,
/// chrisking/claudefoundry#51, finding r-0003); it is never derived from the request path.
fn route_pattern(route: Option<Route>) -> &'static str {
    route.map_or("/**", Route::pattern)
}

pub fn router<B: Backend>(state: Arc<AppState<B>>) -> Router {
    Router::new().fallback(handle::<B>).with_state(state)
}

async fn handle<B: Backend>(State(state): State<Arc<AppState<B>>>, req: Request) -> Response {
    let (parts, _body) = req.into_parts();
    let method = parts.method.clone();
    let raw_path = parts.uri.path().to_string();
    let decision = if is_malformed_target(&raw_path) {
        Dispatch::BadRequest
    } else {
        dispatch(&method, &percent_decode(&raw_path, false))
    };
    let route = match decision {
        Dispatch::Handle(r) | Dispatch::Options(r) | Dispatch::MethodNotAllowed(r) => Some(r),
        Dispatch::NotFound | Dispatch::BadRequest => None,
    };
    let route_pattern = route_pattern(route);
    let operation = format!("{method} {route_pattern}");
    let span_name = operation.clone();

    let parent = global::get_text_map_propagator(|p| p.extract(&HeaderExtractor(&parts.headers)));
    let tracer = tracer();
    let mut attrs = vec![
        KeyValue::new("http.request.method", method.to_string()),
        KeyValue::new("url.scheme", "http"),
        KeyValue::new("url.path", raw_path.clone()),
        KeyValue::new("server.port", i64::from(state.port)),
        KeyValue::new("network.protocol.version", "1.1"),
    ];
    if let Some(q) = parts.uri.query() {
        attrs.push(KeyValue::new("url.query", q.to_string()));
    }
    attrs.push(KeyValue::new("http.route", route_pattern));
    if let Some(ua) = parts
        .headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
    {
        attrs.push(KeyValue::new("user_agent.original", ua.to_string()));
    }
    if appsignals::enabled() {
        attrs.extend(appsignals::local_attributes(&operation, "LOCAL_ROOT"));
    }
    let started = Instant::now();
    let span = tracer
        .span_builder(span_name)
        .with_kind(SpanKind::Server)
        .with_attributes(attrs)
        .start_with_context(&tracer, &parent);
    let cx = parent.with_span(span);

    let (response, failed) = appsignals::LOCAL_OPERATION
        .scope(
            operation.clone(),
            respond(&state, decision, &raw_path, parts.uri.query()).with_context(cx.clone()),
        )
        .await;

    let status = response.status().as_u16();
    let span = cx.span();
    span.set_attribute(KeyValue::new(
        "http.response.status_code",
        i64::from(status),
    ));
    if status >= 500 {
        span.set_status(Status::error(""));
    }
    appsignals::record_root(&operation, started.elapsed(), Outcome::from_status(status));

    // The original's ApplicationFilter (URL pattern `/api/search`) measures what it served;
    // an exception escapes it before it records anything.
    let (response, body_len) = finish(response, method == Method::HEAD).await;
    if raw_path == "/api/search" && !failed {
        crate::metrics::record_request(&raw_path, status, started.elapsed(), body_len);
    }
    span.end();
    response
}

/// Buffer the body (to know its size) and drop it for HEAD, keeping `Content-Length`.
async fn finish(response: Response, head: bool) -> (Response, u64) {
    let (mut parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_else(|_| Bytes::new());
    let len = bytes.len() as u64;
    if head {
        parts
            .headers
            .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
        (Response::from_parts(parts, Body::empty()), 0)
    } else {
        (Response::from_parts(parts, Body::from(bytes)), len)
    }
}

/// The response, and whether it is a 500 from a failed search.
async fn respond<B: Backend>(
    state: &AppState<B>,
    decision: Dispatch,
    raw_path: &str,
    query: Option<&str>,
) -> (Response, bool) {
    match decision {
        Dispatch::Handle(Route::Health) => {
            tracing::info!("Health check endpoint accessed - service is alive");
            let mut res = Response::new(Body::from("Alive"));
            res.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain;charset=UTF-8"),
            );
            (res, false)
        }
        Dispatch::Handle(Route::Search) => {
            let params = SearchParams::from_query(query);
            match state.search.search(&params).await {
                Ok(SearchResult::Pets(pets)) => match serde_json::to_vec(&pets) {
                    Ok(body) => (json_response(StatusCode::OK, body), false),
                    Err(_) => (
                        spring_error(StatusCode::INTERNAL_SERVER_ERROR, raw_path),
                        true,
                    ),
                },
                Ok(SearchResult::UnknownPetType(message)) => (unknown_pet_type(&message), false),
                Err(_) => (
                    spring_error(StatusCode::INTERNAL_SERVER_ERROR, raw_path),
                    true,
                ),
            }
        }
        Dispatch::Options(_) => {
            let mut res = Response::new(Body::empty());
            res.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET,HEAD,OPTIONS"));
            (res, false)
        }
        Dispatch::MethodNotAllowed(_) => {
            let mut res = spring_error(StatusCode::METHOD_NOT_ALLOWED, raw_path);
            res.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET"));
            (res, false)
        }
        Dispatch::NotFound => (spring_error(StatusCode::NOT_FOUND, raw_path), false),
        Dispatch::BadRequest => (spring_error(StatusCode::BAD_REQUEST, raw_path), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone as _, Utc};

    #[test]
    fn unrouted_requests_use_a_fixed_route() {
        assert_eq!(route_pattern(None), "/**");
        assert_eq!(route_pattern(Some(Route::Search)), Route::Search.pattern());
    }

    #[test]
    fn routing_matches_spring() {
        assert_eq!(
            dispatch(&Method::GET, "/api/search"),
            Dispatch::Handle(Route::Search)
        );
        assert_eq!(
            dispatch(&Method::GET, "/api/search/"),
            Dispatch::Handle(Route::Search)
        );
        assert_eq!(
            dispatch(&Method::HEAD, "/health/status"),
            Dispatch::Handle(Route::Health)
        );
        assert_eq!(
            dispatch(&Method::GET, "/health/status/"),
            Dispatch::Handle(Route::Health)
        );
        assert_eq!(
            dispatch(&Method::OPTIONS, "/api/search"),
            Dispatch::Options(Route::Search)
        );
        for m in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(
                dispatch(&m, "/api/search"),
                Dispatch::MethodNotAllowed(Route::Search)
            );
            assert_eq!(dispatch(&m, "/nope"), Dispatch::NotFound);
        }
        for p in [
            "/nope",
            "/api/Search",
            "/api/search/extra",
            "/metrics",
            "/api",
            "/",
            "/api/search//",
        ] {
            assert_eq!(dispatch(&Method::GET, p), Dispatch::NotFound, "{p}");
        }
    }

    #[test]
    fn malformed_targets() {
        for p in [
            "/api%2Fsearch",
            "/api%2fsearch",
            "/a%5Cb",
            "/a%5cb",
            "/a%00",
            "/api/search/..%2f",
            "/%2e%2e/etc/passwd",
            "/../api/search",
            "/api/../../x",
            "/%2E%2E/x",
        ] {
            assert!(is_malformed_target(p), "{p}");
        }
        for p in [
            "/api/search",
            "/api/%2e/search",
            "/api/search/..",
            "/api/search/",
            "/",
        ] {
            assert!(!is_malformed_target(p), "{p}");
        }
    }

    #[test]
    fn timestamps() {
        let t = Utc.with_ymd_and_hms(2026, 12, 20, 9, 5, 7).unwrap()
            + chrono::Duration::microseconds(123_450);
        assert_eq!(spring_timestamp(t), "2026-12-20T09:05:07.123+00:00");
        assert_eq!(local_date_time(t.naive_utc()), "2026-12-20T09:05:07.12345");
        let whole = NaiveDate::from_ymd_opt(2026, 1, 2)
            .unwrap()
            .and_hms_opt(3, 4, 0)
            .unwrap();
        assert_eq!(local_date_time(whole), "2026-01-02T03:04:00");
    }

    #[tokio::test]
    async fn error_bodies() {
        let res = spring_error(StatusCode::NOT_FOUND, "/nope");
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["status"], 404);
        assert_eq!(v["error"], "Not Found");
        assert_eq!(v["path"], "/nope");
        assert_eq!(v.as_object().unwrap().len(), 4);

        let res = unknown_pet_type("dragon pet type not found");
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"], v["message"]);
        assert_eq!(v["path"], "/api/search");
        assert_eq!(v.as_object().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn head_keeps_the_length_and_drops_the_body() {
        let (res, len) = finish(Response::new(Body::from("Alive")), true).await;
        assert_eq!(len, 0);
        assert_eq!(res.headers()[header::CONTENT_LENGTH], "5");
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(body.is_empty());
    }
}
