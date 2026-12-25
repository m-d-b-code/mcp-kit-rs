//! Tool arguments, parsed whole before a tool runs: types, bounds and unknown fields are checked
//! from one declaration that also writes the JSON Schema the model sees (schemars reads the
//! `#[garde]` bounds). A refusal reaches the model as text with `isError`, not as a protocol error.

use std::borrow::Cow;
use std::fmt;

use garde::Validate;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use serde_json::Value;

/// Never fails to deserialize: what `T` makes of the arguments, or why it refused them.
#[derive(Debug)]
pub struct Args<T>(Result<T, String>);

/// Why the arguments were refused, ready to be read by the model. A server turns it into its own
/// error with a `From`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Arguments refusés : {}", self.0)
    }
}

impl std::error::Error for Refused {}

impl<T> Args<T> {
    /// `E` is the server's own error, or `Refused` itself.
    pub fn parsed<E: From<Refused>>(self) -> Result<T, E> {
        self.0.map_err(|why| E::from(Refused(why)))
    }
}

impl<'de, T> Deserialize<'de> for Args<T>
where
    T: DeserializeOwned + Validate<Context = ()>,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let parsed = serde_json::from_value::<T>(value)
            .map_err(|err| err.to_string())
            .and_then(|args| {
                args.validate()
                    .map(|()| args)
                    .map_err(|report| report.to_string().trim().replace('\n', " ; "))
            });
        Ok(Self(parsed))
    }
}

// The schema is `T`'s: the wrapper only changes how a refusal is told.
impl<T: JsonSchema> JsonSchema for Args<T> {
    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn schema_id() -> Cow<'static, str> {
        T::schema_id()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }

    fn inline_schema() -> bool {
        T::inline_schema()
    }
}

/// A string as zod's `.trim()` reads it: trimmed before its bounds are checked.
pub fn trimmed<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    String::deserialize(deserializer).map(|s| s.trim().to_owned())
}

/// The same, for an optional field (with `#[serde(default)]`).
pub fn trimmed_opt<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer).map(|s| s.map(|s| s.trim().to_owned()))
}

/// `null` kept apart from an absent field: `Some(None)` empties, `None` leaves as it is.
pub fn nullable<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Serde reads a `null` field as an absent one; the schema the model reads offers only absence,
/// except on a field marked `x-null`, where `null` would have a meaning of its own. The Rust
/// integer width (`format: uint8`) goes too: the bounds already say it, and Node has none.
pub fn absent_is_not_null(schema: &mut Schema) {
    let Some(properties) = schema
        .as_object_mut()
        .and_then(|s| s.get_mut("properties"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for property in properties.values_mut() {
        let Some(property) = property.as_object_mut() else {
            continue;
        };
        if property.get("default") == Some(&Value::Null) {
            property.remove("default");
        }
        property.remove("format");
        if property.remove("x-null").is_some() {
            continue;
        }
        if let Some(Value::Array(types)) = property.get_mut("type") {
            types.retain(|t| t != "null");
            if let [only] = types.as_slice() {
                let only = only.clone();
                property.insert("type".to_owned(), only);
            }
        }
        if let Some(Value::Array(values)) = property.get_mut("enum") {
            values.retain(|v| !v.is_null());
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Debug, Deserialize, JsonSchema, Validate)]
    #[serde(deny_unknown_fields)]
    #[schemars(transform = absent_is_not_null)]
    struct Note {
        #[serde(deserialize_with = "trimmed")]
        #[garde(length(min = 1))]
        name: String,
        #[serde(default)]
        #[garde(range(max = 5))]
        stars: Option<u8>,
        #[serde(default, deserialize_with = "nullable")]
        #[schemars(extend("x-null" = true))]
        #[garde(skip)]
        #[expect(clippy::option_option, reason = "what `nullable` is for")]
        place: Option<Option<String>>,
    }

    fn parse(value: Value) -> Result<Note, Refused> {
        serde_json::from_value::<Args<Note>>(value)
            .unwrap()
            .parsed()
    }

    #[test]
    fn a_refusal_is_text_rather_than_a_failure() {
        for bad in [
            json!({ "name": "  " }),
            json!({ "name": "a", "stars": 9 }),
            json!({ "name": "a", "other": 1 }),
            json!({}),
        ] {
            let why = parse(bad).unwrap_err().to_string();
            assert!(why.starts_with("Arguments refusés : "), "{why}");
        }
    }

    #[test]
    fn tells_an_absent_field_from_a_null_one() {
        let kept = parse(json!({ "name": " a " })).unwrap();
        assert_eq!(
            (kept.name.as_str(), kept.stars, kept.place),
            ("a", None, None)
        );
        let emptied = parse(json!({ "name": "a", "place": null })).unwrap();
        assert_eq!(emptied.place, Some(None));
    }

    #[test]
    fn the_schema_offers_absence_not_null_unless_null_means_something() {
        let schema = serde_json::to_value(schemars::schema_for!(Note)).unwrap();
        let of = |name: &str| &schema["properties"][name];
        assert_eq!(of("stars")["type"], "integer");
        assert!(of("stars").get("format").is_none());
        assert_eq!(of("place")["type"], json!(["string", "null"]));
        assert!(of("place").get("x-null").is_none());
    }
}
