//! Strict JSON decoding for native editor, library and language requests.

use crate::{ApiError, Result};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub(crate) type Object = Map<String, Value>;

pub(crate) fn object(body: &[u8]) -> Result<Object> {
    let Strict(value) = serde_json::from_slice(body)
        .map_err(|_| ApiError(400, "Expected valid UTF-8 JSON with unique fields."))?;
    match value {
        Value::Object(value) => Ok(value),
        _ => Err(ApiError(400, "Expected a JSON object.")),
    }
}

struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        de.deserialize_any(StrictVisitor).map(Self)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON with unique object fields")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> std::result::Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_unit<E: de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(Strict(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some((key, Strict(value))) = map.next_entry()? {
            if fields.insert(key, value).is_some() {
                return Err(de::Error::custom("duplicate JSON field"));
            }
        }
        Ok(Value::Object(fields))
    }
}

pub(crate) fn fields(payload: &Object, required: &[&str], optional: &[&str]) -> Result<()> {
    if required.iter().all(|key| payload.contains_key(*key))
        && payload
            .keys()
            .all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
    {
        Ok(())
    } else {
        Err(ApiError(400, "Unexpected request fields."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_nested_fields_and_non_json_numbers() {
        assert!(object(br#"{"x":[{"y":0,"\u0079":1}]}"#).is_err());
        assert!(object(br#"{"x":NaN}"#).is_err());
        assert!(object(br#"{"x":[{"y":0,"z":null}]}"#).is_ok());
    }
}
