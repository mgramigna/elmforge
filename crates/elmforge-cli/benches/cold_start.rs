//! (c) of the M1 performance baseline (#64): a CLI cold start over the Conformance corpus. Each
//! sample starts a fresh `elmforge compile` process for every Conformance Suite Library in
//! `tests/corpus/conformance/` and waits for it to write their ELM. Compared with the
//! Reference Translator by `tools/bench/run.sh`; run on its own with
//! `cargo bench -p elmforge-cli --bench cold_start`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use divan::Bencher;
use divan::counter::ItemsCount;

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

#[divan::bench(sample_count = 10, sample_size = 1)]
fn cli_cold_start(bencher: Bencher<'_, '_>) {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/conformance");
    let files = cql_files(&corpus);
    assert!(
        !files.is_empty(),
        "no Conformance Suite Libraries under tests/corpus/conformance"
    );
    bencher
        .counter(ItemsCount::new(files.len()))
        .with_inputs(|| tempfile::tempdir().ok())
        .bench_local_values(|out| {
            let Some(out) = out else {
                return false;
            };
            // Rejected Libraries make the exit status a failure; the run still compiles them all.
            Command::new(env!("CARGO_BIN_EXE_elmforge"))
                .arg("compile")
                .arg("--diagnostics=json")
                .arg("--out-dir")
                .arg(out.path())
                .args(&files)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok()
        });
}
