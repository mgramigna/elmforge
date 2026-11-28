//! The corpus under `tests/corpus/`, its committed Oracles, and running one Differential Test.
//!
//! Every `<stem>.cql` is one case, named by its path from the corpus root without the extension
//! (`handwritten/empty-library/Foo`). Beside it the Oracle tool writes `<stem>.status.json` and,
//! when the translator accepts, `<stem>.elm.json`.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use elmforge::{
    Cache, Code, Compilation, LibraryRequest, ModelInfoRequest, Options, Resolver, Source,
};

use crate::json::{self, Json};
use crate::normalize::{compare, normalize};

/// One corpus Library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// The path from the corpus root, without `.cql`, using `/`.
    pub name: String,
    /// The `.cql` file.
    pub path: PathBuf,
}

impl Case {
    fn sibling(&self, suffix: &str) -> PathBuf {
        let stem = self
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.path.with_file_name(format!("{stem}{suffix}"))
    }
}

/// Every case under `root`, sorted by name.
pub fn discover(root: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "cql") {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|e| format!("{}: {e}", path.display()))?
                    .with_extension("");
                let name = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                cases.push(Case { name, path });
            }
        }
    }
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(cases)
}

/// The Reference Translator's acceptance status for a Library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Accepted,
    Rejected,
    /// The translator threw instead of reporting errors.
    Crashed,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Crashed => "crashed",
        })
    }
}

/// A committed Oracle: the status sidecar and, when accepted, the ELM.
#[derive(Debug, Clone)]
pub struct Oracle {
    pub status: Status,
    /// The sidecar's `exceptions`, as JSON, for failure messages.
    pub exceptions: Json,
    pub elm: Option<Json>,
}

/// Reads a case's committed Oracle.
pub fn load_oracle(case: &Case) -> Result<Oracle, String> {
    let read = |path: &Path| -> Result<Json, String> {
        let text = fs::read_to_string(path).map_err(|e| {
            format!(
                "{}: {e} (regenerate Oracles with `node tools/oracle/generate.ts`)",
                path.display()
            )
        })?;
        json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    };
    let sidecar = read(&case.sibling(".status.json"))?;
    let status = match sidecar.get("status").and_then(Json::as_str) {
        Some("accepted") => Status::Accepted,
        Some("rejected") => Status::Rejected,
        Some("crashed") => Status::Crashed,
        other => return Err(format!("{}: unknown Oracle status {other:?}", case.name)),
    };
    let elm = match status {
        Status::Accepted => Some(read(&case.sibling(".elm.json"))?),
        Status::Rejected | Status::Crashed => None,
    };
    Ok(Oracle {
        status,
        exceptions: sidecar
            .get("exceptions")
            .cloned()
            .unwrap_or(Json::Array(Vec::new())),
        elm,
    })
}

/// Finds included Libraries next to the case, as the Oracle tool does: `<Name>-<version>.cql`,
/// then `<Name>.cql`. There are no Model Info fixtures yet.
#[derive(Debug)]
pub struct CaseResolver {
    dir: PathBuf,
}

impl CaseResolver {
    pub fn new(case: &Case) -> Self {
        Self {
            dir: case
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        }
    }
}

impl Resolver for CaseResolver {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let versioned = request
            .version
            .map(|version| format!("{}-{version}.cql", request.name));
        let plain = format!("{}.cql", request.name);
        versioned.into_iter().chain([plain]).find_map(|file| {
            let path = self.dir.join(file);
            let text = fs::read_to_string(&path).ok()?;
            Some(Source::new(path.to_string_lossy(), text))
        })
    }
}

/// Runs one Differential Test: compiles the case and checks it against its Oracle.
///
/// `Ok` means the case passes. `Err` explains the first difference.
pub fn run_case(case: &Case, cache: &Cache) -> Result<(), String> {
    let oracle = load_oracle(case)?;
    let text = fs::read_to_string(&case.path).map_err(|e| format!("{}: {e}", case.name))?;
    let compilation = elmforge::compile(
        &Source::new(case.path.to_string_lossy(), text),
        &CaseResolver::new(case),
        cache,
    );
    if let Some(internal) = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == Code::Internal)
    {
        return Err(format!(
            "Elmforge hit an internal error: {}",
            internal.message
        ));
    }

    // Rule 1: status first.
    let ours = if compilation.elm.is_some() {
        Status::Accepted
    } else {
        Status::Rejected
    };
    match (oracle.status, &compilation.elm, &oracle.elm) {
        (Status::Crashed, _, _) => {
            Err("the Reference Translator crashed on this Library; it needs a Deviation".to_owned())
        }
        (theirs, _, _) if theirs != ours => Err(format!(
            "acceptance differs: the Reference Translator {theirs} it, Elmforge {ours} it\n  \
             Oracle exceptions: {}\n  Elmforge diagnostics: {}",
            oracle.exceptions.render(800),
            describe(&compilation),
        )),
        (_, Some(library), Some(expected)) => {
            let mut actual = json::parse(&elmforge::to_json(library))
                .map_err(|e| format!("Elmforge wrote invalid JSON: {e}"))?;
            let mut expected = expected.clone();
            normalize(&mut expected);
            normalize(&mut actual);
            compare(&expected, &actual).map_err(|mismatch| mismatch.to_string())
        }
        _ => Ok(()),
    }
}

fn describe(compilation: &Compilation) -> String {
    if compilation.diagnostics.is_empty() {
        return "none".to_owned();
    }
    compilation
        .diagnostics
        .iter()
        .map(|d| {
            format!(
                "{} at {}..{}: {}",
                d.code, d.span.start, d.span.end, d.message
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The cache every corpus case compiles with: the default option set, as the Oracles use.
pub fn corpus_cache() -> Cache {
    Cache::new(Options::default())
}
