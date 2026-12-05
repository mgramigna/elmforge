//! The strict ratchet (ADR 0006): a committed file marking every case `pass` or `fail`.
//!
//! A case marked `pass` that fails is a regression. A case marked `fail` that passes is an
//! unexpected pass. Both fail the run, so progress shows up as a diff to the file, which
//! `ELMFORGE_BLESS=1 cargo test` rewrites.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// What the ratchet expects of one case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expectation {
    Pass,
    Fail,
}

/// The parsed ratchet file: case name to expectation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ratchet {
    pub entries: BTreeMap<String, Expectation>,
}

/// The header of the Differential Test ratchet, `tests/ratchet.txt`.
pub const DIFFERENTIAL: &str = "\
# Differential Test ratchet (ADR 0006): one line per corpus case, `pass` or `fail`.
# A regression and an unexpected pass both fail `cargo test`.
# Rewrite it with `ELMFORGE_BLESS=1 cargo test -p elmforge-harness`.
";

/// The header of the narrative checker's ratchet, `tests/narrative-ratchet.txt`.
pub const NARRATIVE: &str = "\
# Narrative checker ratchet (ADR 0004): one line per corpus Library Elmforge compiles, `pass`
# when its source narrative keeps the contract, `fail` when not.
# A regression and an unexpected pass both fail `cargo test`.
# Rewrite it with `ELMFORGE_BLESS=1 cargo test -p elmforge-harness`.
";

impl Ratchet {
    /// Reads `<pass|fail> <case>` lines. `#` starts a comment line.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut entries = BTreeMap::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (mark, case) = line
                .split_once(' ')
                .ok_or_else(|| format!("ratchet line {}: expected `pass <case>`", number + 1))?;
            let expectation = match mark {
                "pass" => Expectation::Pass,
                "fail" => Expectation::Fail,
                _ => {
                    return Err(format!(
                        "ratchet line {}: unknown mark {mark:?}",
                        number + 1
                    ));
                }
            };
            if entries
                .insert(case.trim().to_owned(), expectation)
                .is_some()
            {
                return Err(format!(
                    "ratchet line {}: {case} is listed twice",
                    number + 1
                ));
            }
        }
        Ok(Self { entries })
    }

    /// The file text under `header`, sorted by case name.
    pub fn render(&self, header: &str) -> String {
        let mut text = header.to_owned();
        for (case, expectation) in &self.entries {
            let mark = match expectation {
                Expectation::Pass => "pass",
                Expectation::Fail => "fail",
            };
            let _ = writeln!(text, "{mark} {case}");
        }
        text
    }

    /// Judges one case's result against its entry. `Ok` means the run should not fail.
    pub fn verdict(&self, case: &str, result: &Result<(), String>) -> Result<(), String> {
        match (self.entries.get(case), result) {
            (None, _) => Err(format!(
                "{case} is not in the ratchet; add it with `ELMFORGE_BLESS=1 cargo test`\n{}",
                result.as_ref().err().map_or("(it passes)", String::as_str)
            )),
            (Some(Expectation::Pass), Err(failure)) => Err(format!("regression: {failure}")),
            (Some(Expectation::Fail), Ok(())) => Err(format!(
                "unexpected pass: mark {case} `pass` in the ratchet, or run \
                 `ELMFORGE_BLESS=1 cargo test`"
            )),
            (Some(Expectation::Pass), Ok(())) | (Some(Expectation::Fail), Err(_)) => Ok(()),
        }
    }

    /// Entries that name no existing case.
    pub fn stale<'a>(&'a self, cases: &[&str]) -> Vec<&'a str> {
        self.entries
            .keys()
            .map(String::as_str)
            .filter(|name| !cases.contains(name))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Expectation, Ratchet};

    fn ratchet() -> Ratchet {
        Ratchet::parse("# comment\npass a/One\nfail b/Two\n").unwrap()
    }

    #[test]
    fn round_trips() {
        let ratchet = ratchet();
        assert_eq!(ratchet.entries["b/Two"], Expectation::Fail);
        assert_eq!(
            Ratchet::parse(&ratchet.render(super::DIFFERENTIAL)).unwrap(),
            ratchet
        );
    }

    #[test]
    fn regressions_and_unexpected_passes_fail() {
        let ratchet = ratchet();
        let failed = Err("ELM differs".to_owned());
        assert!(ratchet.verdict("a/One", &Ok(())).is_ok());
        assert!(ratchet.verdict("b/Two", &failed).is_ok());
        let regression = ratchet.verdict("a/One", &failed).unwrap_err();
        assert!(regression.starts_with("regression"), "{regression}");
        let unexpected = ratchet.verdict("b/Two", &Ok(())).unwrap_err();
        assert!(unexpected.starts_with("unexpected pass"), "{unexpected}");
    }

    #[test]
    fn unlisted_and_stale_cases_fail() {
        let ratchet = ratchet();
        assert!(ratchet.verdict("c/New", &Ok(())).is_err());
        assert_eq!(ratchet.stale(&["a/One"]), ["b/Two"]);
    }

    #[test]
    fn rejects_malformed_lines() {
        assert!(Ratchet::parse("passes a").is_err());
        assert!(Ratchet::parse("pass a\nfail a").is_err());
        assert!(Ratchet::parse("pass").is_err());
    }
}
