use std::fmt;
use std::str::FromStr;

use serde::ser::Error as _;
use serde::{Serialize, Serializer};
use serde_json::value::RawValue;

/// An exact decimal number, held as canonical plain text (ADR 0005).
///
/// Canonical text is what the translator's `BigDecimal.toPlainString()` gives for a CQL decimal
/// literal: an optional `-`, integer digits with leading zeros stripped, and the fractional digits
/// exactly as written. So `007.50` becomes `7.50`, and `-0.0` becomes `0.0`, since `BigDecimal` has
/// no negative zero. It is written as a bare JSON number, digits unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decimal(String);

/// The text given to [`Decimal::from_str`] is not a plain decimal number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseDecimalError;

impl fmt::Display for ParseDecimalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected digits with an optional sign and fractional part")
    }
}

impl std::error::Error for ParseDecimalError {}

impl Decimal {
    /// The canonical text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Decimal {
    type Err = ParseDecimalError;

    /// Accepts `-?[0-9]+(\.[0-9]+)?` and canonicalizes it.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (negative, unsigned) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (integer, fraction) = match unsigned.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (unsigned, None),
        };
        let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !all_digits(integer) || !fraction.is_none_or(all_digits) {
            return Err(ParseDecimalError);
        }
        let integer = match integer.trim_start_matches('0') {
            "" => "0",
            digits => digits,
        };
        let is_zero = integer == "0" && fraction.is_none_or(|f| f.bytes().all(|b| b == b'0'));
        let mut canonical = String::with_capacity(text.len());
        if negative && !is_zero {
            canonical.push('-');
        }
        canonical.push_str(integer);
        if let Some(fraction) = fraction {
            canonical.push('.');
            canonical.push_str(fraction);
        }
        Ok(Self(canonical))
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Decimal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Canonical text is always a valid JSON number, so this never fails in practice.
        RawValue::from_string(self.0.clone())
            .map_err(S::Error::custom)?
            .serialize(serializer)
    }
}

#[cfg(feature = "deserialize")]
impl<'de> serde::Deserialize<'de> for Decimal {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(deserializer)?;
        raw.get().parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::Decimal;

    fn canonical(text: &str) -> String {
        text.parse::<Decimal>().unwrap().to_string()
    }

    #[test]
    fn keeps_scale_and_strips_leading_zeros() {
        assert_eq!(canonical("5"), "5");
        assert_eq!(canonical("5.0"), "5.0");
        assert_eq!(canonical("007.50"), "7.50");
        assert_eq!(canonical("0.001"), "0.001");
        assert_eq!(canonical("000"), "0");
        assert_eq!(canonical("-02.5"), "-2.5");
    }

    #[test]
    fn negative_zero_loses_its_sign() {
        assert_eq!(canonical("-0"), "0");
        assert_eq!(canonical("-0.00"), "0.00");
    }

    #[test]
    fn rejects_non_plain_text() {
        for bad in ["", "-", ".5", "5.", "1e3", "+1", "1.2.3", " 1", "0x1"] {
            assert!(bad.parse::<Decimal>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn serializes_as_a_bare_number() {
        let value: Decimal = "0.50".parse().unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), "0.50");
    }
}
