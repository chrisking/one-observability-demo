//! Pet List Adoptions Service: Rust port of `petlistadoptions-py`.
//!
//! Environment: `PORT` (default 8080), `HOST` (default 0.0.0.0, like the original's
//! container entrypoint), `APP_PET_SEARCH_URL`, `APP_RDS_SECRET_ARN`,
//! `CONFIG_REFRESH_INTERVAL`, the standard `AWS_*` and `OTEL_*` variables, and `RUST_LOG`.

mod appsignals;
mod config;
mod http;
mod metrics;
mod model;
mod service;
mod telemetry;

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context as _;
use tracing_subscriber::EnvFilter;

use crate::config::{parse_refresh_interval, unix_now, AwsBackend, ConfigManager};
use crate::http::{router, AppState};
use crate::metrics::Metrics;
use crate::service::PetAdoptionsService;

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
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

    let refresh_interval =
        parse_refresh_interval(std::env::var("CONFIG_REFRESH_INTERVAL").ok().as_deref())?;
    let backend = AwsBackend::from_env().await;
    let config = ConfigManager::new(
        backend,
        env_var("APP_PET_SEARCH_URL"),
        env_var("APP_RDS_SECRET_ARN"),
        refresh_interval,
        Arc::new(unix_now),
    )
    .await;

    let metrics = Arc::new(Metrics::new()?);
    let service = PetAdoptionsService::new(config, metrics.clone())?;

    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "8080".into())
        .trim()
        .parse()
        .context("invalid PORT")?;
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .with_context(|| format!("binding {host}:{port}"))?;
    let local_addr: SocketAddr = listener.local_addr()?;
    let state = Arc::new(AppState {
        service,
        metrics,
        local_addr,
    });

    tracing::info!("Pet List Adoptions Service listening on http://{local_addr}");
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
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}
