//! The performance baseline (#64, #97), compared with the Reference Translator by
//! `tools/bench/run.sh`. Run on its own with `cargo bench -p elmforge --bench baseline`.
//!
//! - `conformance_corpus`: every Conformance Suite Library in `tests/corpus/conformance/`, one
//!   test per Library, each compiled to ELM JSON with a fresh cache, as the Oracle tool gives
//!   each translation a fresh `LibraryManager`.
//! - `define_chain`: one Library of `n` defines, each referring to the one before, so the
//!   post-order driver walks a chain `n` deep.
//! - `fhir_model_info_load`: the FHIR 4.0.1 Model Info the CLI bundles, read and indexed with a
//!   fresh cache by a Library that only declares it and names one type.
//! - `fhir_model_info_cached`: the same Library with the model already in the cache, so the
//!   difference is the load on its own.
//! - `measure_corpus`: every measure in the Measure Corpus (`tests/corpus/measures/`), each compiled
//!   to ELM JSON with a fresh cache, so each compiles the Libraries it includes and loads the FHIR
//!   Model Info.
//! - `measure_corpus_without_narrative`: the same, with source narrative off, so the difference
//!   is what narrative costs (#111).
//! - `measure`: the same measures one at a time.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use divan::Bencher;
use divan::counter::{BytesCount, ItemsCount};
use elmforge::{
    Cache, EmptyResolver, LibraryRequest, ModelInfoRequest, Options, Resolver, Source, compile,
    to_json,
};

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

/// Hands out the FHIR 4.0.1 Model Info, read before timing starts.
struct FhirResolver(Source);

impl FhirResolver {
    fn new() -> Self {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../elmforge-cli/bundled/FHIR-4.0.1.xml");
        Self(Source::new(
            "FHIR-4.0.1.xml",
            fs::read_to_string(path).unwrap_or_default(),
        ))
    }
}

impl Resolver for FhirResolver {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        Some(self.0.clone())
    }

    fn library(&self, _request: &LibraryRequest<'_>) -> Option<Source> {
        None
    }
}

fn using_fhir() -> Source {
    Source::new(
        "UsingFhir.cql",
        "library UsingFhir\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n",
    )
}

/// (d) The FHIR Model Info loaded on its own; the counter reports its XML bytes per second.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn fhir_model_info_load(bencher: Bencher<'_, '_>) {
    let resolver = FhirResolver::new();
    let source = using_fhir();
    let cache = Cache::default();
    assert!(
        compile(&source, &resolver, &cache).elm.is_some(),
        "the FHIR Model Info must load"
    );
    bencher
        .counter(BytesCount::of_str(&resolver.0.text))
        .with_inputs(Cache::default)
        .bench_local_refs(|cache| compile(divan::black_box(&source), &resolver, cache));
}

/// The Library of `fhir_model_info_load` without the load.
#[divan::bench(sample_count = 20)]
fn fhir_model_info_cached(bencher: Bencher<'_, '_>) {
    let resolver = FhirResolver::new();
    let source = using_fhir();
    let cache = Cache::default();
    compile(&source, &resolver, &cache);
    bencher.bench_local(|| compile(divan::black_box(&source), &resolver, &cache));
}

/// The Measure Corpus and the FHIR Model Info, read before timing starts.
struct MeasureResolver {
    libraries: HashMap<String, Source>,
    model: FhirResolver,
}

impl MeasureResolver {
    fn new() -> Self {
        let libraries = cql_files(&measure_dir())
            .into_iter()
            .filter_map(|path| {
                let name = path.file_stem()?.to_string_lossy().into_owned();
                let text = fs::read_to_string(&path).ok()?;
                Some((name, Source::new(path.to_string_lossy(), text)))
            })
            .collect();
        Self {
            libraries,
            model: FhirResolver::new(),
        }
    }

    /// The measures: the Libraries that define an Initial Population. The rest are only included.
    fn measures(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .libraries
            .iter()
            .filter(|(_, source)| source.text.contains("define \"Initial Population"))
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        assert!(!names.is_empty(), "no measures under tests/corpus/measures");
        names
    }
}

impl Resolver for MeasureResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        self.model.model_info(request)
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        self.libraries.get(request.name).cloned()
    }
}

fn measure_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/measures")
}

/// Compiles one measure end to end with a fresh cache; `None` when it is rejected.
fn compile_measure(resolver: &MeasureResolver, name: &str) -> Option<String> {
    compile_measure_with(resolver, name, Options::default())
}

/// [`compile_measure`] under `options`.
fn compile_measure_with(
    resolver: &MeasureResolver,
    name: &str,
    options: Options,
) -> Option<String> {
    let cache = Cache::new(options);
    let source = resolver.libraries.get(name)?;
    compile(divan::black_box(source), resolver, &cache)
        .elm
        .as_ref()
        .map(to_json)
}

/// (e) Every measure, each with its includes and its own Model Info load; the counter reports
/// measures per second.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn measure_corpus(bencher: Bencher<'_, '_>) {
    let resolver = MeasureResolver::new();
    let measures = resolver.measures();
    for name in &measures {
        assert!(
            compile_measure(&resolver, name).is_some(),
            "{name} must compile"
        );
    }
    bencher
        .counter(ItemsCount::new(measures.len()))
        .bench_local(|| {
            for name in &measures {
                divan::black_box(compile_measure(&resolver, name));
            }
        });
}

/// (e) without source narrative; the counter reports measures per second.
#[divan::bench(sample_count = 20, sample_size = 1)]
fn measure_corpus_without_narrative(bencher: Bencher<'_, '_>) {
    let resolver = MeasureResolver::new();
    let measures = resolver.measures();
    let mut options = Options::default();
    options.narrative = false;
    for name in &measures {
        assert!(
            compile_measure_with(&resolver, name, options.clone()).is_some(),
            "{name} must compile"
        );
    }
    bencher
        .counter(ItemsCount::new(measures.len()))
        .bench_local(|| {
            for name in &measures {
                divan::black_box(compile_measure_with(&resolver, name, options.clone()));
            }
        });
}

/// (e) One measure at a time.
#[divan::bench(args = MeasureResolver::new().measures(), sample_count = 20, sample_size = 1)]
fn measure(bencher: Bencher<'_, '_>, name: &str) {
    let resolver = MeasureResolver::new();
    assert!(
        compile_measure(&resolver, name).is_some(),
        "{name} must compile"
    );
    bencher.bench_local(|| divan::black_box(compile_measure(&resolver, name)));
}
