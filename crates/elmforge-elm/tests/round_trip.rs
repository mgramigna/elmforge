//! Translator ELM JSON read with `from_json` and written with `to_json` comes back byte for byte.
//!
//! The fixtures are `tests/fixtures/<Name>.cql` translated by the pinned Reference Translator
//! (`@cqframework/cql` 5.7.0): `<Name>.json` with the Oracle profile (annotations, locators,
//! result types, `SignatureLevel.All`), and `<Name>.bare.json` with no options, so no metadata.
//! `DeepOr` nests 145 JSON levels, past `serde_json`'s default recursion limit of 128.

use std::fs;
use std::path::Path;
use std::thread;

use elmforge_elm::{from_json, to_json};

/// Reading ELM recurses once per JSON level, and debug builds use large frames for the big
/// `Expression` enum: `DeepOr` needs about 8 MiB there.
const STACK: usize = 64 << 20;

#[test]
fn translator_json_round_trips_exactly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    assert_eq!(
        paths.len(),
        8,
        "expected 4 Libraries x 2 profiles in {}",
        dir.display()
    );
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap();
        thread::Builder::new()
            .stack_size(STACK)
            .spawn(move || {
                let expected = text.trim_end_matches('\n');
                let library = from_json(expected).expect(&name);
                assert_same(&name, expected, &to_json(&library));
            })
            .unwrap()
            .join()
            .unwrap();
    }
}

fn assert_same(name: &str, expected: &str, actual: &str) {
    let at = actual
        .bytes()
        .zip(expected.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(actual.len().min(expected.len()));
    let context = |s: &str| {
        let start = s.floor_char_boundary(at.saturating_sub(120));
        let end = s.ceil_char_boundary((at + 80).min(s.len()));
        s[start..end].to_owned()
    };
    assert!(
        actual == expected,
        "{name} differs at byte {at}\n  expected: …{}\n  actual:   …{}",
        context(expected),
        context(actual),
    );
}
