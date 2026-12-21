//! petstatusupdater-rs: Rust port of `petstatusupdater-node`.
//!
//! A Lambda behind an API Gateway REST API (proxy integration). The JSON body
//! `{petid, pettype, petavailability?}` becomes one DynamoDB UpdateItem on `TABLE_NAME`:
//! key `{pettype, petid}` exactly as sent, `SET availability = :r` with `:r` = "yes" when
//! `petavailability` is present (any value) and "no" when absent. The answer is
//! `{statusCode: 200, body: "success"}`; anything the original throws on fails the invocation.

mod request;
mod telemetry;

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

use aws_lambda_events::apigw::{ApiGatewayProxyRequest, ApiGatewayProxyResponse};
use aws_lambda_events::encodings::Body;
use aws_sdk_dynamodb::error::{DisplayErrorContext, ProvideErrorMetadata};
use aws_sdk_dynamodb::operation::RequestId;
use aws_sdk_dynamodb::types::{AttributeValue, ReturnValue};
use lambda_runtime::{service_fn, Diagnostic, LambdaEvent};
use opentelemetry::global::{self, BoxedTracer};
use opentelemetry::trace::{FutureExt, SpanKind, Status, TraceContextExt, Tracer};
use opentelemetry::{Context, KeyValue};

use request::{parse_body, InvalidRequest, StatusUpdate};
use telemetry::Telemetry;

/// Why an invocation failed. Each one makes the Lambda Invoke API report an error (API Gateway
/// answers 502), as the original's thrown exceptions do.
#[derive(Debug, thiserror::Error)]
enum HandlerError {
    #[error(transparent)]
    InvalidRequest(#[from] InvalidRequest),
    #[error("TABLE_NAME is not set")]
    MissingTableName,
    #[error("DynamoDB UpdateItem failed: {message}")]
    DynamoDb {
        code: Option<String>,
        message: String,
    },
}

impl From<HandlerError> for Diagnostic {
    fn from(err: HandlerError) -> Self {
        let error_type = match &err {
            HandlerError::InvalidRequest(
                InvalidRequest::MissingBody | InvalidRequest::NotJson(_),
            ) => "SyntaxError".to_string(),
            HandlerError::InvalidRequest(InvalidRequest::NullPayload) => "TypeError".to_string(),
            HandlerError::MissingTableName => "ValidationException".to_string(),
            HandlerError::DynamoDb { code, .. } => {
                code.clone().unwrap_or_else(|| "DynamoDbError".to_string())
            }
        };
        Diagnostic {
            error_type,
            error_message: err.to_string(),
        }
    }
}

/// Built once per Lambda instance, at start-up, like the original's module-level client.
struct App {
    dynamodb: aws_sdk_dynamodb::Client,
    table_name: Option<String>,
    function_name: String,
    service_name: String,
    region: String,
    access_key: String,
    cold_start: AtomicBool,
    tracer: BoxedTracer,
    telemetry: Telemetry,
}

impl App {
    /// One invocation: a SERVER span around the work, flushed before the result goes back.
    async fn handle(
        &self,
        event: LambdaEvent<ApiGatewayProxyRequest>,
    ) -> Result<ApiGatewayProxyResponse, HandlerError> {
        let (req, ctx) = event.into_parts();
        let parent = telemetry::parent_from_xray(ctx.xray_trace_id.as_deref());
        let sampled = !parent.has_active_span() || parent.span().span_context().is_sampled();
        let mut attrs = self.application_signals_attrs(&ctx.invoked_function_arn, true);
        attrs.extend([
            KeyValue::new("aws.span.kind", "LOCAL_ROOT"),
            KeyValue::new("faas.trigger", "http"),
            KeyValue::new("faas.execution", ctx.request_id.clone()),
            KeyValue::new(
                "faas.coldstart",
                self.cold_start.swap(false, Ordering::Relaxed),
            ),
        ]);
        let span = self
            .tracer
            .span_builder(self.function_name.clone())
            .with_kind(SpanKind::Server)
            .with_attributes(attrs)
            .start_with_context(&self.tracer, &parent);
        let cx = parent.with_span(span);

        let result = self
            .process(&req, &ctx.invoked_function_arn)
            .with_context(cx.clone())
            .await;

        let span = cx.span();
        if let Err(err) = &result {
            span.record_error(err);
            span.set_status(Status::error(err.to_string()));
        }
        span.end();
        self.telemetry.flush(sampled);
        result
    }

    /// Attributes the ADOT layer puts on every span for Application Signals.
    fn application_signals_attrs(&self, function_arn: &str, local_root: bool) -> Vec<KeyValue> {
        let mut attrs = vec![
            KeyValue::new("aws.is.local.root", local_root),
            KeyValue::new(
                "aws.local.operation",
                format!("{}/FunctionHandler", self.service_name),
            ),
            KeyValue::new("aws.local.service", self.service_name.clone()),
            KeyValue::new("faas.id", function_arn.to_string()),
        ];
        if local_root {
            if let Some(account) = function_arn.split(':').nth(4).filter(|a| !a.is_empty()) {
                attrs.push(KeyValue::new("cloud.account.id", account.to_string()));
            }
        }
        attrs
    }

    /// Attributes of the DynamoDB CLIENT span, as the AWS SDK instrumentation and the ADOT layer set them.
    fn client_attrs(&self, table: &str, function_arn: &str) -> Vec<KeyValue> {
        let mut attrs = self.application_signals_attrs(function_arn, false);
        attrs.extend([
            KeyValue::new("aws.span.kind", "CLIENT"),
            KeyValue::new("rpc.system", "aws-api"),
            KeyValue::new("rpc.service", "DynamoDB"),
            KeyValue::new("rpc.method", "UpdateItem"),
            KeyValue::new("db.system", "dynamodb"),
            KeyValue::new("db.name", table.to_string()),
            KeyValue::new("db.operation", "UpdateItem"),
            KeyValue::new(
                "aws.dynamodb.table_names",
                opentelemetry::Value::Array(opentelemetry::Array::String(vec![table
                    .to_string()
                    .into()])),
            ),
            KeyValue::new("aws.auth.region", self.region.clone()),
            KeyValue::new("aws.auth.account.access_key", self.access_key.clone()),
            KeyValue::new("aws.remote.service", "AWS::DynamoDB"),
            KeyValue::new("aws.remote.operation", "UpdateItem"),
            KeyValue::new("aws.remote.resource.type", "AWS::DynamoDB::Table"),
            KeyValue::new("aws.remote.resource.identifier", table.to_string()),
            KeyValue::new(
                "aws.remote.resource.cfn.primary.identifier",
                table.to_string(),
            ),
            KeyValue::new("aws.remote.resource.region", self.region.clone()),
            KeyValue::new(
                "aws.remote.resource.account.access_key",
                self.access_key.clone(),
            ),
        ]);
        attrs
    }

    async fn process(
        &self,
        req: &ApiGatewayProxyRequest,
        function_arn: &str,
    ) -> Result<ApiGatewayProxyResponse, HandlerError> {
        let update = parse_body(req.body.as_deref())?;
        let table = self
            .table_name
            .as_deref()
            .ok_or(HandlerError::MissingTableName)?;
        self.update_petadoptions_table(table, function_arn, &update)
            .await?;
        tracing::info!(
            "Updated petid: {}, pettype: {}, to availability: {}",
            show(&update.petid),
            show(&update.pettype),
            update.availability
        );
        // A failed stdout write must not change the response: the table is already written.
        let _ = writeln!(
            std::io::stdout().lock(),
            "{}",
            emf_metric(&show(&update.pettype), update.availability, now_ms())
        );
        Ok(success())
    }

    /// The UpdateItem, inside a CLIENT span named and attributed like the AWS SDK
    /// instrumentation's (`DynamoDB.UpdateItem`).
    async fn update_petadoptions_table(
        &self,
        table: &str,
        function_arn: &str,
        update: &StatusUpdate,
    ) -> Result<(), HandlerError> {
        let parent = Context::current();
        let span = self
            .tracer
            .span_builder("DynamoDB.UpdateItem")
            .with_kind(SpanKind::Client)
            .with_attributes(self.client_attrs(table, function_arn))
            .start_with_context(&self.tracer, &parent);
        let cx = parent.with_span(span);

        let result = self
            .dynamodb
            .update_item()
            .table_name(table)
            .set_key(Some(
                [("pettype", &update.pettype), ("petid", &update.petid)]
                    .into_iter()
                    .filter_map(|(k, v)| v.clone().map(|v| (k.to_string(), v)))
                    .collect(),
            ))
            .update_expression("set availability = :r")
            .expression_attribute_values(":r", AttributeValue::S(update.availability.to_string()))
            .return_values(ReturnValue::UpdatedNew)
            .send()
            .with_context(cx.clone())
            .await;

        let span = cx.span();
        let outcome = match result {
            Ok(out) => {
                if let Some(id) = out.request_id() {
                    span.set_attribute(KeyValue::new("aws.request.id", id.to_string()));
                }
                span.set_attribute(KeyValue::new("http.status_code", 200i64));
                let attributes: HashMap<&str, String> = out
                    .attributes()
                    .map(|m| {
                        m.iter()
                            .map(|(k, v)| (k.as_str(), format!("{v:?}")))
                            .collect()
                    })
                    .unwrap_or_default();
                tracing::info!("UpdateItem response: Attributes={attributes:?}");
                Ok(())
            }
            Err(err) => {
                if let Some(id) = err.request_id() {
                    span.set_attribute(KeyValue::new("aws.request.id", id.to_string()));
                }
                if let Some(status) = err.raw_response().map(|r| r.status().as_u16()) {
                    span.set_attribute(KeyValue::new("http.status_code", i64::from(status)));
                }
                let message = DisplayErrorContext(&err).to_string();
                tracing::error!("UpdateItem failed: {message}");
                span.record_error(&err);
                span.set_status(Status::error(message.clone()));
                Err(HandlerError::DynamoDb {
                    code: err.code().map(str::to_string),
                    message,
                })
            }
        };
        span.end();
        outcome
    }
}

/// JS-style rendering of a key for the log line (`undefined` when absent).
fn show(v: &Option<AttributeValue>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(AttributeValue::S(s)) => s.clone(),
        Some(AttributeValue::N(n)) => n.clone(),
        Some(AttributeValue::Bool(b)) => b.to_string(),
        Some(AttributeValue::Null(_)) => "null".to_string(),
        Some(AttributeValue::L(_)) => "[object]".to_string(),
        Some(_) => "[object Object]".to_string(),
    }
}

/// The CloudWatch Embedded Metric Format document written to stdout, on one line, after each
/// successful update: one `PetStatusUpdates` count with dimensions `PetType` and `Availability`.
/// Keys are written in the spec's order.
fn emf_metric(pettype: &str, availability: &str, timestamp_ms: u64) -> String {
    format!(
        concat!(
            r#"{{"_aws":{{"Timestamp":{},"CloudWatchMetrics":[{{"Namespace":"PetAdoptions","#,
            r#""Dimensions":[["PetType","Availability"]],"#,
            r#""Metrics":[{{"Name":"PetStatusUpdates","Unit":"Count"}}]}}]}},"#,
            r#""PetType":{},"Availability":{},"PetStatusUpdates":1}}"#
        ),
        timestamp_ms,
        serde_json::Value::from(pettype),
        serde_json::Value::from(availability),
    )
}

/// The current time in milliseconds since the epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// `{statusCode: 200, body: "success"}`; the struct adds empty headers and
/// `isBase64Encoded: false`, which API Gateway treats the same.
fn success() -> ApiGatewayProxyResponse {
    let mut resp = ApiGatewayProxyResponse::default();
    resp.status_code = 200;
    resp.body = Some(Body::Text("success".to_string()));
    resp
}

#[tokio::main]
async fn main() -> Result<(), lambda_runtime::Error> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .init();

    let telemetry = Telemetry::init();
    let function_name = std::env::var("AWS_LAMBDA_FUNCTION_NAME")
        .unwrap_or_else(|_| "petstatusupdater".to_string());
    let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
    let app = App {
        dynamodb: aws_sdk_dynamodb::Client::new(&config),
        table_name: std::env::var("TABLE_NAME").ok(),
        service_name: std::env::var("OTEL_SERVICE_NAME")
            .ok()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| function_name.clone()),
        function_name,
        region: std::env::var("AWS_REGION").unwrap_or_default(),
        access_key: std::env::var("AWS_ACCESS_KEY_ID").unwrap_or_default(),
        cold_start: AtomicBool::new(true),
        tracer: global::tracer(telemetry::SCOPE),
        telemetry,
    };

    let app = &app;
    let result = lambda_runtime::run(service_fn(move |event| app.handle(event))).await;
    app.telemetry.shutdown();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_serializes_as_the_proxy_result() {
        let v = serde_json::to_value(success()).unwrap();
        assert_eq!(v["statusCode"], 200);
        assert_eq!(v["body"], "success");
        assert_eq!(v["headers"], serde_json::json!({}));
        assert_eq!(v["multiValueHeaders"], serde_json::json!({}));
        assert_eq!(v["isBase64Encoded"], false);
    }

    #[test]
    fn emf_metric_is_one_line_with_the_spec_shape() {
        let pettype = " Emf \"Pup\" \\ é\n";
        let line = emf_metric(pettype, "no", 1_797_854_400_123);
        assert!(!line.contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "_aws": {
                    "Timestamp": 1_797_854_400_123u64,
                    "CloudWatchMetrics": [{
                        "Namespace": "PetAdoptions",
                        "Dimensions": [["PetType", "Availability"]],
                        "Metrics": [{"Name": "PetStatusUpdates", "Unit": "Count"}],
                    }],
                },
                "PetType": pettype,
                "Availability": "no",
                "PetStatusUpdates": 1,
            })
        );
        assert_eq!(
            emf_metric("puppy", "yes", 7),
            r#"{"_aws":{"Timestamp":7,"CloudWatchMetrics":[{"Namespace":"PetAdoptions","Dimensions":[["PetType","Availability"]],"Metrics":[{"Name":"PetStatusUpdates","Unit":"Count"}]}]},"PetType":"puppy","Availability":"yes","PetStatusUpdates":1}"#
        );
    }

    #[test]
    fn now_ms_is_epoch_milliseconds() {
        let t = now_ms();
        // After 2020-01-01 and before 2100-01-01, in milliseconds.
        assert!(t > 1_577_836_800_000 && t < 4_102_444_800_000);
    }

    #[test]
    fn errors_become_diagnostics() {
        let d: Diagnostic = HandlerError::from(InvalidRequest::MissingBody).into();
        assert_eq!(d.error_type, "SyntaxError");
        let d: Diagnostic = HandlerError::from(InvalidRequest::NullPayload).into();
        assert_eq!(d.error_type, "TypeError");
        let d: Diagnostic = HandlerError::DynamoDb {
            code: Some("ResourceNotFoundException".into()),
            message: "no table".into(),
        }
        .into();
        assert_eq!(d.error_type, "ResourceNotFoundException");
        assert!(d.error_message.contains("no table"));
    }

    #[test]
    fn oracle_proxy_event_deserializes() {
        let event = serde_json::json!({
            "resource": "/", "path": "/", "httpMethod": "PUT",
            "headers": {"Content-Type": "application/json"},
            "multiValueHeaders": {"Content-Type": ["application/json"]},
            "queryStringParameters": null, "multiValueQueryStringParameters": null,
            "pathParameters": null, "stageVariables": null,
            "requestContext": {"resourceId": "abc123", "httpMethod": "PUT", "stage": "prod",
                "requestId": "r", "identity": {"sourceIp": "10.0.0.1"}, "accountId": "0"},
            "body": null, "isBase64Encoded": false
        });
        let req: ApiGatewayProxyRequest = serde_json::from_value(event).unwrap();
        assert_eq!(req.body, None);
        assert_eq!(
            parse_body(req.body.as_deref()),
            Err(InvalidRequest::MissingBody)
        );
    }
}
