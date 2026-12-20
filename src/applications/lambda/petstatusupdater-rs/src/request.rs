//! Turning the API Gateway request body into the DynamoDB update, as `index.js` does.
//!
//! The original runs `JSON.parse(event.body)`, reads `payload.petavailability`, `payload.pettype`
//! and `payload.petid`, and sends them to DynamoDB through the document client. Only a body that
//! is not JSON, or a null payload, fails before the call; every other body reaches DynamoDB,
//! which rejects keys it does not accept.

use aws_sdk_dynamodb::types::AttributeValue;
use serde_json::Value;
use thiserror::Error;

/// The update to apply: `SET availability = :r` on the `(pettype, petid)` item. A key that the
/// payload lacks is `None` (the document client omits undefined values); DynamoDB rejects it.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusUpdate {
    pub pettype: Option<AttributeValue>,
    pub petid: Option<AttributeValue>,
    /// `"yes"` or `"no"`.
    pub availability: &'static str,
}

/// Why a request body fails before DynamoDB is called, as in the original (`SyntaxError` from
/// `JSON.parse`, `TypeError` reading a property of `null`).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InvalidRequest {
    #[error("request has no body")]
    MissingBody,
    #[error("request body is not valid JSON: {0}")]
    NotJson(String),
    #[error("Cannot read properties of null")]
    NullPayload,
}

/// `"yes"` if `petavailability` is present at all (any value, even null, "", "no" or false),
/// `"no"` if absent: the original tests `payload.petavailability === undefined`.
pub fn availability(payload: &Value) -> &'static str {
    match payload.get("petavailability") {
        Some(_) => "yes",
        None => "no",
    }
}

/// Marshals a JSON value as lib-dynamodb does.
fn to_attribute(value: &Value) -> AttributeValue {
    match value {
        Value::Null => AttributeValue::Null(true),
        Value::Bool(b) => AttributeValue::Bool(*b),
        Value::Number(n) => AttributeValue::N(n.to_string()),
        Value::String(s) => AttributeValue::S(s.clone()),
        Value::Array(a) => AttributeValue::L(a.iter().map(to_attribute).collect()),
        Value::Object(o) => AttributeValue::M(
            o.iter()
                .map(|(k, v)| (k.clone(), to_attribute(v)))
                .collect(),
        ),
    }
}

/// Parse the proxy event's body into the update. Key values are kept exactly as sent.
pub fn parse_body(body: Option<&str>) -> Result<StatusUpdate, InvalidRequest> {
    let body = body.ok_or(InvalidRequest::MissingBody)?;
    let payload: Value =
        serde_json::from_str(body).map_err(|e| InvalidRequest::NotJson(e.to_string()))?;
    if payload.is_null() {
        return Err(InvalidRequest::NullPayload);
    }
    // Property reads on arrays and scalars give undefined, which `get` models as None.
    Ok(StatusUpdate {
        pettype: payload.get("pettype").map(to_attribute),
        petid: payload.get("petid").map(to_attribute),
        availability: availability(&payload),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(body: &str) -> StatusUpdate {
        parse_body(Some(body)).expect("valid body")
    }

    fn s(v: &str) -> Option<AttributeValue> {
        Some(AttributeValue::S(v.to_string()))
    }

    #[test]
    fn absent_petavailability_means_adopted() {
        let u = ok(r#"{"petid":"001","pettype":"puppy"}"#);
        assert_eq!(
            u,
            StatusUpdate {
                pettype: s("puppy"),
                petid: s("001"),
                availability: "no"
            }
        );
    }

    #[test]
    fn present_petavailability_means_available_whatever_its_value() {
        for v in [
            r#""yes""#, r#""no""#, r#""""#, "null", "false", "0", "{}", "[]",
        ] {
            let u = ok(&format!(
                r#"{{"petid":"1","pettype":"bunny","petavailability":{v}}}"#
            ));
            assert_eq!(u.availability, "yes", "value {v}");
        }
    }

    #[test]
    fn keys_are_kept_exactly_as_sent() {
        let u = ok(r#"{"petid":" ABC ","pettype":" Puppy ","userid":"u1","extra":{"a":1}}"#);
        assert_eq!(u.pettype, s(" Puppy "));
        assert_eq!(u.petid, s(" ABC "));
    }

    #[test]
    fn missing_body_and_non_json_fail() {
        assert_eq!(parse_body(None), Err(InvalidRequest::MissingBody));
        for b in ["", "{", "petid=1&pettype=puppy"] {
            assert!(
                matches!(parse_body(Some(b)), Err(InvalidRequest::NotJson(_))),
                "{b}"
            );
        }
    }

    #[test]
    fn null_payload_fails_locally() {
        assert_eq!(parse_body(Some("null")), Err(InvalidRequest::NullPayload));
    }

    #[test]
    fn other_payloads_go_to_dynamodb_with_marshalled_keys() {
        for b in ["[]", r#""puppy""#, "42", "true"] {
            let u = ok(b);
            assert_eq!((u.pettype, u.petid, u.availability), (None, None, "no"));
        }
        let u = ok(r#"{"pettype":"puppy"}"#);
        assert_eq!((u.pettype, u.petid), (s("puppy"), None));
        let u = ok(r#"{"pettype":"","petid":12}"#);
        assert_eq!(u.pettype, s(""));
        assert_eq!(u.petid, Some(AttributeValue::N("12".into())));
        let u = ok(r#"{"pettype":null,"petid":true}"#);
        assert_eq!(u.pettype, Some(AttributeValue::Null(true)));
        assert_eq!(u.petid, Some(AttributeValue::Bool(true)));
        let u = ok(r#"{"pettype":{"a":["x"]},"petid":[]}"#);
        assert_eq!(
            u.pettype,
            Some(AttributeValue::M(
                [(
                    "a".to_string(),
                    AttributeValue::L(vec![AttributeValue::S("x".into())])
                )]
                .into()
            ))
        );
        assert_eq!(u.petid, Some(AttributeValue::L(vec![])));
    }

    #[test]
    fn duplicate_keys_take_the_last_value_like_json_parse() {
        let u = ok(r#"{"petid":"1","petid":"2","pettype":"kitten"}"#);
        assert_eq!(u.petid, s("2"));
    }
}
