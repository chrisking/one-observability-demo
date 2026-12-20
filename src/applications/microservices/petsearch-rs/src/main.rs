//! Pet Search Service: Rust port of `petsearch-java`.
//!
//! Environment (as the original): `PETSEARCH_PARAM_PREFIX`, `PETSEARCH_IMAGES_CDN_URL`,
//! `PETSEARCH_S3_BUCKET_NAME` and `PETSEARCH_DYNAMODB_TABLE_NAME` (all required; they name
//! the SSM parameters `<prefix>/<name>`), `CONFIG_REFRESH_INTERVAL` (seconds, default 300,
//! `-1` disables refreshing), the standard `AWS_*` and `OTEL_*` variables, `INSTANCE_ID`,
//! `SERVER_PORT` or `PORT` (default 8080), and `RUST_LOG`.

mod appsignals;
mod aws;
mod http;
mod metrics;
mod params;
mod query;
mod search;
mod telemetry;

use std::sync::Arc;

use anyhow::Context as _;
use tracing_subscriber::EnvFilter;

use crate::aws::AwsBackend;
use crate::http::{router, AppState};
use crate::params::{parse_refresh_interval, system_clock, ParameterRefreshManager};
use crate::search::{ParameterNames, SearchService};

/// A required variable, trimmed; missing or blank is a startup error, as in the original.
fn required_env(name: &str) -> anyhow::Result<String> {
    match std::env::var(name) {
        Ok(v) if !query::is_empty_parameter(&v) => Ok(query::java_trim(&v).to_string()),
        _ => anyhow::bail!("Required environment variable '{name}' is not set or is empty"),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,aws_config=warn,aws_smithy_runtime=warn")),
        )
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let _telemetry = telemetry::Telemetry::init();

    let names = ParameterNames::new(
        &required_env("PETSEARCH_PARAM_PREFIX")?,
        &required_env("PETSEARCH_IMAGES_CDN_URL")?,
        &required_env("PETSEARCH_S3_BUCKET_NAME")?,
        &required_env("PETSEARCH_DYNAMODB_TABLE_NAME")?,
    );
    let interval =
        parse_refresh_interval(std::env::var("CONFIG_REFRESH_INTERVAL").ok().as_deref())?;
    let refresh = ParameterRefreshManager::new(interval, system_clock());
    let backend = AwsBackend::from_env().await;
    let search = SearchService::new(backend, refresh, names);

    let port: u16 = std::env::var("SERVER_PORT")
        .or_else(|_| std::env::var("PORT"))
        .unwrap_or_else(|_| "8080".into())
        .trim()
        .parse()
        .context("invalid SERVER_PORT/PORT")?;
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .with_context(|| format!("binding 0.0.0.0:{port}"))?;
    let state = Arc::new(AppState { search, port });

    tracing::info!("Pet Search Service listening on http://0.0.0.0:{port}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    tracing::info!("shut down");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}
