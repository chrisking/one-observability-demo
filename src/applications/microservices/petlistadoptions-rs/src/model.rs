//! Response models and the pure transformation logic of `GET /api/adoptionlist/`.

use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use serde::Serialize;
use serde_json::Value;

/// One row of the adoption query (`_get_latest_adoptions` in the original).
#[derive(Debug, Clone, PartialEq)]
pub struct AdoptionRow {
    pub pet_id: String,
    pub transaction_id: Option<String>,
    pub adoption_date: Option<String>,
    pub user_id: Option<String>,
    pub user_name: Option<String>,
    pub user_email: Option<String>,
    pub name_length: Option<i32>,
    pub email_lower: Option<String>,
}

/// The response item. Field order follows the original's pydantic model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Adoption {
    pub transactionid: Option<String>,
    pub adoptiondate: Option<String>,
    pub availability: Option<String>,
    pub cuteness_rate: Option<String>,
    pub petcolor: Option<String>,
    pub petid: Option<String>,
    pub pettype: Option<String>,
    pub peturl: Option<String>,
    pub price: Option<String>,
    pub user_id: Option<String>,
    pub user_name: Option<String>,
    pub user_email: Option<String>,
    pub name_length: Option<i32>,
    pub email_lower: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum EnrichError {
    #[error("pet search result for pet {pet_id} is not iterable: {kind}")]
    Iterate { pet_id: String, kind: &'static str },
    #[error("pet search result item for pet {pet_id} is not an object: {kind}")]
    ItemType { pet_id: String, kind: &'static str },
    #[error("1 validation error for Adoption\n{field}\n  Input should be a valid string [type=string_type, input_value={value}]")]
    FieldType { field: &'static str, value: String },
}

fn kind(v: &Value) -> &'static str {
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

/// Python's `datetime.isoformat()`: microseconds only when non-zero, offset as `+HH:MM`.
pub fn python_isoformat(dt: &DateTime<FixedOffset>) -> String {
    let mut s = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    );
    let micros = dt.nanosecond() / 1_000;
    if micros != 0 {
        s.push_str(&format!(".{micros:06}"));
    }
    let offset = dt.offset().local_minus_utc();
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.abs();
    let (h, m, sec) = (offset / 3600, (offset % 3600) / 60, offset % 60);
    s.push_str(&format!("{sign}{h:02}:{m:02}"));
    if sec != 0 {
        s.push_str(&format!(":{sec:02}"));
    }
    s
}

/// `pet.get(field, "")` validated as `str | None` (pydantic, lax mode: no number coercion).
fn pet_field(
    pet: &serde_json::Map<String, Value>,
    field: &'static str,
) -> Result<Option<String>, EnrichError> {
    match pet.get(field) {
        None => Ok(Some(String::new())),
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(EnrichError::FieldType {
            field,
            value: other.to_string(),
        }),
    }
}

/// Combine one adoption row with the petsearch result for its pet, the way the original's
/// `for pet in pet_info` loop does. Each pet in the result yields one item; an empty result
/// drops the adoption. Results Python could not iterate as a list of dicts are errors.
pub fn enrich(row: &AdoptionRow, pet_info: &Value) -> Result<Vec<Adoption>, EnrichError> {
    let pets: Vec<&Value> = match pet_info {
        Value::Array(items) => items.iter().collect(),
        // Iterating a dict yields its keys (strings, which have no .get); empty is a no-op.
        Value::Object(m) if m.is_empty() => Vec::new(),
        Value::Object(_) => {
            return Err(EnrichError::ItemType {
                pet_id: row.pet_id.clone(),
                kind: "str",
            })
        }
        Value::String(s) if s.is_empty() => Vec::new(),
        Value::String(_) => {
            return Err(EnrichError::ItemType {
                pet_id: row.pet_id.clone(),
                kind: "str",
            })
        }
        other => {
            return Err(EnrichError::Iterate {
                pet_id: row.pet_id.clone(),
                kind: kind(other),
            })
        }
    };

    let mut out = Vec::with_capacity(pets.len());
    for pet in pets {
        let Value::Object(pet) = pet else {
            return Err(EnrichError::ItemType {
                pet_id: row.pet_id.clone(),
                kind: kind(pet),
            });
        };
        out.push(Adoption {
            transactionid: row.transaction_id.clone(),
            adoptiondate: row.adoption_date.clone(),
            availability: pet_field(pet, "availability")?,
            cuteness_rate: pet_field(pet, "cuteness_rate")?,
            petcolor: pet_field(pet, "petcolor")?,
            petid: pet_field(pet, "petid")?,
            pettype: pet_field(pet, "pettype")?,
            peturl: pet_field(pet, "peturl")?,
            price: pet_field(pet, "price")?,
            user_id: row.user_id.clone(),
            user_name: row.user_name.clone(),
            user_email: row.user_email.clone(),
            name_length: row.name_length,
            email_lower: row.email_lower.clone(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn row() -> AdoptionRow {
        AdoptionRow {
            pet_id: "001".into(),
            transaction_id: Some("78d37e3a-6685-40f4-8b9d-4f4e7f96bffa".into()),
            adoption_date: Some("2026-12-05T20:57:00+00:00".into()),
            user_id: Some("user0004".into()),
            user_name: Some("Ivan Nguyen".into()),
            user_email: Some("Ivan.user0004@Example.test".into()),
            name_length: Some(11),
            email_lower: Some("ivan.user0004@example.test".into()),
        }
    }

    #[test]
    fn isoformat_whole_seconds_utc() {
        let dt = FixedOffset::east_opt(0)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 5, 20, 57, 0)
            .unwrap();
        assert_eq!(python_isoformat(&dt), "2026-12-05T20:57:00+00:00");
    }

    #[test]
    fn isoformat_microseconds_and_negative_offset() {
        let dt = FixedOffset::west_opt(5 * 3600 + 30 * 60)
            .unwrap()
            .with_ymd_and_hms(999, 1, 2, 3, 4, 5)
            .unwrap()
            + chrono::Duration::microseconds(1200);
        assert_eq!(python_isoformat(&dt), "0999-01-02T03:04:05.001200-05:30");
    }

    #[test]
    fn enrich_builds_one_item_per_pet_with_14_fields() {
        let pets = json!([{
            "petid": "001", "availability": "yes", "cuteness_rate": "5", "petcolor": "black",
            "pettype": "puppy", "price": "89", "peturl": "https://images.petstore.local/puppies/p9.jpg"
        }, {"petid": "001b"}]);
        let items = enrich(&row(), &pets).unwrap();
        assert_eq!(items.len(), 2);
        let v = serde_json::to_value(&items[0]).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 14);
        assert_eq!(v["price"], "89");
        assert_eq!(v["name_length"], 11);
        // Missing keys default to "" (pet.get(key, "")).
        assert_eq!(items[1].availability.as_deref(), Some(""));
        assert_eq!(items[1].petid.as_deref(), Some("001b"));
    }

    #[test]
    fn enrich_serializes_in_model_field_order() {
        let items = enrich(&row(), &json!([{}])).unwrap();
        let s = serde_json::to_string(&items[0]).unwrap();
        assert!(s.starts_with("{\"transactionid\":"));
        assert!(s.ends_with("\"email_lower\":\"ivan.user0004@example.test\"}"));
    }

    #[test]
    fn enrich_empty_results_drop_the_adoption() {
        assert!(enrich(&row(), &json!([])).unwrap().is_empty());
        assert!(enrich(&row(), &json!({})).unwrap().is_empty());
        assert!(enrich(&row(), &json!("")).unwrap().is_empty());
    }

    #[test]
    fn enrich_null_passes_through_but_numbers_are_rejected() {
        let items = enrich(&row(), &json!([{"price": null}])).unwrap();
        assert_eq!(items[0].price, None);
        assert!(matches!(
            enrich(&row(), &json!([{"price": 89}])),
            Err(EnrichError::FieldType { field: "price", .. })
        ));
    }

    #[test]
    fn enrich_rejects_what_python_cannot_iterate() {
        assert!(enrich(&row(), &json!({"petid": "001"})).is_err());
        assert!(enrich(&row(), &json!(5)).is_err());
        assert!(enrich(&row(), &json!(null)).is_err());
        assert!(enrich(&row(), &json!(["x"])).is_err());
    }
}
