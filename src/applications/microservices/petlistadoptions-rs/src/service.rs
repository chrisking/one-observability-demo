//! `PetAdoptionsService` from the original: read the latest adoptions from Postgres and
//! enrich each one with petsearch's data for its pet.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context as _};
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use opentelemetry::trace::{Span as _, SpanKind, Status, TraceContextExt, Tracer};
use opentelemetry::{global, Context, KeyValue};
use serde_json::Value;

use crate::appsignals::{self, Outcome};
use crate::config::{ConfigBackend, ConfigManager, DbSettings};
use crate::metrics::Metrics;
use crate::model::{enrich, python_isoformat, Adoption, AdoptionRow};
use crate::telemetry::{tracer, HeaderInjector};

/// The original's query, unchanged (intentionally slow for the observability workshop).
pub const ADOPTIONS_QUERY: &str = "
                SELECT
                    t.pet_id,
                    t.transaction_id,
                    t.adoption_date,
                    t.user_id,
                    u.full_name,
                    u.email,
                    LENGTH(u.full_name) as name_length,
                    LOWER(u.email) as email_lower
                FROM transactions t, users u
                WHERE t.user_id = u.user_id
                    AND t.status = 'completed'
                ORDER BY t.adoption_date DESC, LENGTH(u.full_name) DESC
                LIMIT 25
                ";

/// `requests.get(url, timeout=30)`
const PET_SEARCH_TIMEOUT: Duration = Duration::from_secs(30);
const DB_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Upper bound on simultaneous Postgres connections (the original held at most one).
const MAX_DB_CONNECTIONS: usize = 10;

pub struct PetAdoptionsService<B: ConfigBackend> {
    config: ConfigManager<B>,
    http: reqwest::Client,
    db_permits: tokio::sync::Semaphore,
    pub metrics: Arc<Metrics>,
}

/// Build the petsearch URL exactly like the original's f-string (no encoding).
pub fn pet_search_url(base: Option<&str>, pet_id: &str) -> String {
    format!("{}petid={pet_id}", base.unwrap_or("None"))
}

impl<B: ConfigBackend> PetAdoptionsService<B> {
    pub fn new(config: ConfigManager<B>, metrics: Arc<Metrics>) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(PET_SEARCH_TIMEOUT)
            .read_timeout(PET_SEARCH_TIMEOUT)
            .build()?;
        Ok(Self {
            config,
            http,
            db_permits: tokio::sync::Semaphore::new(MAX_DB_CONNECTIONS),
            metrics,
        })
    }

    pub fn health_check(&self) -> &'static str {
        "alive"
    }

    /// List adoptions with pet information, recording the `adoptionlist` metrics.
    pub async fn list_adoptions(&self) -> anyhow::Result<Vec<Adoption>> {
        let start = Instant::now();
        let result = self.list_adoptions_inner().await;
        self.metrics
            .record("adoptionlist", result.is_err(), start.elapsed());
        if let Err(e) = &result {
            tracing::error!("Error in list_adoptions: {e:#}");
        }
        result
    }

    async fn list_adoptions_inner(&self) -> anyhow::Result<Vec<Adoption>> {
        let adoptions = self.latest_adoptions().await?;
        let mut enriched = Vec::new();
        for adoption in &adoptions {
            let pet_info = self.search_pet_info(&adoption.pet_id).await;
            enriched.extend(enrich(adoption, &pet_info)?);
        }
        Ok(enriched)
    }

    async fn latest_adoptions(&self) -> anyhow::Result<Vec<AdoptionRow>> {
        let settings = self.config.db_settings().await?;
        let remote = appsignals::postgres_remote(
            &settings.dbname,
            &settings.host,
            settings.port,
            &settings.username,
        );
        let tracer = tracer();
        let mut attrs = appsignals::client_span_attributes(&remote);
        attrs.extend([
            KeyValue::new("db.system", "postgresql"),
            KeyValue::new("db.name", settings.dbname.clone()),
            KeyValue::new("db.user", settings.username.clone()),
            KeyValue::new("db.statement", ADOPTIONS_QUERY.trim().to_string()),
            KeyValue::new("net.peer.name", settings.host.clone()),
            KeyValue::new("net.peer.port", i64::from(settings.port)),
        ]);
        let mut span = tracer
            .span_builder("SELECT")
            .with_kind(SpanKind::Client)
            .with_attributes(attrs)
            .start(&tracer);
        let db_start = Instant::now();
        let result = match self.db_permits.acquire().await {
            Ok(_permit) => query_adoptions(&settings).await,
            Err(e) => Err(anyhow!("database permit unavailable: {e}")),
        };
        appsignals::record_client(
            &remote,
            db_start.elapsed(),
            if result.is_ok() {
                Outcome::Ok
            } else {
                Outcome::Fault
            },
        );
        match &result {
            Ok(rows) => span.set_attribute(KeyValue::new(
                "db.response.returned_rows",
                rows.len() as i64,
            )),
            Err(e) => {
                span.set_status(Status::error(format!("{e:#}")));
                span.add_event(
                    "exception",
                    vec![KeyValue::new("exception.message", format!("{e:#}"))],
                );
            }
        }
        span.end();
        result
    }

    /// Petsearch lookup. Any failure (connection, status, JSON) yields `[]`, as in the original.
    async fn search_pet_info(&self, pet_id: &str) -> Value {
        let base = self.config.pet_search_url().await;
        let url = pet_search_url(base.as_deref(), pet_id);
        let tracer = tracer();
        let remote = appsignals::http_remote("GET", &url);
        let mut attrs = appsignals::client_span_attributes(&remote);
        attrs.extend([
            KeyValue::new("http.method", "GET"),
            KeyValue::new("http.request.method", "GET"),
            KeyValue::new("http.url", url.clone()),
            KeyValue::new("url.full", url.clone()),
        ]);
        let span = tracer
            .span_builder("GET")
            .with_kind(SpanKind::Client)
            .with_attributes(attrs)
            .start(&tracer);
        let cx = Context::current_with_span(span);
        let call_start = Instant::now();
        let (status, result) =
            opentelemetry::context::FutureExt::with_context(self.fetch_json(&url, &cx), cx.clone())
                .await;
        appsignals::record_client(
            &remote,
            call_start.elapsed(),
            match (&result, status) {
                (Ok(_), _) => Outcome::Ok,
                (Err(_), Some(code)) => Outcome::from_status(code),
                (Err(_), None) => Outcome::Fault,
            },
        );
        let span = cx.span();
        match result {
            Ok(v) => {
                span.end();
                v
            }
            Err(e) => {
                tracing::error!("Failed to search pet {pet_id}: {e:#}");
                span.set_status(Status::error(format!("{e:#}")));
                span.end();
                Value::Array(Vec::new())
            }
        }
    }

    /// The HTTP status (when a response arrived) and the parsed body or the failure.
    async fn fetch_json(&self, url: &str, cx: &Context) -> (Option<u16>, anyhow::Result<Value>) {
        let mut status = None;
        let result = self.fetch_json_inner(url, cx, &mut status).await;
        (status, result)
    }

    async fn fetch_json_inner(
        &self,
        url: &str,
        cx: &Context,
        seen_status: &mut Option<u16>,
    ) -> anyhow::Result<Value> {
        let mut headers = HeaderMap::new();
        global::get_text_map_propagator(|p| {
            p.inject_context(cx, &mut HeaderInjector(&mut headers))
        });
        let response = self.http.get(url).headers(headers).send().await?;
        let status = response.status();
        *seen_status = Some(status.as_u16());
        cx.span().set_attribute(KeyValue::new(
            "http.status_code",
            i64::from(status.as_u16()),
        ));
        cx.span().set_attribute(KeyValue::new(
            "http.response.status_code",
            i64::from(status.as_u16()),
        ));
        let response = response.error_for_status()?;
        let body = response.bytes().await?;
        serde_json::from_slice(&body).context("invalid JSON from pet search")
    }
}

/// Connect (one connection per request, like the original), run the query, close.
async fn query_adoptions(settings: &DbSettings) -> anyhow::Result<Vec<AdoptionRow>> {
    let mut cfg = tokio_postgres::Config::new();
    cfg.host(&settings.host)
        .port(settings.port)
        .user(&settings.username)
        .password(settings.password.as_bytes())
        .dbname(&settings.dbname)
        .connect_timeout(DB_CONNECT_TIMEOUT);
    let (client, connection) = cfg
        .connect(tokio_postgres::NoTls)
        .await
        .with_context(|| format!("connection to {settings} failed"))?;
    let conn_task = tokio::spawn(async move {
        if let Err(e) = connection.await {
            tracing::error!("database connection error: {e}");
        }
    });

    tracing::info!("Executing adoption list query with user join");
    let start = Instant::now();
    let rows = client.query(ADOPTIONS_QUERY, &[]).await;
    drop(client);
    let _ = conn_task.await;
    let rows = rows.context("adoption list query failed")?;
    tracing::info!(
        "Adoption list query completed in {:.2}s, returned {} rows",
        start.elapsed().as_secs_f64(),
        rows.len()
    );

    rows.iter()
        .map(|row| {
            let date: Option<DateTime<Utc>> = row.try_get(2)?;
            Ok(AdoptionRow {
                pet_id: row
                    .try_get::<_, Option<String>>(0)?
                    .unwrap_or_else(|| "None".into()),
                transaction_id: row.try_get(1)?,
                adoption_date: date.map(|d| python_isoformat(&d.fixed_offset())),
                user_id: row.try_get(3)?,
                user_name: row.try_get(4)?,
                user_email: row.try_get(5)?,
                name_length: row.try_get(6)?,
                email_lower: row.try_get(7)?,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()
        .map_err(|e| anyhow!("reading adoption rows: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_search_url_matches_fstring() {
        assert_eq!(
            pet_search_url(Some("http://petsearch:8080/api/search?"), "001"),
            "http://petsearch:8080/api/search?petid=001"
        );
        assert_eq!(pet_search_url(None, "001"), "Nonepetid=001");
    }

    #[test]
    fn query_is_the_original() {
        assert!(ADOPTIONS_QUERY.contains("ORDER BY t.adoption_date DESC, LENGTH(u.full_name) DESC"));
        assert!(ADOPTIONS_QUERY.contains("LIMIT 25"));
    }
}
