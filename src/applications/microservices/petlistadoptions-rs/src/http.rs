//! HTTP routing with FastAPI/Starlette's observable behavior:
//! - paths are matched after percent-decoding, query strings ignored (except the
//!   `pettype` filter of `/api/adoptionlist/`);
//! - a known path with a method other than GET: 405, `Allow: GET`, `{"detail":"Method Not Allowed"}`;
//! - an unknown path that matches a route once its trailing slash is added or removed
//!   (any method): 307 to the canonical URL;
//! - otherwise 404 `{"detail":"Not Found"}`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use opentelemetry::trace::{FutureExt as _, SpanKind, Status, TraceContextExt, Tracer};
use opentelemetry::{global, KeyValue};
use serde_json::json;

use crate::appsignals::{self, Outcome};
use crate::config::ConfigBackend;
use crate::metrics::{Metrics, CONTENT_TYPE};
use crate::model::HealthResponse;
use crate::service::PetAdoptionsService;
use crate::telemetry::{tracer, HeaderExtractor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Health,
    AdoptionList,
    Metrics,
}

impl Route {
    pub fn path(self) -> &'static str {
        match self {
            Route::Health => "/health/status",
            Route::AdoptionList => "/api/adoptionlist/",
            Route::Metrics => "/metrics",
        }
    }

    pub fn match_path(path: &str) -> Option<Route> {
        [Route::Health, Route::AdoptionList, Route::Metrics]
            .into_iter()
            .find(|r| r.path() == path)
    }
}

/// What the router does with a request, before running any handler.
#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch {
    Handle(Route),
    MethodNotAllowed(Route),
    Redirect(String),
    NotFound,
}

/// Starlette's routing decision for a decoded path.
pub fn dispatch(method: &Method, path: &str) -> Dispatch {
    if let Some(route) = Route::match_path(path) {
        // FastAPI's `@app.get` routes do not answer HEAD: 405 like any other non-GET method.
        return if method == Method::GET {
            Dispatch::Handle(route)
        } else {
            Dispatch::MethodNotAllowed(route)
        };
    }
    if path != "/" {
        let alt = if path.ends_with('/') {
            path.trim_end_matches('/').to_string()
        } else {
            format!("{path}/")
        };
        if Route::match_path(&alt).is_some() {
            return Dispatch::Redirect(alt);
        }
    }
    Dispatch::NotFound
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Python's `urllib.parse.unquote` (invalid escapes kept, invalid UTF-8 replaced).
pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `urllib.parse.quote(url, safe=":/%#?=@[]!$&'()*+,;")`, as Starlette's RedirectResponse does.
pub fn quote_url(url: &str) -> String {
    const SAFE: &[u8] = b":/%#?=@[]!$&'()*+,;_.-~";
    let mut out = String::with_capacity(url.len());
    for &b in url.as_bytes() {
        if b.is_ascii_alphanumeric() || SAFE.contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The `pettype` filter of `GET /api/adoptionlist/`, parsed like Starlette's query params
/// (`&`-separated, `+` as space, percent-decoded, blank values kept, last value wins).
/// `None` when absent or blank (empty or whitespace only): no filtering.
pub fn pettype_filter(query: Option<&str>) -> Option<String> {
    let decode = |s: &str| percent_decode(&s.replace('+', " "));
    query?
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name) == "pettype").then(|| decode(value))
        })
        .next_back()
        .filter(|v| !v.trim().is_empty())
}

pub struct AppState<B: ConfigBackend> {
    pub service: PetAdoptionsService<B>,
    pub metrics: Arc<Metrics>,
    pub local_addr: SocketAddr,
}

pub fn router<B: ConfigBackend>(state: Arc<AppState<B>>) -> Router {
    Router::new().fallback(handle::<B>).with_state(state)
}

fn detail(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({ "detail": text }))).into_response()
}

async fn handle<B: ConfigBackend>(State(state): State<Arc<AppState<B>>>, req: Request) -> Response {
    let (req, _body) = req.into_parts();
    let method = req.method.clone();
    let path = percent_decode(req.uri.path());
    let decision = dispatch(&method, &path);

    let route = match &decision {
        Dispatch::Handle(r) | Dispatch::MethodNotAllowed(r) => Some(*r),
        _ => None,
    };
    let span_name = match route {
        Some(r) => format!("{} {}", method, r.path()),
        None => method.to_string(),
    };
    let operation = match route {
        Some(_) => span_name.clone(),
        None => {
            let first = path.trim_start_matches('/').split('/').next().unwrap_or("");
            format!("{method} /{first}")
        }
    };
    let parent = global::get_text_map_propagator(|p| p.extract(&HeaderExtractor(&req.headers)));
    let tracer = tracer();
    let mut attrs = vec![
        KeyValue::new("http.method", method.to_string()),
        KeyValue::new("http.request.method", method.to_string()),
        KeyValue::new("http.scheme", "http"),
        KeyValue::new("url.scheme", "http"),
        KeyValue::new("http.target", req.uri.to_string()),
        KeyValue::new("url.path", req.uri.path().to_string()),
        KeyValue::new("net.host.port", i64::from(state.local_addr.port())),
    ];
    if let Some(r) = route {
        attrs.push(KeyValue::new("http.route", r.path()));
    }
    if let Some(ua) = req
        .headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
    {
        attrs.push(KeyValue::new("http.user_agent", ua.to_string()));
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

    let response = appsignals::LOCAL_OPERATION
        .scope(
            operation.clone(),
            respond(&state, decision, &req).with_context(cx.clone()),
        )
        .await;

    let span = cx.span();
    let status = response.status().as_u16();
    span.set_attribute(KeyValue::new("http.status_code", i64::from(status)));
    span.set_attribute(KeyValue::new(
        "http.response.status_code",
        i64::from(status),
    ));
    appsignals::record_root(&operation, started.elapsed(), Outcome::from_status(status));
    if status >= 500 {
        span.set_status(Status::error(format!("HTTP {status}")));
    }
    span.end();
    response
}

async fn respond<B: ConfigBackend>(
    state: &AppState<B>,
    decision: Dispatch,
    req: &Parts,
) -> Response {
    match decision {
        Dispatch::Handle(Route::Health) => {
            let start = Instant::now();
            let status = state.service.health_check();
            state.metrics.record("health_check", false, start.elapsed());
            Json(HealthResponse { status }).into_response()
        }
        Dispatch::Handle(Route::AdoptionList) => match state.service.list_adoptions().await {
            Ok(mut items) => {
                if let Some(pettype) = pettype_filter(req.uri.query()) {
                    items.retain(|a| a.pettype.as_deref() == Some(pettype.as_str()));
                }
                Json(items).into_response()
            }
            Err(e) => detail(StatusCode::INTERNAL_SERVER_ERROR, &format!("{e:#}")),
        },
        Dispatch::Handle(Route::Metrics) => (
            [(header::CONTENT_TYPE, CONTENT_TYPE)],
            state.metrics.render(),
        )
            .into_response(),
        Dispatch::MethodNotAllowed(_) => {
            let mut res = detail(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
            res.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET"));
            res
        }
        Dispatch::Redirect(path) => {
            let base = match req.headers.get(header::HOST) {
                Some(h) => format!("http://{}", String::from_utf8_lossy(h.as_bytes())),
                None if state.local_addr.port() == 80 => {
                    format!("http://{}", state.local_addr.ip())
                }
                None => format!("http://{}", state.local_addr),
            };
            let mut url = format!("{base}{path}");
            if let Some(q) = req.uri.query().filter(|q| !q.is_empty()) {
                url.push('?');
                url.push_str(q);
            }
            let mut res = Response::new(Body::empty());
            *res.status_mut() = StatusCode::TEMPORARY_REDIRECT;
            match HeaderValue::from_str(&quote_url(&url)) {
                Ok(v) => {
                    res.headers_mut().insert(header::LOCATION, v);
                }
                Err(_) => return detail(StatusCode::NOT_FOUND, "Not Found"),
            }
            res
        }
        Dispatch::NotFound => detail(StatusCode::NOT_FOUND, "Not Found"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_matches_fastapi() {
        assert_eq!(
            dispatch(&Method::GET, "/health/status"),
            Dispatch::Handle(Route::Health)
        );
        assert_eq!(
            dispatch(&Method::GET, "/api/adoptionlist/"),
            Dispatch::Handle(Route::AdoptionList)
        );
        assert_eq!(
            dispatch(&Method::POST, "/api/adoptionlist/"),
            Dispatch::MethodNotAllowed(Route::AdoptionList)
        );
        assert_eq!(
            dispatch(&Method::HEAD, "/metrics"),
            Dispatch::MethodNotAllowed(Route::Metrics)
        );
        assert_eq!(
            dispatch(&Method::GET, "/api/adoptionlist"),
            Dispatch::Redirect("/api/adoptionlist/".into())
        );
        assert_eq!(
            dispatch(&Method::DELETE, "/health/status///"),
            Dispatch::Redirect("/health/status".into())
        );
        assert_eq!(
            dispatch(&Method::GET, "/metrics/"),
            Dispatch::Redirect("/metrics".into())
        );
        for p in ["/", "/nope", "/api/", "/api/adoptionlist/extra", ""] {
            assert_eq!(dispatch(&Method::GET, p), Dispatch::NotFound, "{p}");
        }
    }

    #[test]
    fn pettype_filter_parsing() {
        assert_eq!(pettype_filter(None), None);
        for q in [
            "",
            "pettype",
            "pettype=",
            "pettype=%20%09%0D%0A",
            "pettype=+",
            "petType=puppy&type=kitten&PETTYPE=bunny",
            "userId=u&pettype=%20&x=1",
        ] {
            assert_eq!(pettype_filter(Some(q)), None, "{q}");
        }
        let some = |s: &str| Some(s.to_string());
        assert_eq!(pettype_filter(Some("pettype=puppy")), some("puppy"));
        assert_eq!(pettype_filter(Some("x=1&pettype=Kitten&y")), some("Kitten"));
        assert_eq!(pettype_filter(Some("pettype=%20puppy")), some(" puppy"));
        assert_eq!(pettype_filter(Some("pettype=puppy+")), some("puppy "));
        assert_eq!(pettype_filter(Some("pet%74ype=bunny")), some("bunny"));
        assert_eq!(pettype_filter(Some("pettype=a&pettype=b")), some("b"));
        assert_eq!(pettype_filter(Some("pettype=a%2Cb")), some("a,b"));
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/health%2Fstatus"), "/health/status");
        assert_eq!(percent_decode("/a%zz%4"), "/a%zz%4");
        assert_eq!(percent_decode("/%C3%A9"), "/é");
        assert_eq!(percent_decode("/%"), "/%");
        assert_eq!(percent_decode("/%41"), "/A");
    }

    #[test]
    fn redirect_quoting() {
        assert_eq!(
            quote_url("http://h:1/api/adoptionlist/?userId=a b"),
            "http://h:1/api/adoptionlist/?userId=a%20b"
        );
        assert_eq!(quote_url("http://h/é"), "http://h/%C3%A9");
    }
}
