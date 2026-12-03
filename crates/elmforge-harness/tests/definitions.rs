//! Definition-level Deviations and the `localId`-reference guard, on throwaway corpora.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside `#[test]` fns should fail the test on setup errors"
)]

use std::fs;
use std::path::Path;

use elmforge::{EmptyResolver, Source};
use elmforge_harness::corpus::{corpus_cache, discover, run_case};
use elmforge_harness::deviations::Registry;

const CQL: &str = "library Lib\ndefine A: 1\ndefine B: 2\n";
const EXPECTED_A: &str = r#"{"name":"A","context":"Unfiltered","accessLevel":"Public",
    "locator":"2:1-2:11","annotation":[],"resultTypeName":"{urn:hl7-org:elm-types:r1}Integer",
    "expression":{"type":"Literal","annotation":[],"value":"1",
        "valueType":"{urn:hl7-org:elm-types:r1}Integer",
        "resultTypeName":"{urn:hl7-org:elm-types:r1}Integer"}}"#;
const CASE: &str = "[[definition]]\ncase = \"Lib\"\nname = \"A\"\ndeviation = \"d\"\n\
                    expected = \"Lib.a.expected-def.json\"\n";

/// Elmforge's ELM for [`CQL`], with the literals of `A` and `B` replaced.
fn oracle(a: &str, b: &str) -> String {
    let compilation = elmforge::compile(
        &Source::new("Lib.cql", CQL),
        &EmptyResolver,
        &corpus_cache(),
    );
    elmforge::to_json(&compilation.elm.unwrap())
        .replace(r#""value":"1""#, &format!(r#""value":"{a}""#))
        .replace(r#""value":"2""#, &format!(r#""value":"{b}""#))
}

fn registry(kind: &str) -> Registry {
    let departs = "departs_from = [\"translator\"]\nspec = \"s\"\nreason = \"r\"";
    Registry::parse(&format!(
        "[[deviation]]\nid = \"d\"\nkind = \"{kind}\"\n{departs}\nexpected = \"accept\"\n"
    ))
    .unwrap()
}

/// A corpus of one Library with this Oracle and these other files.
fn corpus(oracle: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    write("Lib.cql", CQL);
    write(
        "Lib.status.json",
        r#"{"status":"accepted","exceptions":[]}"#,
    );
    write("Lib.elm.json", oracle);
    for (name, text) in files {
        write(name, text);
    }
    dir
}

fn run(dir: &Path, registry: &Registry) -> Result<(), String> {
    let cases = discover(dir)?;
    assert_eq!(cases.len(), 1);
    run_case(&cases[0], &corpus_cache(), registry)
}

/// Runs [`CQL`] with `A` citing the Deviation.
fn run_citing(oracle: &str, expected: &str) -> Result<(), String> {
    let files = [("case.toml", CASE), ("Lib.a.expected-def.json", expected)];
    run(corpus(oracle, &files).path(), &registry("wrong-elm"))
}

#[test]
fn a_cited_definition_passes_while_the_oracle_differs() {
    assert_eq!(run_citing(&oracle("9", "2"), EXPECTED_A), Ok(()));
}

#[test]
fn a_cited_definition_goes_stale_when_the_oracle_agrees() {
    let error = run_citing(&oracle("1", "2"), EXPECTED_A).unwrap_err();
    assert!(error.contains("remove the citation"), "{error}");
}

#[test]
fn a_cited_definition_fails_when_elmforge_differs_from_the_expected_elm() {
    let expected = EXPECTED_A.replace("\"1\"", "\"7\"");
    let error = run_citing(&oracle("9", "2"), &expected).unwrap_err();
    assert!(error.contains(r#"statements.def["A"]"#), "{error}");
}

#[test]
fn an_uncited_definition_still_compares_against_the_oracle() {
    let error = run_citing(&oracle("9", "8"), EXPECTED_A).unwrap_err();
    assert!(error.contains(r#"statements.def["B"]"#), "{error}");
    let dir = corpus(&oracle("9", "2"), &[]);
    let error = run(dir.path(), &Registry::default()).unwrap_err();
    assert!(error.contains(r#"statements.def["A"]"#), "{error}");
}

#[test]
fn only_a_known_wrong_elm_deviation_can_be_cited() {
    let files = [("case.toml", CASE), ("Lib.a.expected-def.json", EXPECTED_A)];
    let dir = corpus(&oracle("9", "2"), &files);
    let error = run(dir.path(), &Registry::default()).unwrap_err();
    assert!(error.contains("does not exist"), "{error}");
    let error = run(dir.path(), &registry("rejects-valid")).unwrap_err();
    assert!(error.contains("not `wrong-elm`"), "{error}");
}

#[test]
fn a_definition_must_exist_and_match_its_expected_file() {
    let error = run_citing(
        &oracle("9", "2").replace(r#""name":"A""#, r#""name":"C""#),
        EXPECTED_A,
    )
    .unwrap_err();
    assert!(error.contains("no such definition"), "{error}");
    let renamed = EXPECTED_A.replace(r#""name":"A""#, r#""name":"B""#);
    let error = run_citing(&oracle("9", "2"), &renamed).unwrap_err();
    assert!(error.contains("not \"A\""), "{error}");
}

#[test]
fn citations_that_apply_to_nothing_are_errors() {
    let expected = ("Lib.a.expected-def.json", EXPECTED_A);
    let twice = format!("{CASE}{CASE}");
    let whole = format!("deviation = \"d\"\n{CASE}");
    let missing = CASE.replace("\"Lib\"", "\"Missing\"");
    for (files, message) in [
        (vec![("case.toml", CASE)], "needs a hand-written"),
        (vec![expected], "no definition names"),
        (vec![("case.toml", twice.as_str()), expected], "twice"),
        (vec![("case.toml", whole.as_str()), expected], "as a whole"),
        (
            vec![("case.toml", missing.as_str()), expected],
            "does not exist",
        ),
    ] {
        let error = discover(corpus(&oracle("9", "2"), &files).path()).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn a_local_id_reference_in_the_oracle_fails() {
    for field in ["includedIn", "includeFrom"] {
        let referring = oracle("1", "2").replacen(
            r#""type":"Literal""#,
            &format!(r#""type":"Literal","{field}":"3""#),
            1,
        );
        let error = run(corpus(&referring, &[]).path(), &Registry::default()).unwrap_err();
        assert!(
            error.contains("in the Oracle") && error.contains(field),
            "{error}"
        );
    }
}

/// The corpus's copy of `FHIRHelpers` 4.0.1 has an Oracle of its own only because it is the one the
/// CLI bundles.
#[test]
fn the_corpus_has_the_bundled_fhir_helpers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &str| fs::read(root.join(path)).unwrap();
    assert!(
        read("tests/corpus/handwritten/fhir-helpers/FHIRHelpers.cql")
            == read("crates/elmforge-cli/bundled/FHIRHelpers-4.0.1.cql")
    );
}
