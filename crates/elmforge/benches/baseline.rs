//! The M1 performance baseline (#64), compared with the Reference Translator by
//! `tools/bench/run.sh`. Run on its own with `cargo bench -p elmforge --bench baseline`.
//!
//! - `conformance_corpus`: every Conformance Suite Library in `tests/corpus/conformance/`, one
//!   test per Library, each compiled to ELM JSON with a fresh cache, as the Oracle tool gives
//!   each translation a fresh `LibraryManager`.
//! - `define_chain`: one Library of `n` defines, each referring to the one before, so the
//!   post-order driver walks a chain `n` deep.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use divan::Bencher;
use divan::counter::ItemsCount;
use elmforge::{Cache, EmptyResolver, Options, Source, compile, to_json};

fn main() {
    divan::main();
}

/// Every `.cql` file under `dir`, sorted by path.
fn cql_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "cql") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// The Conformance Suite Libraries, read before timing starts.
fn conformance_sources() -> Vec<Source> {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/conformance");
    cql_files(&corpus)
        .into_iter()
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            Some(Source::new(path.to_string_lossy(), text))
        })
        .collect()
}

/// `library DefineChain`, with `D0: 1` and each later `Dn: Dn-1 + 1`.
fn define_chain_source(defines: usize) -> Source {
    let mut text = String::from("library DefineChain version '1.0.0'\n\ndefine D0: 1\n");
    for n in 1..defines {
        let _ = writeln!(text, "define D{n}: D{} + 1", n - 1);
    }
    Source::new("DefineChain.cql", text)
}

/// Compiles `source` to ELM JSON with a fresh cache; `None` when it is rejected.
fn compile_one(source: &Source) -> Option<String> {
    let cache = Cache::new(Options::default());
    compile(source, &EmptyResolver, &cache)
        .elm
        .as_ref()
        .map(to_json)
}

/// (a) The whole Conformance corpus; the counter reports Libraries per second.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn conformance_corpus(bencher: Bencher<'_, '_>) {
    let sources = conformance_sources();
    assert!(
        !sources.is_empty(),
        "no Conformance Suite Libraries under tests/corpus/conformance"
    );
    bencher
        .counter(ItemsCount::new(sources.len()))
        .bench_local(|| {
            for source in &sources {
                divan::black_box(compile_one(divan::black_box(source)));
            }
        });
}

/// (b) One Library of a chain of defines; the counter reports defines per second.
#[divan::bench(args = [1_000], sample_count = 20, sample_size = 1)]
fn define_chain(bencher: Bencher<'_, '_>, defines: usize) {
    let source = define_chain_source(defines);
    assert!(
        compile_one(&source).is_some(),
        "the define chain must compile"
    );
    bencher
        .counter(ItemsCount::new(defines))
        .bench_local(|| divan::black_box(compile_one(divan::black_box(&source))));
}
