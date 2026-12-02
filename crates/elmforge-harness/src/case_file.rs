//! A case directory's optional `case.toml` (ADR 0006).
//!
//! ```toml
//! deviation = "some-deviation-id"   # optional: the Deviation this case cites
//! deviation_cases = ["Root"]        # optional: the stems that cite it, when not every case
//!                                   # in the directory does (an included Library, say)
//!
//! [[definition]]                    # Measure Corpus only: one definition that cites a Deviation
//! case = "FHIR347"                  # the stem of the Library
//! name = "Denominator"              # the statement key, as a failure names it
//! deviation = "some-deviation-id"
//! expected = "FHIR347.denominator.expected-def.json"  # its hand-written ELM, beside the Library
//!
//! [conformance]                     # only for Conformance Suite cases; generated
//! file = "CqlLogicalOperatorsTest"
//! group = "And"
//! test = "TrueAndTrue"
//! versions = ["1.0", "1.0", "1.0"]  # the file, group, and test `version` tags present
//! versions_to = ["1.5.3"]           # the `versionTo` tags present, if any
//! invalid = "true"                  # the suite's `invalid` attribute, if any
//! ```

use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use elmforge::LanguageVersion;
use serde::Deserialize;

/// The parsed `case.toml`; every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    /// The id of the Deviation registry entry this case cites.
    pub deviation: Option<String>,
    /// The stems of the cases in the directory that cite `deviation`; every case when absent.
    pub deviation_cases: Option<Vec<String>>,
    pub conformance: Option<Conformance>,
    /// Definitions that cite a Deviation on their own, in Libraries too large for a full
    /// hand-written ELM file.
    #[serde(default, rename = "definition")]
    pub definitions: Vec<Definition>,
}

/// One definition that cites a Deviation while the rest of its Library compares against the
/// Oracle.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// The stem of the Library it is in.
    pub case: String,
    /// Its statement key: the name, plus the operand types for a function
    /// ([`statement_key`](crate::normalize::statement_key)).
    pub name: String,
    /// The id of the `wrong-elm` Deviation it cites.
    pub deviation: String,
    /// The file beside the Library holding its hand-written expected ELM.
    pub expected: String,
}

/// Where a Conformance Suite case came from, written by `tools/conformance/generate.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conformance {
    pub file: String,
    pub group: String,
    pub test: String,
    #[serde(default)]
    pub versions: Vec<String>,
    #[serde(default)]
    pub versions_to: Vec<String>,
    pub invalid: Option<Invalid>,
}

/// The suite's `invalid` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Invalid {
    /// The expression must not compile.
    True,
    /// The expression compiles, and fails when it runs.
    Semantic,
}

impl CaseFile {
    /// The case file as it applies to the case with this stem: without the Deviation when
    /// `deviation_cases` leaves the stem out, and with only its own definitions.
    #[must_use]
    pub fn for_stem(&self, stem: &str) -> Self {
        let mut file = self.clone();
        if let Some(cases) = &self.deviation_cases
            && !cases.iter().any(|case| case == stem)
        {
            file.deviation = None;
        }
        file.deviation_cases = None;
        file.definitions
            .retain(|definition| definition.case == stem);
        file
    }

    /// Reads `dir/case.toml`, or the empty default when there is none.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join("case.toml");
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }
}

impl Conformance {
    /// Whether the suite expects the expression to compile.
    pub fn expects_acceptance(&self) -> bool {
        self.invalid != Some(Invalid::True)
    }

    /// Whether the test applies to `version` (ADR 0010): every `version` tag is at or below it,
    /// and every `versionTo` tag at or above it. `1.5` means CQL 1.5.3.
    pub fn applies_to(&self, version: LanguageVersion) -> Result<bool, String> {
        let current: &[u32] = match version {
            LanguageVersion::V1_5 => &[1, 5, 3],
            LanguageVersion::V2_0 => &[2, 0, 0],
        };
        for tag in &self.versions {
            if compare_versions(&parse_version(tag)?, current) == Ordering::Greater {
                return Ok(false);
            }
        }
        for tag in &self.versions_to {
            if compare_versions(&parse_version(tag)?, current) == Ordering::Less {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn parse_version(tag: &str) -> Result<Vec<u32>, String> {
    tag.split('.')
        .map(str::parse::<u32>)
        .collect::<Result<_, _>>()
        .map_err(|_| format!("invalid version tag {tag:?}"))
}

/// Compares dotted versions, padding the shorter with zeros, so `1.5` is `1.5.0`.
fn compare_versions(a: &[u32], b: &[u32]) -> Ordering {
    let len = a.len().max(b.len());
    let at = |v: &[u32], i: usize| v.get(i).copied().unwrap_or(0);
    (0..len)
        .map(|i| at(a, i).cmp(&at(b, i)))
        .find(|ordering| ordering.is_ne())
        .unwrap_or(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::{CaseFile, Invalid};
    use elmforge::LanguageVersion;

    fn conformance(text: &str) -> super::Conformance {
        let file: CaseFile = toml::from_str(text).unwrap();
        file.conformance.unwrap()
    }

    #[test]
    fn reads_a_generated_case_file() {
        let file: CaseFile = toml::from_str(
            "deviation = \"x\"\n[conformance]\nfile = \"F\"\ngroup = \"G\"\ntest = \"T\"\n\
             versions = [\"1.0\"]\ninvalid = \"semantic\"\n",
        )
        .unwrap();
        assert_eq!(file.deviation.as_deref(), Some("x"));
        let conformance = file.conformance.unwrap();
        assert_eq!(conformance.invalid, Some(Invalid::Semantic));
        assert!(conformance.expects_acceptance());
        assert!(toml::from_str::<CaseFile>("surprise = 1").is_err());
    }

    #[test]
    fn deviation_cases_limit_the_citation() {
        let file: CaseFile =
            toml::from_str("deviation = \"x\"\ndeviation_cases = [\"Root\"]\n").unwrap();
        assert_eq!(file.for_stem("Root").deviation.as_deref(), Some("x"));
        assert_eq!(file.for_stem("Included").deviation, None);
        let every: CaseFile = toml::from_str("deviation = \"x\"\n").unwrap();
        assert_eq!(every.for_stem("Any").deviation.as_deref(), Some("x"));
    }

    #[test]
    fn definitions_belong_to_one_case() {
        let file: CaseFile = toml::from_str(
            "[[definition]]\ncase = \"A\"\nname = \"X\"\ndeviation = \"d\"\n\
             expected = \"A.x.expected-def.json\"\n",
        )
        .unwrap();
        assert_eq!(file.for_stem("A").definitions, file.definitions);
        assert!(file.for_stem("B").definitions.is_empty());
    }

    #[test]
    fn version_tags_filter_by_language_version() {
        let base = "[conformance]\nfile = \"F\"\ngroup = \"G\"\ntest = \"T\"\n";
        let tagged = |tags: &str| conformance(&format!("{base}{tags}"));
        let v15 = LanguageVersion::V1_5;
        let v20 = LanguageVersion::V2_0;
        assert_eq!(
            tagged("versions = [\"1.0\", \"1.5\"]").applies_to(v15),
            Ok(true)
        );
        assert_eq!(
            tagged("versions = [\"1.0\", \"2.0\"]").applies_to(v15),
            Ok(false)
        );
        assert_eq!(tagged("versions = [\"2.0\"]").applies_to(v20), Ok(true));
        let until_153 = tagged("versions = [\"1.0\"]\nversions_to = [\"1.5.3\"]");
        assert_eq!(until_153.applies_to(v15), Ok(true));
        assert_eq!(until_153.applies_to(v20), Ok(false));
        let until_one_three = tagged("versions_to = [\"1.3\"]");
        assert_eq!(until_one_three.applies_to(v15), Ok(false));
        assert!(tagged("versions = [\"one\"]").applies_to(v15).is_err());
    }
}
