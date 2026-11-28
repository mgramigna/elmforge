//! Differential Tests over the whole corpus, one named test per Library, checked against the
//! ratchet. `ELMFORGE_BLESS=1` records each result in the ratchet instead of judging it.

use std::collections::BTreeMap;
use std::fs;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, PoisonError};

use elmforge_harness::corpus::{corpus_cache, discover, run_case};
use elmforge_harness::ratchet::{Expectation, Ratchet};
use elmforge_harness::workspace_root;
use libtest_mimic::{Arguments, Failed, Trial};

const STALE_TRIAL: &str = "ratchet::no_stale_entries";

fn main() -> Result<ExitCode, String> {
    let arguments = Arguments::from_args();
    let root = workspace_root();
    let ratchet_path = root.join("tests/ratchet.txt");
    let cases = discover(&root.join("tests/corpus"))?;
    let ratchet = Arc::new(match fs::read_to_string(&ratchet_path) {
        Ok(text) => Ratchet::parse(&text)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ratchet::default(),
        Err(error) => return Err(format!("{}: {error}", ratchet_path.display())),
    });
    let bless = std::env::var_os("ELMFORGE_BLESS").is_some_and(|value| value == "1");
    let cache = Arc::new(corpus_cache());
    let results: Arc<Mutex<BTreeMap<String, Expectation>>> = Arc::default();

    let names: Vec<String> = cases.iter().map(|case| case.name.clone()).collect();
    let mut trials: Vec<Trial> = cases
        .into_iter()
        .map(|case| {
            let (ratchet, cache, results) = (ratchet.clone(), cache.clone(), results.clone());
            Trial::test(case.name.clone(), move || {
                let result = run_case(&case, &cache);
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
                    "the ratchet lists cases that no longer exist: {stale:?}; \
                     remove them or run `ELMFORGE_BLESS=1 cargo test`"
                )
                .into()),
            }
        }));
    }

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
        let text = Ratchet { entries }.render();
        fs::write(&ratchet_path, text).map_err(|e| format!("{}: {e}", ratchet_path.display()))?;
    }
    Ok(conclusion.exit_code())
}
