//! The Deviation registry, `tests/deviations.toml` (ADR 0001, ADR 0006).
//!
//! Each entry records one place where Elmforge departs from the Reference Translator or the
//! Conformance Suite, and what Elmforge does instead. A case cites an entry from its `case.toml`.
//! A citing case checks both directions: Elmforge must produce the entry's expected status, and
//! every source the entry departs from must still disagree with it, so an upstream fix fails
//! the case until the entry is removed.
//!
//! Most entries record acceptance. A rejecting entry also names the Diagnostic code Elmforge
//! must report, so the case fails if Elmforge rejects for another reason. A `wrong-elm` entry
//! records ELM instead: the translator accepts too, but its ELM differs from what the spec calls
//! for. One definition of a Measure Corpus Library can cite it too, but only beside a minimal
//! hand-written case. A citing case of an accepting Deviation from the translator commits a hand-written
//! expected ELM file, `<stem>.expected-elm.json`, in place of the Oracle's ELM.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

/// One registry entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deviation {
    /// Stable kebab-case id that cases cite.
    pub id: String,
    pub kind: Kind,
    /// The sources Elmforge departs from. Every other source must agree with `expected`.
    pub departs_from: Vec<Reference>,
    /// The spec text that decides the case, as a section path or URL.
    pub spec: String,
    /// An upstream issue, if one exists. Findings are never reported upstream for the
    /// maintainer.
    pub upstream: Option<String>,
    /// Why Elmforge's behaviour is right.
    pub reason: String,
    /// What Elmforge does.
    pub expected: Expected,
    /// The code of the error Elmforge reports, such as `literal/out-of-range`. Required when
    /// `expected` is `reject`, and not allowed otherwise.
    pub diagnostic: Option<String>,
}

/// What the departed-from source gets wrong (ADR 0001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// It accepts CQL that the spec makes invalid.
    AcceptsInvalid,
    /// It rejects CQL that the spec makes valid.
    RejectsValid,
    /// The spec is silent, or there is no Oracle; Elmforge chose an answer.
    SpecSilent,
    /// It accepts, as Elmforge does, but emits ELM the spec does not call for: another
    /// overload, conversion, or static type. Only the translator can depart this way.
    WrongElm,
}

/// A source of truth Elmforge can depart from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reference {
    /// The pinned Reference Translator, through the committed Oracle.
    Translator,
    /// The Conformance Suite's `invalid` attribute.
    ConformanceSuite,
}

impl Deviation {
    /// Whether this entry departs from `reference` on acceptance. A `wrong-elm` entry departs
    /// on ELM only: the translator accepts, as Elmforge does.
    pub fn departs_on_status(&self, reference: Reference) -> bool {
        self.kind != Kind::WrongElm && self.departs_from.contains(&reference)
    }
}

impl Reference {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Translator => "the Reference Translator",
            Self::ConformanceSuite => "the Conformance Suite",
        }
    }
}

/// Whether Elmforge compiles the Library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expected {
    Accept,
    Reject,
}

/// The parsed registry, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    pub entries: BTreeMap<String, Deviation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    deviation: Vec<Deviation>,
}

impl Registry {
    /// Reads the registry at `path`; a missing file is an empty registry.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut entries = BTreeMap::new();
        for deviation in file.deviation {
            if deviation.departs_from.is_empty() {
                return Err(format!("Deviation {} departs from nothing", deviation.id));
            }
            match (deviation.expected, &deviation.diagnostic) {
                (Expected::Reject, None) => {
                    return Err(format!(
                        "Deviation {} rejects without naming its `diagnostic` code",
                        deviation.id
                    ));
                }
                (Expected::Accept, Some(_)) => {
                    return Err(format!(
                        "Deviation {} accepts, so it can have no `diagnostic` code",
                        deviation.id
                    ));
                }
                _ => {}
            }
            if deviation.kind == Kind::WrongElm
                && (deviation.expected != Expected::Accept
                    || deviation.departs_from != [Reference::Translator])
            {
                return Err(format!(
                    "Deviation {} is `wrong-elm`, so it accepts and departs from the translator \
                     alone",
                    deviation.id
                ));
            }
            if let Some(previous) = entries.insert(deviation.id.clone(), deviation) {
                return Err(format!("Deviation {} is listed twice", previous.id));
            }
        }
        Ok(Self { entries })
    }

    pub fn get(&self, id: &str) -> Option<&Deviation> {
        self.entries.get(id)
    }

    /// Problems with the citations as a whole: a citation of a missing entry, an entry no case
    /// cites, or one that definitions cite without a minimal hand-written case. Each list holds
    /// the name of a citing case and the id it cites: as a whole, or from one definition.
    pub fn check_citations(
        &self,
        citations: &[(&str, &str)],
        definition_citations: &[(&str, &str)],
    ) -> Vec<String> {
        let mut problems: Vec<String> = citations
            .iter()
            .chain(definition_citations)
            .filter(|(_, id)| !self.entries.contains_key(*id))
            .map(|(case, id)| {
                format!("{case} cites Deviation {id:?}, which is not in the registry")
            })
            .collect();
        problems.extend(
            self.entries
                .keys()
                .filter(|id| !citations.iter().any(|(_, cited)| cited == id))
                .map(|id| format!("no case cites Deviation {id}")),
        );
        let without_case: BTreeSet<&str> = definition_citations
            .iter()
            .map(|(_, id)| *id)
            .filter(|id| {
                !citations
                    .iter()
                    .any(|(case, cited)| cited == id && case.starts_with("handwritten/"))
            })
            .collect();
        problems.extend(without_case.into_iter().map(|id| {
            format!("definitions cite Deviation {id}, which has no minimal hand-written case")
        }));
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::{Expected, Reference, Registry};

    const ENTRY: &str = "[[deviation]]\nid = \"a\"\nkind = \"accepts-invalid\"\n\
                         departs_from = [\"conformance-suite\"]\nspec = \"s\"\nreason = \"r\"\n\
                         expected = \"reject\"\ndiagnostic = \"type/no-matching-overload\"\n";

    #[test]
    fn reads_entries() {
        let registry = Registry::parse(ENTRY).unwrap();
        let entry = registry.get("a").unwrap();
        assert_eq!(entry.expected, Expected::Reject);
        assert_eq!(entry.departs_from, [Reference::ConformanceSuite]);
        assert!(Registry::parse(&format!("{ENTRY}{ENTRY}")).is_err());
        assert!(Registry::parse(&ENTRY.replace("\"conformance-suite\"", "")).is_err());
        assert_eq!(
            entry.diagnostic.as_deref(),
            Some("type/no-matching-overload")
        );
        // A rejecting entry names its code; an accepting one has none.
        let without_code = ENTRY.replace("diagnostic = \"type/no-matching-overload\"\n", "");
        assert!(Registry::parse(&without_code).is_err());
        assert!(Registry::parse(&ENTRY.replace("\"reject\"", "\"accept\"")).is_err());
    }

    #[test]
    fn wrong_elm_entries_accept_and_depart_from_the_translator_alone() {
        let wrong_elm = ENTRY.replace("accepts-invalid", "wrong-elm").replace(
            "\"reject\"\ndiagnostic = \"type/no-matching-overload\"",
            "\"accept\"",
        );
        assert!(Registry::parse(&wrong_elm).is_err());
        let wrong_elm = wrong_elm.replace("\"conformance-suite\"", "\"translator\"");
        let registry = Registry::parse(&wrong_elm).unwrap();
        let entry = registry.get("a").unwrap();
        assert!(!entry.departs_on_status(Reference::Translator));
        assert!(Registry::parse(&wrong_elm.replace("\"accept\"", "\"reject\"")).is_err());
    }

    #[test]
    fn every_entry_is_cited_and_every_citation_exists() {
        let registry = Registry::parse(ENTRY).unwrap();
        assert!(registry.check_citations(&[("c", "a")], &[]).is_empty());
        assert_eq!(
            registry.check_citations(&[], &[]),
            ["no case cites Deviation a"]
        );
        assert_eq!(
            registry
                .check_citations(&[("c", "a"), ("d", "b")], &[])
                .len(),
            1
        );
    }

    #[test]
    fn a_definition_citation_needs_a_hand_written_case() {
        let registry = Registry::parse(ENTRY).unwrap();
        let definitions = [("measures/M", "a")];
        assert!(
            registry
                .check_citations(&[("handwritten/c", "a")], &definitions)
                .is_empty()
        );
        assert_eq!(
            registry.check_citations(&[("conformance/c", "a")], &definitions),
            ["definitions cite Deviation a, which has no minimal hand-written case"]
        );
    }
}
