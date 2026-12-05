//! Differential Tests over the whole corpus, one named test per Library, checked against the
//! ratchet. `ELMFORGE_BLESS=1` records each result in the ratchet instead of judging it.
//!
//! Conformance Suite cases whose version tags don't apply to the corpus's Language Version are
//! left out entirely: no test, and no ratchet entry (ADR 0010).

use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use elmforge_harness::corpus::{
    Case, check_oracle_references, corpus_cache, discover, load_oracle, run_case,
};
use elmforge_harness::deviations::Registry;
use elmforge_harness::ratchet::{self, Expectation, Ratchet};
use elmforge_harness::workspace_root;
use libtest_mimic::{Arguments, Failed, Trial};

const STALE_TRIAL: &str = "ratchet::no_stale_entries";
const REGISTRY_TRIAL: &str = "deviations::every_entry_is_cited";
const REFERENCES_TRIAL: &str = "oracles::no_local_id_references";

/// Checks the Deviation registry against every citation in the corpus.
fn registry_trial(cases: &[Case], registry: Arc<Registry>) -> Trial {
    let whole: Vec<(String, String)> = cases
        .iter()
        .filter_map(|case| Some((case.name.clone(), case.file.deviation.clone()?)))
        .collect();
    let definitions: Vec<(String, String)> = cases
        .iter()
        .flat_map(|case| {
            case.file
                .definitions
                .iter()
                .map(|definition| (case.name.clone(), definition.deviation.clone()))
        })
        .collect();
    Trial::test(REGISTRY_TRIAL, move || {
        match registry
            .check_citations(&borrowed(&whole), &borrowed(&definitions))
            .as_slice()
        {
            [] => Ok(()),
            problems => Err(problems.join("\n").into()),
        }
    })
}

/// Checks every Oracle for `localId` references, whatever the ratchet says of its case.
fn references_trial(cases: Vec<Case>) -> Trial {
    Trial::test(REFERENCES_TRIAL, move || {
        for case in &cases {
            load_oracle(case)
                .and_then(|oracle| check_oracle_references(&oracle))
                .map_err(|e| format!("{}: {e}", case.name))?;
        }
        Ok(())
    })
}

fn borrowed(citations: &[(String, String)]) -> Vec<(&str, &str)> {
    citations
        .iter()
        .map(|(case, id)| (case.as_str(), id.as_str()))
        .collect()
}

fn main() -> Result<ExitCode, String> {
    let arguments = Arguments::from_args();
    let root = workspace_root();
    let ratchet_path = root.join("tests/ratchet.txt");
    let cache = Arc::new(corpus_cache());
    let version = cache.options().language_version;
    let discovered = discover(&root.join("tests/corpus"))?;
    let registry = Arc::new(Registry::load(&root.join("tests/deviations.toml"))?);
    let mut cases = Vec::with_capacity(discovered.len());
    for case in discovered.iter().cloned() {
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
    let results: Arc<Mutex<BTreeMap<String, Expectation>>> = Arc::default();

    let names: Vec<String> = cases.iter().map(|case| case.name.clone()).collect();
    let oracle_cases = cases.clone();
    let mut trials: Vec<Trial> = cases
        .into_iter()
        .map(|case| {
            let (ratchet, cache, results, registry) = (
                ratchet.clone(),
                cache.clone(),
                results.clone(),
                registry.clone(),
            );
            Trial::test(case.name.clone(), move || {
                let result = run_case(&case, &cache, &registry);
                let outcome = if result.is_ok() {
                    Expectation::Pass
                } else {
                    Expectation::Fail
                };
                results
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(case.name.clone(), outcome);
                if bless {
                    return Ok(());
                }
                ratchet.verdict(&case.name, &result).map_err(Failed::from)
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
                    "the ratchet lists cases that no longer exist or don't apply to this \
                     Language Version: {stale:?}; remove them or run `ELMFORGE_BLESS=1 cargo test`"
                )
                .into()),
            }
        }));
    }
    trials.push(registry_trial(&discovered, registry));
    trials.push(references_trial(oracle_cases));

    let conclusion = libtest_mimic::run(&arguments, trials);
    if bless {
        // Keep entries for existing cases this run filtered out; drop entries for removed ones.
        let mut entries = ratchet.entries.clone();
        entries.retain(|name, _| names.contains(name));
        entries.extend(
            results
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .map(|(name, outcome)| (name.clone(), *outcome)),
        );
        let text = Ratchet { entries }.render(ratchet::DIFFERENTIAL);
        fs::write(&ratchet_path, text).map_err(|e| format!("{}: {e}", ratchet_path.display()))?;
    }
    Ok(conclusion.exit_code())
}
