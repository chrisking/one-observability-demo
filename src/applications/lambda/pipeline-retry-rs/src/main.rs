//! Rust port of `pipeline-retry-python`.
//!
//! An EventBridge rule invoked this Lambda when the `build` stage of a CodePipeline failed. It
//! retries the stage's failed actions unless the pipeline's latest executions failed three or
//! more times in a row. Every error, a bad event or a CodePipeline error, is returned as a normal
//! result with `statusCode: 500`, never as a failed invocation.
//!
//! Two known bugs of the original are kept on purpose (see the oracle's README): the stage name
//! `build` is matched case-sensitively, and the limit counts failed executions, not retries.

mod logic;

use aws_config::retry::RetryConfig;
use aws_config::BehaviorVersion;
use aws_sdk_codepipeline::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_codepipeline::types::StageRetryMode;
use aws_sdk_codepipeline::Client;
use lambda_runtime::{service_fn, Error, LambdaEvent};
use serde_json::{json, Value};
use tracing::{error, info, warn};

use logic::{
    count_recent_failures, failed_stages, handled_error, parse_event, MAX_CONSECUTIVE_FAILURES,
    TARGET_STAGE,
};

/// boto3's default: 1 attempt plus 4 retries on throttling, 5xx and connection errors.
const MAX_ATTEMPTS: u32 = 5;

fn main() -> Result<(), Error> {
    // Environment changes must happen before any other thread exists, so this runs before the
    // Tokio runtime is built.
    bypass_proxy_for_endpoint_override();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run())
}

/// Like boto3, the Rust SDK sends requests through `HTTP_PROXY`/`HTTPS_PROXY` when set. An
/// explicit `AWS_ENDPOINT_URL` override points at a local stand-in for AWS (in a container on
/// the same network), which an egress proxy cannot reach, so its host is added to `NO_PROXY`.
/// Without an override, as on Lambda, proxy handling is the SDK's default and nothing changes.
fn bypass_proxy_for_endpoint_override() {
    let Some(host) = std::env::var("AWS_ENDPOINT_URL")
        .ok()
        .and_then(|u| logic::url_host(&u))
    else {
        return;
    };
    let current = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    if let Some(updated) = logic::no_proxy_with(&current, &host) {
        std::env::set_var("NO_PROXY", &updated);
        std::env::set_var("no_proxy", &updated);
    }
}

async fn run() -> Result<(), Error> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stdout)
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();

    // Built once per instance, like the original's module-level boto3 client.
    let config = aws_config::defaults(BehaviorVersion::latest())
        .retry_config(RetryConfig::standard().with_max_attempts(MAX_ATTEMPTS))
        .load()
        .await;
    let client = Client::new(&config);

    lambda_runtime::run(service_fn(|event: LambdaEvent<Value>| {
        let client = client.clone();
        async move { Ok::<Value, Error>(handler(&client, event.payload).await) }
    }))
    .await
}

/// The Lambda handler. Always returns a result; errors become `statusCode: 500`.
async fn handler(client: &Client, event: Value) -> Value {
    info!(
        "Received event: {}",
        serde_json::to_string_pretty(&event).unwrap_or_default()
    );
    match process(client, &event).await {
        Ok(result) => result,
        Err(message) => {
            error!("Failed to process retry: {message}");
            handled_error(&message)
        }
    }
}

/// Formats an SDK error the way botocore's `ClientError` does, or describes a non-service error.
fn sdk_error<E>(
    operation: &str,
    err: SdkError<E, aws_sdk_codepipeline::config::http::HttpResponse>,
) -> String
where
    E: ProvideErrorMetadata + std::error::Error + 'static,
{
    match &err {
        SdkError::ServiceError(_) if err.code().is_some() => format!(
            "An error occurred ({}) when calling the {operation} operation: {}",
            err.code().unwrap_or_default(),
            err.message().unwrap_or_default()
        ),
        _ => format!(
            "Error calling the {operation} operation: {}",
            aws_sdk_codepipeline::error::DisplayErrorContext(&err)
        ),
    }
}

async fn process(client: &Client, event: &Value) -> Result<Value, String> {
    let (pipeline_name, execution_id) = parse_event(event)?;

    info!("Processing pipeline failure - Pipeline: {pipeline_name}, Execution: {execution_id}");

    info!("Getting pipeline execution details...");
    let response = client
        .get_pipeline_execution()
        .pipeline_name(&pipeline_name)
        .pipeline_execution_id(&execution_id)
        .send()
        .await
        .map_err(|e| sdk_error("GetPipelineExecution", e))?;
    let execution_details = response
        .pipeline_execution()
        .ok_or_else(|| "'pipelineExecution'".to_string())?;
    let status = execution_details
        .status()
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|| "None".to_string());
    info!("Execution status: {status}");

    info!("Getting pipeline state...");
    let state_response = client
        .get_pipeline_state()
        .name(&pipeline_name)
        .send()
        .await
        .map_err(|e| sdk_error("GetPipelineState", e))?;

    let failed = failed_stages(state_response.stage_states())?;
    for stage in &failed {
        info!("Found failed stage: {stage}");
    }

    if failed.is_empty() {
        warn!("No failed stages found to retry");
        return Ok(json!({"statusCode": 200, "message": "No failed stages to retry"}));
    }

    if !failed.iter().any(|s| s == TARGET_STAGE) {
        info!("Build stage did not fail, skipping retry");
        return Ok(json!({"statusCode": 200, "message": "Build stage did not fail"}));
    }

    info!("Checking retry count...");
    let executions_response = client
        .list_pipeline_executions()
        .pipeline_name(&pipeline_name)
        .max_results(10)
        .send()
        .await
        .map_err(|e| sdk_error("ListPipelineExecutions", e))?;

    let recent_failures =
        count_recent_failures(executions_response.pipeline_execution_summaries())?;
    info!("Recent consecutive failures: {recent_failures}");

    if recent_failures >= MAX_CONSECUTIVE_FAILURES {
        warn!("Max retries reached ({recent_failures} consecutive failures)");
        return Ok(json!({"statusCode": 200, "message": "Max retries reached"}));
    }

    info!("Attempting to retry build stage for pipeline: {pipeline_name}");
    let retry_response = client
        .retry_stage_execution()
        .pipeline_name(&pipeline_name)
        .pipeline_execution_id(&execution_id)
        .stage_name(TARGET_STAGE)
        .retry_mode(StageRetryMode::FailedActions)
        .send()
        .await
        .map_err(|e| sdk_error("RetryStageExecution", e))?;

    info!(
        "Successfully triggered retry. Response: {}",
        json!({"pipelineExecutionId": retry_response.pipeline_execution_id()})
    );

    Ok(json!({
        "statusCode": 200,
        "message": "Retry triggered successfully",
        "pipelineName": pipeline_name,
        "executionId": execution_id,
        "retriedStage": TARGET_STAGE,
    }))
}
