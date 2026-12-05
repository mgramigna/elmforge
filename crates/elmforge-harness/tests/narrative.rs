//! The narrative checker over every corpus Library Elmforge compiles, one named test per
//! Library, checked against its own ratchet, `tests/narrative-ratchet.txt`. `ELMFORGE_BLESS=1`
//! records each result in the ratchet instead of judging it.
//!
//! Declarations of the kinds in [`NARRATED`] already have narrative, so theirs must keep the
//! contract in every Library, whatever the ratchet says. A Library with other declarations stays
//! `fail` until those have narrative too (#106). Like the Differential Tests, Conformance Suite
//! cases that don't apply to the corpus's Language Version are left out.

use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use elmforge::Cache;
use elmforge_harness::corpus::{Case, compile_case, corpus_cache, discover};
use elmforge_harness::json;
use elmforge_harness::narrative::{self, CarrierKind, Problem};
use elmforge_harness::ratchet::{self, Expectation, Ratchet};
use elmforge_harness::workspace_root;
use libtest_mimic::{Arguments, Failed, Trial};

const STALE_TRIAL: &str = "narrative::ratchet::no_stale_entries";

/// The kinds of declaration that have narrative so far.
const NARRATED: &[CarrierKind] = &[
    CarrierKind::Header,
    CarrierKind::Using,
    CarrierKind::Include,
];

/// How many problems a failure lists.
const SHOWN: usize = 8;

/// What became of one case: `None` when Elmforge produced no ELM, so there is nothing to check.
type Outcome = Option<Expectation>;

fn describe(problems: &[&Problem]) -> String {
    let mut lines: Vec<String> = problems
        .iter()
        .take(SHOWN)
        .map(|problem| format!("  {problem}"))
        .collect();
    if problems.len() > SHOWN {
        lines.push(format!("  … and {} more", problems.len() - SHOWN));
    }
    lines.join("\n")
}

/// Runs the checker on one case. `Ok(None)` when Elmforge produced no ELM.
fn run(case: &Case, cache: &Cache) -> Result<(Outcome, Vec<Problem>), String> {
    let (text, compilation) = compile_case(case, cache)?;
    let Some(library) = &compilation.elm else {
        return Ok((None, Vec::new()));
    };
    let document = json::parse(&elmforge::to_json(library))
        .map_err(|e| format!("Elmforge wrote invalid JSON: {e}"))?;
    let problems = narrative::check(&text, &document);
    let outcome = if problems.is_empty() {
        Expectation::Pass
    } else {
        Expectation::Fail
    };
    Ok((Some(outcome), problems))
}

/// Runs and judges one case: problems where narrative is already built always fail; the rest
/// are judged by the ratchet, unless blessing.
fn judge(
    case: &Case,
    cache: &Cache,
    ratchet: &Ratchet,
    results: &Mutex<BTreeMap<String, Outcome>>,
    bless: bool,
) -> Result<(), Failed> {
    let (outcome, problems) = run(case, cache)?;
    results
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(case.name.clone(), outcome);
    let narrated: Vec<&Problem> = problems
        .iter()
        .filter(|problem| {
            problem
                .carrier
                .as_ref()
                .is_none_or(|carrier| NARRATED.contains(&carrier.kind))
        })
        .collect();
    if !narrated.is_empty() {
        return Err(format!(
            "narrative breaks the contract where it is already built:\n{}",
            describe(&narrated)
        )
        .into());
    }
    if bless {
        return Ok(());
    }
    let Some(outcome) = outcome else {
        if ratchet.entries.contains_key(&case.name) {
            return Err(format!(
                "Elmforge no longer compiles {}, so it has no narrative to check; remove it \
                 from the ratchet or run `ELMFORGE_BLESS=1 cargo test`",
                case.name
            )
            .into());
        }
        return Ok(());
    };
    let result = match outcome {
        Expectation::Pass => Ok(()),
        Expectation::Fail => {
            let all: Vec<&Problem> = problems.iter().collect();
            Err(format!(
                "the narrative breaks the contract:\n{}",
                describe(&all)
            ))
        }
    };
    ratchet.verdict(&case.name, &result).map_err(Failed::from)
}

fn main() -> Result<ExitCode, String> {
    let arguments = Arguments::from_args();
    let root = workspace_root();
    let ratchet_path = root.join("tests/narrative-ratchet.txt");
    let cache = Arc::new(corpus_cache());
    let version = cache.options().language_version;
    let mut cases = Vec::new();
    for case in discover(&root.join("tests/corpus"))? {
        let applies = match &case.file.conformance {
            Some(conformance) => conformance
                .applies_to(version)
                .map_err(|e| format!("{}: {e}", case.name))?,
            None => true,
        };
        if applies {
            cases.push(case);
        }
    }
    let ratchet = Arc::new(match fs::read_to_string(&ratchet_path) {
        Ok(text) => Ratchet::parse(&text)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ratchet::default(),
        Err(error) => return Err(format!("{}: {error}", ratchet_path.display())),
    });
    let bless = std::env::var_os("ELMFORGE_BLESS").is_some_and(|value| value == "1");
    let results: Arc<Mutex<BTreeMap<String, Outcome>>> = Arc::default();

    let names: Vec<String> = cases.iter().map(|case| case.name.clone()).collect();
    let mut trials: Vec<Trial> = cases
        .into_iter()
        .map(|case| {
            let (ratchet, cache, results) = (ratchet.clone(), cache.clone(), results.clone());
            Trial::test(format!("narrative::{}", case.name), move || {
                judge(&case, &cache, &ratchet, &results, bless)
            })
        })
        .collect();
    {
        let (ratchet, names) = (ratchet.clone(), names.clone());
        trials.push(Trial::test(STALE_TRIAL, move || {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            match ratchet.stale(&names).as_slice() {
                [] => Ok(()),
                _ if bless => Ok(()),
                stale => Err(format!(
                    "the narrative ratchet lists cases that no longer exist or don't apply to \
                     this Language Version: {stale:?}; remove them or run \
                     `ELMFORGE_BLESS=1 cargo test`"
                )
                .into()),
            }
        }));
    }

    let conclusion = libtest_mimic::run(&arguments, trials);
    if bless {
        // Keep entries for existing cases this run filtered out; drop entries for removed ones
        // and for cases Elmforge no longer compiles.
        let mut entries = ratchet.entries.clone();
        entries.retain(|name, _| names.contains(name));
        for (name, outcome) in results
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            match outcome {
                Some(outcome) => entries.insert(name.clone(), *outcome),
                None => entries.remove(name),
            };
        }
        let text = Ratchet { entries }.render(ratchet::NARRATIVE);
        fs::write(&ratchet_path, text).map_err(|e| format!("{}: {e}", ratchet_path.display()))?;
    }
    Ok(conclusion.exit_code())
}
