//! Turning the API Gateway request body into the DynamoDB update, as `index.js` does.
//!
//! The original runs `JSON.parse(event.body)`, reads `payload.petavailability`, `payload.pettype`
//! and `payload.petid`, and sends them to DynamoDB through the document client. Everything that
//! makes the original throw (before or at DynamoDB) is an [`InvalidRequest`] here, so the
//! invocation fails with an error and nothing is written.

use serde_json::Value;
use thiserror::Error;

/// The update to apply: `SET availability = :r` on the `(pettype, petid)` item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusUpdate {
    pub pettype: String,
    pub petid: String,
    /// `"yes"` or `"no"`.
    pub availability: &'static str,
}

/// Why a request body cannot be turned into an update. Each case fails the invocation, as the
/// original does (with `SyntaxError`, `TypeError` or a DynamoDB `ValidationException`).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum InvalidRequest {
    #[error("request has no body")]
    MissingBody,
    #[error("request body is not valid JSON: {0}")]
    NotJson(String),
    #[error("request body is not a JSON object")]
    NotAnObject,
    #[error("key attribute {0} is missing")]
    MissingKey(&'static str),
    #[error("key attribute {0} must be a string")]
    KeyNotString(&'static str),
    #[error("key attribute {0} cannot be an empty string")]
    EmptyKey(&'static str),
}

/// `"yes"` if `petavailability` is present at all (any value, even null, "", "no" or false),
/// `"no"` if absent: the original tests `payload.petavailability === undefined`.
pub fn availability(payload: &serde_json::Map<String, Value>) -> &'static str {
    if payload.contains_key("petavailability") {
        "yes"
    } else {
        "no"
    }
}

fn key(
    payload: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<String, InvalidRequest> {
    match payload.get(name) {
        None => Err(InvalidRequest::MissingKey(name)),
        Some(Value::String(s)) if s.is_empty() => Err(InvalidRequest::EmptyKey(name)),
        Some(Value::String(s)) => Ok(s.clone()),
        // The table's key attributes are strings; DynamoDB rejects any other type (and the
        // document client cannot even marshal an undefined one).
        Some(_) => Err(InvalidRequest::KeyNotString(name)),
    }
}

/// Parse the proxy event's body into the update. Key values are kept exactly as sent.
pub fn parse_body(body: Option<&str>) -> Result<StatusUpdate, InvalidRequest> {
    let body = body.ok_or(InvalidRequest::MissingBody)?;
    let value: Value =
        serde_json::from_str(body).map_err(|e| InvalidRequest::NotJson(e.to_string()))?;
    let Value::Object(payload) = value else {
        return Err(InvalidRequest::NotAnObject);
    };
    let availability = availability(&payload);
    Ok(StatusUpdate {
        pettype: key(&payload, "pettype")?,
        petid: key(&payload, "petid")?,
        availability,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(body: &str) -> StatusUpdate {
        parse_body(Some(body)).expect("valid body")
    }

    #[test]
    fn absent_petavailability_means_adopted() {
        let u = ok(r#"{"petid":"001","pettype":"puppy"}"#);
        assert_eq!(
            u,
            StatusUpdate {
                pettype: "puppy".into(),
                petid: "001".into(),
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
        assert_eq!(u.pettype, " Puppy ");
        assert_eq!(u.petid, " ABC ");
    }

    #[test]
    fn missing_body_fails() {
        assert_eq!(parse_body(None), Err(InvalidRequest::MissingBody));
    }

    #[test]
    fn non_json_bodies_fail() {
        for b in ["", "{", "petid=1&pettype=puppy"] {
            assert!(
                matches!(parse_body(Some(b)), Err(InvalidRequest::NotJson(_))),
                "{b}"
            );
        }
    }

    #[test]
    fn non_object_json_fails() {
        for b in ["null", "[]", r#""puppy""#, "42", "true"] {
            assert_eq!(parse_body(Some(b)), Err(InvalidRequest::NotAnObject), "{b}");
        }
    }

    #[test]
    fn missing_empty_or_non_string_keys_fail() {
        assert_eq!(
            parse_body(Some("{}")),
            Err(InvalidRequest::MissingKey("pettype"))
        );
        assert_eq!(
            parse_body(Some(r#"{"petid":"1"}"#)),
            Err(InvalidRequest::MissingKey("pettype"))
        );
        assert_eq!(
            parse_body(Some(r#"{"pettype":"puppy"}"#)),
            Err(InvalidRequest::MissingKey("petid"))
        );
        assert_eq!(
            parse_body(Some(r#"{"pettype":"","petid":"1"}"#)),
            Err(InvalidRequest::EmptyKey("pettype"))
        );
        assert_eq!(
            parse_body(Some(r#"{"pettype":"puppy","petid":""}"#)),
            Err(InvalidRequest::EmptyKey("petid"))
        );
        for v in ["12", "null", "true", "{}", "[]"] {
            assert_eq!(
                parse_body(Some(&format!(r#"{{"pettype":"puppy","petid":{v}}}"#))),
                Err(InvalidRequest::KeyNotString("petid")),
                "{v}"
            );
        }
    }

    #[test]
    fn duplicate_keys_take_the_last_value_like_json_parse() {
        let u = ok(r#"{"petid":"1","petid":"2","pettype":"kitten"}"#);
        assert_eq!(u.petid, "2");
    }
}
