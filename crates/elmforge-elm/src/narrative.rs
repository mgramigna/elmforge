use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

/// Source narrative: the CQL text of a node, split into spans that point at ELM nodes.
///
/// This is the schema's one mixed-content type, so it is written by hand. The translator writes
/// its content under `value`, as strings and nested narratives, when any of it is text, and under
/// `s`, as nested narratives only, when none is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Narrative {
    /// The `localId` of the ELM node this span renders.
    pub r: Option<String>,
    /// Text and nested spans, in source order.
    pub content: Vec<NarrativeContent>,
}

/// One piece of a [`Narrative`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NarrativeContent {
    /// Literal source text.
    Text(String),
    /// A nested span.
    Span(Narrative),
}

impl Serialize for Narrative {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        if let Some(r) = &self.r {
            map.serialize_entry("r", r)?;
        }
        if self
            .content
            .iter()
            .any(|c| matches!(c, NarrativeContent::Text(_)))
        {
            map.serialize_entry("value", &self.content)?;
        } else {
            map.serialize_entry("s", &self.content)?;
        }
        map.end()
    }
}

impl Serialize for NarrativeContent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Text(text) => serializer.serialize_str(text),
            Self::Span(span) => span.serialize(serializer),
        }
    }
}

#[cfg(feature = "deserialize")]
mod de {
    use serde::de::{self, MapAccess, SeqAccess, Visitor};
    use serde::{Deserialize, Deserializer};

    use super::{Narrative, NarrativeContent};

    /// Reads what the translator's reader accepts: `value` wins over `s`, and a bare string under
    /// `s` becomes a span holding only that text.
    impl<'de> Deserialize<'de> for Narrative {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserializer.deserialize_map(NarrativeVisitor)
        }
    }

    struct NarrativeVisitor;

    impl<'de> Visitor<'de> for NarrativeVisitor {
        type Value = Narrative;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a narrative object")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Narrative, A::Error> {
            let mut r = None;
            let mut value: Option<Vec<NarrativeContent>> = None;
            let mut s: Option<Vec<NarrativeContent>> = None;
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "r" => r = Some(map.next_value()?),
                    "value" => value = Some(map.next_value()?),
                    "s" => s = Some(map.next_value()?),
                    _ => {
                        map.next_value::<de::IgnoredAny>()?;
                    }
                }
            }
            let content = match (value, s) {
                (Some(value), _) => value,
                (None, Some(s)) => s
                    .into_iter()
                    .map(|c| match c {
                        NarrativeContent::Text(text) => NarrativeContent::Span(Narrative {
                            r: None,
                            content: vec![NarrativeContent::Text(text)],
                        }),
                        span @ NarrativeContent::Span(_) => span,
                    })
                    .collect(),
                (None, None) => Vec::new(),
            };
            Ok(Narrative { r, content })
        }
    }

    impl<'de> Deserialize<'de> for NarrativeContent {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserializer.deserialize_any(ContentVisitor)
        }
    }

    struct ContentVisitor;

    impl<'de> Visitor<'de> for ContentVisitor {
        type Value = NarrativeContent;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a string or a narrative object")
        }

        fn visit_str<E: de::Error>(self, text: &str) -> Result<NarrativeContent, E> {
            Ok(NarrativeContent::Text(text.to_owned()))
        }

        fn visit_string<E: de::Error>(self, text: String) -> Result<NarrativeContent, E> {
            Ok(NarrativeContent::Text(text))
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<NarrativeContent, A::Error> {
            NarrativeVisitor.visit_map(map).map(NarrativeContent::Span)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<NarrativeContent, A::Error> {
            Err(de::Error::invalid_type(de::Unexpected::Seq, &self))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Narrative, NarrativeContent};

    fn span(r: &str, content: Vec<NarrativeContent>) -> NarrativeContent {
        NarrativeContent::Span(Narrative {
            r: Some(r.to_owned()),
            content,
        })
    }

    #[test]
    fn content_with_text_goes_under_value() {
        let narrative = Narrative {
            r: Some("1".to_owned()),
            content: vec![
                NarrativeContent::Text("define X: ".to_owned()),
                span("2", vec![]),
            ],
        };
        assert_eq!(
            serde_json::to_string(&narrative).unwrap(),
            r#"{"r":"1","value":["define X: ",{"r":"2","s":[]}]}"#
        );
    }

    #[test]
    fn spans_only_go_under_s() {
        let narrative = Narrative {
            r: None,
            content: vec![span("2", vec![NarrativeContent::Text("1".to_owned())])],
        };
        assert_eq!(
            serde_json::to_string(&narrative).unwrap(),
            r#"{"s":[{"r":"2","value":["1"]}]}"#
        );
    }
}
