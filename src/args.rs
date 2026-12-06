//! Lenient argument parsing helpers.
//!
//! The upstream Java server declared every tool parameter as a string, so
//! existing clients send `"true"`, `"5"` or `""` where a JSON bool or number
//! would be natural. These deserializers accept both forms and treat an empty
//! string as "not provided", while the JSON schema advertises the real type.

use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;

use crate::error::{Result, invalid};

/// Deserializes an optional bool from a JSON bool or a `"true"`/`"false"` string.
pub fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(b)),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "" => Ok(None),
            "true" | "yes" | "1" => Ok(Some(true)),
            "false" | "no" | "0" => Ok(Some(false)),
            other => Err(D::Error::custom(format!(
                "expected true or false, got {other:?}"
            ))),
        },
        Some(other) => Err(D::Error::custom(format!("expected a boolean, got {other}"))),
    }
}

/// Deserializes an optional signed integer from a JSON number or a numeric string.
pub fn opt_i64<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| D::Error::custom(format!("expected an integer, got {n}"))),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| D::Error::custom(format!("expected an integer, got {s:?}"))),
        Some(other) => Err(D::Error::custom(format!(
            "expected an integer, got {other}"
        ))),
    }
}

/// Deserializes an optional string, also accepting a JSON number (IDs are
/// sometimes sent unquoted).
pub fn opt_string<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(Value::Number(n)) => Ok(Some(n.to_string())),
        Some(other) => Err(D::Error::custom(format!("expected a string, got {other}"))),
    }
}

/// Deserializes a required string, also accepting a JSON number.
pub fn string<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    opt_string(d)?.ok_or_else(|| D::Error::custom("value is required"))
}

/// Returns the trimmed value when it is present and not blank.
pub fn given(value: Option<&String>) -> Option<&str> {
    value.map(|s| s.trim()).filter(|s| !s.is_empty())
}

/// Fails with `"<name> cannot be empty"` when a required string is blank.
pub fn required<'a>(value: &'a str, name: &str) -> Result<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(invalid(format!("{name} cannot be empty")))
    } else {
        Ok(trimmed)
    }
}

/// Checks that an optional integer lies within `min..=max`.
pub fn in_range(value: Option<i64>, name: &str, min: i64, max: i64) -> Result<Option<i64>> {
    match value {
        Some(v) if !(min..=max).contains(&v) => {
            Err(invalid(format!("{name} must be between {min} and {max}")))
        }
        other => Ok(other),
    }
}

/// Splits a comma-separated list, dropping blanks.
pub fn csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "opt_bool")]
        flag: Option<bool>,
        #[serde(default, deserialize_with = "opt_i64")]
        n: Option<i64>,
        #[serde(default, deserialize_with = "opt_string")]
        id: Option<String>,
    }

    fn probe(v: Value) -> Probe {
        serde_json::from_value(v).unwrap_or_else(|e| panic!("probe failed: {e}"))
    }

    #[test]
    fn accepts_native_and_string_forms() {
        let p = probe(serde_json::json!({"flag": "TRUE", "n": "42", "id": 123}));
        assert_eq!(p.flag, Some(true));
        assert_eq!(p.n, Some(42));
        assert_eq!(p.id.as_deref(), Some("123"));
        let p = probe(serde_json::json!({"flag": false, "n": -3}));
        assert_eq!(p.flag, Some(false));
        assert_eq!(p.n, Some(-3));
    }

    #[test]
    fn empty_and_missing_mean_none() {
        let p = probe(serde_json::json!({"flag": "", "n": " "}));
        assert_eq!((p.flag, p.n, p.id), (None, None, None));
    }

    #[test]
    fn rejects_garbage() {
        assert!(serde_json::from_value::<Probe>(serde_json::json!({"n": "abc"})).is_err());
        assert!(serde_json::from_value::<Probe>(serde_json::json!({"flag": "maybe"})).is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(csv(" a, ,b ,"), vec!["a", "b"]);
        assert!(required("  ", "x").is_err());
        assert!(in_range(Some(101), "count", 1, 100).is_err());
        assert_eq!(in_range(Some(5), "count", 1, 100).ok().flatten(), Some(5));
        assert_eq!(given(Some(&" ".to_owned())), None);
    }
}
