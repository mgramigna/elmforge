//! Reading tagged nodes for the test-only `deserialize` feature.
//!
//! serde's derived internally tagged enums buffer each object before choosing a variant, and the
//! buffer turns numbers into `f64`/`u64`. That would lose a `Decimal`'s digits (`5.50` reads back
//! as `5.5`). So the generated enums capture each node as raw JSON, read only its `type`, and then
//! parse the chosen struct from the raw text, with the recursion limit off at every level.

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

/// One ELM object, held as raw JSON together with its `type`, if it has one.
pub(crate) struct Tagged {
    raw: Box<RawValue>,
    tag: Option<String>,
}

#[derive(Deserialize)]
struct TagOnly {
    #[serde(rename = "type")]
    tag: Option<String>,
}

impl Tagged {
    pub(crate) fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        let TagOnly { tag } = parse(&raw).map_err(D::Error::custom)?;
        Ok(Self { raw, tag })
    }

    pub(crate) fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }

    pub(crate) fn parse<T: DeserializeOwned, E: serde::de::Error>(&self) -> Result<T, E> {
        parse(&self.raw).map_err(E::custom)
    }
}

/// The error for a node whose `type` is missing or names no variant of the slot's type.
pub(crate) fn unknown<E: serde::de::Error>(
    tag: Option<&str>,
    expected: &'static [&'static str],
) -> E {
    match tag {
        Some(tag) => E::unknown_variant(tag, expected),
        None => E::missing_field("type"),
    }
}

/// Parses `json` with no recursion limit: real ELM nests deeper than `serde_json`'s default 128.
pub(crate) fn parse<T: DeserializeOwned>(json: &RawValue) -> Result<T, serde_json::Error> {
    from_str(json.get())
}

pub(crate) fn from_str<T: DeserializeOwned>(json: &str) -> Result<T, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_str(json);
    deserializer.disable_recursion_limit();
    let value = T::deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}
