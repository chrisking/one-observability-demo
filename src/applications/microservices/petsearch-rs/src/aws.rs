//! The real backend: SSM and DynamoDB through the AWS SDK (endpoint, region and credentials
//! from the standard `AWS_*` variables, e.g. `AWS_ENDPOINT_URL` for LocalStack). Each call is
//! a CLIENT span with Application Signals samples, as the ADOT Java agent records them for
//! the original's v1 SDK clients.

use std::collections::HashMap;

use aws_sdk_dynamodb::config::ProvideCredentials as _;
use aws_sdk_dynamodb::types::{AttributeValue, ComparisonOperator, Condition};
use opentelemetry::KeyValue;
use tokio::sync::OnceCell;

use crate::appsignals::{self, Outcome};
use crate::search::{Attr, Backend, Item};

/// A failed AWS call: the error text and the HTTP status, when there was a response.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct AwsCallError {
    pub message: String,
    pub status: Option<u16>,
}

impl AwsCallError {
    fn from_sdk<E, R>(err: aws_sdk_dynamodb::error::SdkError<E, R>) -> Self
    where
        E: std::error::Error + 'static,
        R: std::fmt::Debug + HasStatus,
    {
        let status = err.raw_response().map(HasStatus::status_code);
        Self {
            message: aws_sdk_dynamodb::error::DisplayErrorContext(&err).to_string(),
            status,
        }
    }

    /// 4xx is an error, anything else (5xx, no response) a fault.
    pub fn outcome(&self) -> Outcome {
        match self.status {
            Some(s) if (400..500).contains(&s) => Outcome::Error,
            _ => Outcome::Fault,
        }
    }
}

pub trait HasStatus {
    fn status_code(&self) -> u16;
}

impl HasStatus for aws_sdk_dynamodb::config::http::HttpResponse {
    fn status_code(&self) -> u16 {
        self.status().as_u16()
    }
}

pub struct AwsBackend {
    ssm: aws_sdk_ssm::Client,
    dynamodb: aws_sdk_dynamodb::Client,
    credentials: Option<aws_sdk_dynamodb::config::SharedCredentialsProvider>,
    access_key: OnceCell<Option<String>>,
}

impl AwsBackend {
    pub async fn from_env() -> Self {
        // The Java SDK v1 clients stop a stalled read after 50 s; bound stalls the same way.
        let timeouts = aws_config::timeout::TimeoutConfig::builder()
            .connect_timeout(std::time::Duration::from_millis(3100))
            .read_timeout(std::time::Duration::from_secs(50))
            // read_timeout only covers waiting for headers; this also bounds reading the body.
            .operation_attempt_timeout(std::time::Duration::from_secs(50))
            .build();
        let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .timeout_config(timeouts)
            .load()
            .await;
        Self {
            ssm: aws_sdk_ssm::Client::new(&config),
            dynamodb: aws_sdk_dynamodb::Client::new(&config),
            credentials: config.credentials_provider(),
            access_key: OnceCell::new(),
        }
    }

    /// The access key id the calls are signed with (for `aws.remote.resource.account.access_key`).
    async fn access_key(&self) -> Option<String> {
        self.access_key
            .get_or_init(|| async {
                let provider = self.credentials.as_ref()?;
                provider
                    .provide_credentials()
                    .await
                    .ok()
                    .map(|c| c.access_key_id().to_string())
            })
            .await
            .clone()
    }
}

fn to_attr(v: &AttributeValue) -> Attr {
    match v {
        AttributeValue::S(s) => Attr::S(s.clone()),
        _ => Attr::Other,
    }
}

impl Backend for AwsBackend {
    async fn get_parameter(&self, name: &str) -> anyhow::Result<String> {
        let remote = appsignals::ssm_get_parameter_remote();
        let extra = vec![
            KeyValue::new("rpc.system", "aws-api"),
            KeyValue::new("rpc.service", "AWSSimpleSystemsManagement"),
            KeyValue::new("rpc.method", "GetParameter"),
        ];
        let call = async {
            let out = self
                .ssm
                .get_parameter()
                .name(name)
                .with_decryption(false)
                .send()
                .await
                .map_err(AwsCallError::from_sdk)?;
            out.parameter
                .and_then(|p| p.value)
                .ok_or_else(|| AwsCallError {
                    message: format!("SSM parameter {name} has no value"),
                    status: None,
                })
        };
        let value = appsignals::observe(
            "AWSSimpleSystemsManagement.GetParameter",
            &remote,
            extra,
            call,
            AwsCallError::outcome,
        )
        .await?;
        Ok(value)
    }

    async fn scan(
        &self,
        table: &str,
        filters: &[(&'static str, String)],
    ) -> anyhow::Result<Vec<Item>> {
        let access_key = self.access_key().await;
        let remote = appsignals::dynamodb_scan_remote(table, access_key.as_deref());
        let extra = vec![
            KeyValue::new("rpc.system", "aws-api"),
            KeyValue::new("rpc.service", "AmazonDynamoDBv2"),
            KeyValue::new("rpc.method", "Scan"),
            KeyValue::new(
                "aws.dynamodb.table_names",
                opentelemetry::Value::Array(
                    vec![opentelemetry::StringValue::from(table.to_string())].into(),
                ),
            ),
        ];
        let mut scan_filter = HashMap::new();
        for (name, value) in filters {
            let condition = Condition::builder()
                .comparison_operator(ComparisonOperator::Eq)
                .attribute_value_list(AttributeValue::S(value.clone()))
                .build()?;
            scan_filter.insert((*name).to_string(), condition);
        }
        let request = self
            .dynamodb
            .scan()
            .table_name(table)
            .set_scan_filter((!scan_filter.is_empty()).then_some(scan_filter));
        let call = async { request.send().await.map_err(AwsCallError::from_sdk) };
        let out = appsignals::observe(
            "DynamoDBv2.Scan",
            &remote,
            extra,
            call,
            AwsCallError::outcome,
        )
        .await?;
        // One page only, as the original reads it.
        Ok(out
            .items
            .unwrap_or_default()
            .iter()
            .map(|item| item.iter().map(|(k, v)| (k.clone(), to_attr(v))).collect())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_from_status() {
        let e = |status| AwsCallError {
            message: String::new(),
            status,
        };
        assert_eq!(e(Some(400)).outcome(), Outcome::Error);
        assert_eq!(e(Some(500)).outcome(), Outcome::Fault);
        assert_eq!(e(None).outcome(), Outcome::Fault);
    }

    #[test]
    fn attribute_values() {
        assert_eq!(to_attr(&AttributeValue::S("x".into())), Attr::S("x".into()));
        assert_eq!(to_attr(&AttributeValue::N("1".into())), Attr::Other);
    }
}
