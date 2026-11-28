use std::fmt;

use serde::{Serialize, Serializer};

/// An XML qualified name, such as a type name.
///
/// It is written in ELM JSON as `{namespace}local`, or as just `local` when the namespace is
/// empty. That is the translator's `QName.toString()`; the prefix is never written.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct QName {
    /// The namespace URI, or the empty string for none.
    pub namespace: String,
    /// The local part.
    pub local_name: String,
}

impl QName {
    /// A name in `namespace`.
    pub fn new(namespace: impl Into<String>, local_name: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            local_name: local_name.into(),
        }
    }

    /// Reads `{namespace}local` or a bare `local`.
    ///
    /// Returns `None` for an unclosed `{`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.strip_prefix('{') {
            Some(rest) => {
                let (namespace, local_name) = rest.split_once('}')?;
                Some(Self::new(namespace, local_name))
            }
            None => Some(Self::new("", text)),
        }
    }
}

impl fmt::Display for QName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.namespace.is_empty() {
            f.write_str(&self.local_name)
        } else {
            write!(f, "{{{}}}{}", self.namespace, self.local_name)
        }
    }
}

impl Serialize for QName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "deserialize")]
impl<'de> serde::Deserialize<'de> for QName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format_args!("invalid QName {text:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::QName;

    #[test]
    fn writes_namespace_in_braces() {
        let name = QName::new("urn:hl7-org:elm-types:r1", "Integer");
        assert_eq!(name.to_string(), "{urn:hl7-org:elm-types:r1}Integer");
        assert_eq!(QName::parse(&name.to_string()), Some(name));
    }

    #[test]
    fn bare_local_name_has_no_namespace() {
        let name = QName::parse("Integer").unwrap();
        assert_eq!(name, QName::new("", "Integer"));
        assert_eq!(name.to_string(), "Integer");
    }

    #[test]
    fn unclosed_brace_is_rejected() {
        assert_eq!(QName::parse("{urn:x"), None);
    }
}
