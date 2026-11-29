//! Compile benchmarks over corpus Libraries. Run with `cargo bench -p elmforge`.

use divan::Bencher;
use elmforge::{Cache, EmptyResolver, Options, Source, compile, to_json};

fn main() {
    divan::main();
}

const LIBRARIES: &[(&str, &str)] = &[
    (
        "Arithmetic.cql",
        include_str!("../../../tests/corpus/handwritten/arithmetic/Arithmetic.cql"),
    ),
    (
        "Logical.cql",
        include_str!("../../../tests/corpus/handwritten/logical/Logical.cql"),
    ),
    (
        "Literals.cql",
        include_str!("../../../tests/corpus/handwritten/literals/Literals.cql"),
    ),
];

/// One Library from source text to ELM JSON, with a cache shared across iterations.
#[divan::bench(args = LIBRARIES.iter().map(|(name, _)| *name))]
fn compile_to_json(bencher: Bencher<'_, '_>, name: &str) {
    let text = LIBRARIES
        .iter()
        .find_map(|(file, text)| (*file == name).then_some(*text))
        .unwrap_or_default();
    let source = Source::new(name, text);
    let cache = Cache::new(Options::default());
    bencher.bench_local(|| {
        let compilation = compile(divan::black_box(&source), &EmptyResolver, &cache);
        compilation.elm.as_ref().map(to_json)
    });
}
