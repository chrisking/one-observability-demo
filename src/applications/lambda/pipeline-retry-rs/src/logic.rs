//! The parts of the handler that need no network: reading the event, picking failed stages and
//! counting consecutive failures. Error strings follow what Python/boto3 would say, roughly.

use aws_sdk_codepipeline::types::{PipelineExecutionSummary, StageState};
use serde_json::{json, Value};

/// The stage the function retries. Case-sensitive on purpose (known bug, kept).
pub const TARGET_STAGE: &str = "build";
/// 3 consecutive failed executions stop the retries (2 retries, 3 attempts in total).
pub const MAX_CONSECUTIVE_FAILURES: usize = 3;

/// The result for any handled error.
pub fn handled_error(message: &str) -> Value {
    json!({"statusCode": 500, "message": format!("Failed to retry: {message}")})
}

/// Python's type name for a JSON value, as `json.loads` would produce it.
fn py_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// `container[key]` with Python's semantics: KeyError or TypeError on anything but a dict.
fn subscript<'a>(container: &'a Value, key: &str) -> Result<&'a Value, String> {
    match container {
        Value::Object(map) => map.get(key).ok_or_else(|| format!("'{key}'")),
        Value::Array(_) => Err("list indices must be integers or slices, not str".into()),
        Value::String(_) => Err("string indices must be integers, not 'str'".into()),
        other => Err(format!("'{}' object is not subscriptable", py_type(other))),
    }
}

/// Reads `detail.pipeline` and `detail.execution-id`, then checks them as boto3 does before it
/// makes any call: both must be strings, and the pipeline name must not be empty.
pub fn parse_event(event: &Value) -> Result<(String, String), String> {
    let detail = subscript(event, "detail")?;
    let pipeline = subscript(detail, "pipeline")?;
    let execution = subscript(detail, "execution-id")?;

    let mut problems = Vec::new();
    match pipeline {
        Value::String(s) if s.is_empty() => problems.push(
            "Invalid length for parameter pipelineName, value: 0, valid min length: 1".to_string(),
        ),
        Value::String(_) => {}
        other => problems.push(format!(
            "Invalid type for parameter pipelineName, value: {other}, type: <class '{}'>, valid types: <class 'str'>",
            py_type(other)
        )),
    }
    if !execution.is_string() {
        problems.push(format!(
            "Invalid type for parameter pipelineExecutionId, value: {execution}, type: <class '{}'>, valid types: <class 'str'>",
            py_type(execution)
        ));
    }
    if !problems.is_empty() {
        return Err(format!(
            "Parameter validation failed:\n{}",
            problems.join("\n")
        ));
    }
    match (pipeline, execution) {
        (Value::String(p), Value::String(e)) => Ok((p.clone(), e.clone())),
        _ => unreachable!("both checked to be strings above"),
    }
}

/// Names of the stages whose latest execution failed, in pipeline order.
pub fn failed_stages(stages: &[StageState]) -> Result<Vec<String>, String> {
    let mut failed = Vec::new();
    for stage in stages {
        let status = stage.latest_execution().map(|e| e.status().as_str());
        if status == Some("Failed") {
            let name = stage
                .stage_name()
                .ok_or_else(|| "'stageName'".to_string())?;
            failed.push(name.to_string());
        }
    }
    Ok(failed)
}

/// Consecutive `Failed` executions, newest first, stopping at the first one that did not fail.
pub fn count_recent_failures(summaries: &[PipelineExecutionSummary]) -> Result<usize, String> {
    let mut count = 0;
    for summary in summaries {
        let status = summary.status().ok_or_else(|| "'status'".to_string())?;
        if status.as_str() == "Failed" {
            count += 1;
        } else {
            break;
        }
    }
    Ok(count)
}

/// The host of an `http(s)://host[:port][/path]` URL, without brackets for IPv6 literals.
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next()?
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_string())
}

/// `NO_PROXY` with `host` added, or `None` if it is already listed (or everything bypasses).
pub fn no_proxy_with(current: &str, host: &str) -> Option<String> {
    let listed = current
        .split(',')
        .map(str::trim)
        .any(|e| e == "*" || e.eq_ignore_ascii_case(host));
    if listed {
        return None;
    }
    Some(if current.trim().is_empty() {
        host.to_string()
    } else {
        format!("{current},{host}")
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn url_hosts() {
        assert_eq!(
            url_host("http://codepipeline-fake:8080").as_deref(),
            Some("codepipeline-fake")
        );
        assert_eq!(
            url_host("https://example.com/x?y").as_deref(),
            Some("example.com")
        );
        assert_eq!(url_host("http://[::1]:8080/").as_deref(), Some("::1"));
        assert_eq!(url_host("http://u:p@h:1").as_deref(), Some("h"));
        assert_eq!(url_host("http://"), None);
    }

    #[test]
    fn no_proxy_additions() {
        assert_eq!(no_proxy_with("", "h").as_deref(), Some("h"));
        assert_eq!(no_proxy_with("a,b", "h").as_deref(), Some("a,b,h"));
        assert_eq!(no_proxy_with("a, h", "h"), None);
        assert_eq!(no_proxy_with("*", "h"), None);
    }

    use super::*;
    use aws_sdk_codepipeline::types::{
        PipelineExecutionStatus, StageExecution, StageExecutionStatus,
    };

    fn stage(name: &str, status: Option<&str>) -> StageState {
        let mut b = StageState::builder().stage_name(name);
        if let Some(s) = status {
            b = b.latest_execution(
                StageExecution::builder()
                    .pipeline_execution_id("00000000-0000-0000-0000-000000000000")
                    .status(StageExecutionStatus::from(s))
                    .build()
                    .unwrap(),
            );
        }
        b.build()
    }

    fn history(statuses: &[&str]) -> Vec<PipelineExecutionSummary> {
        statuses
            .iter()
            .map(|s| {
                PipelineExecutionSummary::builder()
                    .status(PipelineExecutionStatus::from(*s))
                    .build()
            })
            .collect()
    }

    #[test]
    fn parses_a_good_event_ignoring_other_fields() {
        let ev = json!({"detail": {"pipeline": "p", "execution-id": "e", "stage": "Deploy"}});
        assert_eq!(parse_event(&ev).unwrap(), ("p".into(), "e".into()));
    }

    #[test]
    fn malformed_events_are_errors() {
        for ev in [
            json!(null),
            json!([]),
            json!("x"),
            json!(7),
            json!({}),
            json!({"detail": null}),
            json!({"detail": {}}),
            json!({"detail": {"execution-id": "e"}}),
            json!({"detail": {"pipeline": "p"}}),
            json!({"detail": {"pipeline": "p", "execution-id": null}}),
            json!({"detail": {"pipeline": "p", "execution-id": 5}}),
            json!({"detail": {"pipeline": null, "execution-id": "e"}}),
            json!({"detail": {"pipeline": {}, "execution-id": "e"}}),
            json!({"detail": {"pipeline": "", "execution-id": "e"}}),
        ] {
            assert!(parse_event(&ev).is_err(), "{ev}");
        }
    }

    #[test]
    fn python_like_messages() {
        assert_eq!(parse_event(&json!({})).unwrap_err(), "'detail'");
        assert_eq!(
            parse_event(&json!(null)).unwrap_err(),
            "'NoneType' object is not subscriptable"
        );
        assert!(
            parse_event(&json!({"detail": {"pipeline": 5, "execution-id": "e"}}))
                .unwrap_err()
                .starts_with(
                    "Parameter validation failed:\nInvalid type for parameter pipelineName"
                )
        );
    }

    #[test]
    fn handled_error_shape() {
        let v = handled_error("boom");
        assert_eq!(
            v,
            json!({"statusCode": 500, "message": "Failed to retry: boom"})
        );
    }

    #[test]
    fn failed_stages_only_counts_failed() {
        let stages = [
            stage("Source", Some("Failed")),
            stage("lint", None),
            stage("build", Some("Failed")),
            stage("Deploy", Some("InProgress")),
            stage("Build", Some("Stopped")),
        ];
        assert_eq!(failed_stages(&stages).unwrap(), vec!["Source", "build"]);
        assert!(failed_stages(&[]).unwrap().is_empty());
    }

    #[test]
    fn stage_name_is_case_sensitive() {
        let failed = failed_stages(&[stage("Build", Some("Failed"))]).unwrap();
        assert!(!failed.iter().any(|s| s == TARGET_STAGE));
    }

    #[test]
    fn counts_consecutive_failures_from_newest() {
        assert_eq!(count_recent_failures(&history(&[])).unwrap(), 0);
        assert_eq!(
            count_recent_failures(&history(&["Failed", "Failed", "Succeeded"])).unwrap(),
            2
        );
        assert_eq!(
            count_recent_failures(&history(&["Failed"; 10])).unwrap(),
            10
        );
        assert_eq!(
            count_recent_failures(&history(&["Failed", "Failed", "Succeeded", "Failed"])).unwrap(),
            2
        );
        assert_eq!(
            count_recent_failures(&history(&["InProgress", "Failed", "Failed", "Failed"])).unwrap(),
            0
        );
    }

    #[test]
    fn missing_status_is_an_error() {
        let s = [PipelineExecutionSummary::builder().build()];
        assert_eq!(count_recent_failures(&s).unwrap_err(), "'status'");
    }
}
