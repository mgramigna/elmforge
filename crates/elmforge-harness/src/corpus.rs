//! The corpus under `tests/corpus/`, its committed Oracles, and running one Differential Test.
//!
//! Every `<stem>.cql` is one case, named by its path from the corpus root without the extension
//! (`handwritten/empty-library/Foo`). When the stem repeats its directory's name, as every
//! Conformance Suite case does, the name stops at the directory
//! (`conformance/CqlLogicalOperatorsTest/TrueAndTrue`). Beside it the Oracle tool writes
//! `<stem>.status.json` and, when the translator accepts, `<stem>.elm.json`. A case citing a
//! Deviation that accepts what the translator rejects, or a `wrong-elm` one, commits a
//! hand-written `<stem>.expected-elm.json` instead. A Measure Corpus Library cites Deviations per
//! definition, each with its own hand-written `*.expected-def.json`. An optional `case.toml` in the directory describes every
//! case in it.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use elmforge::{
    Cache, Code, Compilation, LibraryRequest, ModelInfoRequest, Options, Resolver, Source,
};

use crate::case_file::{CaseFile, Definition};
use crate::deviations::{Deviation, Expected, Kind, Reference, Registry};
use crate::json::{self, Json};
use crate::normalize::{
    check_no_local_id_references, compare, normalize, normalize_statement, statement_key,
    statements_mut,
};
use crate::workspace_root;

/// The suffix of a case's hand-written expected ELM, `<stem>.expected-elm.json`. Only a case
/// citing a Deviation that departs from the translator and accepts has one. The name must not end
/// in `.elm.json`, which the Oracle tool deletes as stale output.
const EXPECTED_ELM_SUFFIX: &str = ".expected-elm.json";

/// The suffix of one definition's hand-written expected ELM, which `case.toml` names.
const EXPECTED_DEFINITION_SUFFIX: &str = ".expected-def.json";

/// One corpus Library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// The path from the corpus root, without `.cql`, using `/`.
    pub name: String,
    /// The `.cql` file.
    pub path: PathBuf,
    /// The directory's `case.toml`.
    pub file: CaseFile,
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
        let mut file = None;
        let mut stems = Vec::new();
        let mut expected_definitions = Vec::new();
        for entry in entries {
            let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "cql") {
                let file = match &file {
                    Some(file) => file,
                    None => file.insert(CaseFile::load(&dir)?),
                };
                let mut parts: Vec<String> = path
                    .strip_prefix(root)
                    .map_err(|e| format!("{}: {e}", path.display()))?
                    .with_extension("")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                if let [.., dir_name, stem] = parts.as_slice()
                    && dir_name == stem
                {
                    parts.pop();
                }
                let stem = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                cases.push(Case {
                    name: parts.join("/"),
                    file: file.for_stem(&stem),
                    path,
                });
                stems.push(stem);
            } else if let Some(name) = path.file_name().and_then(|name| name.to_str())
                && name.ends_with(EXPECTED_DEFINITION_SUFFIX)
            {
                expected_definitions.push(name.to_owned());
            }
        }
        check_definitions(&file.unwrap_or_default(), &stems, &expected_definitions)
            .map_err(|e| format!("{}: {e}", dir.join("case.toml").display()))?;
    }
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(cases)
}

/// Checks a directory's definition-level citations against the Libraries and expected files in
/// it, so that none is ignored.
fn check_definitions(
    file: &CaseFile,
    stems: &[String],
    expected_files: &[String],
) -> Result<(), String> {
    for (index, definition) in file.definitions.iter().enumerate() {
        let Definition {
            case,
            name,
            expected,
            ..
        } = definition;
        if !stems.contains(case) {
            return Err(format!(
                "definition {name:?} is in {case}.cql, which does not exist"
            ));
        }
        if file.for_stem(case).deviation.is_some() {
            return Err(format!(
                "{case} cites a Deviation as a whole, so {name:?} cannot cite one too"
            ));
        }
        if !expected_files.contains(expected) {
            return Err(format!(
                "definition {name:?} needs a hand-written {expected}, named \
                 *{EXPECTED_DEFINITION_SUFFIX}"
            ));
        }
        for other in &file.definitions[..index] {
            if other.case == *case && other.name == *name {
                return Err(format!("{case} lists definition {name:?} twice"));
            }
            if other.expected == *expected {
                return Err(format!("two definitions name {expected}"));
            }
        }
    }
    match expected_files.iter().find(|file_name| {
        !file
            .definitions
            .iter()
            .any(|definition| definition.expected == **file_name)
    }) {
        Some(unused) => Err(format!("no definition names {unused}; remove it")),
        None => Ok(()),
    }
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

fn read_json(path: &Path) -> Result<Json, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    json::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Finds included Libraries and Model Infos next to the case, as the Oracle tool does:
/// `<Name>-<version>.cql` or `.xml`, then `<Name>.cql` or `.xml`, then the CLI's own copies of the
/// sources it bundles (ADR 0013).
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

    fn find(&self, name: &str, version: Option<&str>, ext: &str) -> Option<Source> {
        let versioned = version.map(|version| format!("{name}-{version}.{ext}"));
        versioned
            .into_iter()
            .chain([format!("{name}.{ext}")])
            .find_map(|file| read_source(&self.dir.join(file)))
    }

    /// Whether the case directory supplies Model Infos of its own. Such a case must not share a
    /// cache, which remembers a model by the request that found it.
    fn has_model_infos(&self) -> bool {
        fs::read_dir(&self.dir).is_ok_and(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "xml"))
        })
    }
}

impl Resolver for CaseResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        self.find(request.name, request.version, "xml")
            .or_else(|| bundled("FHIR", "xml", request.name, request.version))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        self.find(request.name, request.version, "cql")
            .or_else(|| bundled("FHIRHelpers", "cql", request.name, request.version))
    }
}

/// The version of every source the CLI bundles.
const BUNDLED_VERSION: &str = "4.0.1";

/// The CLI's bundled copy of `name`, when it is what was asked for.
fn bundled(name: &str, ext: &str, requested: &str, version: Option<&str>) -> Option<Source> {
    (requested == name && version.is_none_or(|version| version == BUNDLED_VERSION))
        .then(|| {
            let file = format!("{name}-{BUNDLED_VERSION}.{ext}");
            read_source(
                &workspace_root()
                    .join("crates/elmforge-cli/bundled")
                    .join(file),
            )
        })
        .flatten()
}

fn read_source(path: &Path) -> Option<Source> {
    let text = fs::read_to_string(path).ok()?;
    Some(Source::new(path.to_string_lossy(), text))
}

/// Runs one Differential Test: compiles the case and checks it against its Oracle, its
/// Conformance Suite expectation, and any Deviation it cites.
///
/// `Ok` means the case passes. `Err` explains the first difference.
pub fn run_case(case: &Case, cache: &Cache, registry: &Registry) -> Result<(), String> {
    let oracle = load_oracle(case)?;
    check_oracle_references(&oracle)?;
    let (_, compilation) = compile_case(case, cache)?;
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
    // A rejection only because Elmforge cannot compile something yet is not a verdict.
    if let Some(unsupported) = compilation
        .diagnostics
        .iter()
        .find(|d| d.code == Code::Unsupported)
    {
        return Err(format!(
            "Elmforge does not support this yet: {}",
            unsupported.message
        ));
    }
    let ours = if compilation.elm.is_some() {
        Status::Accepted
    } else {
        Status::Rejected
    };

    // Rule 1: status first.
    let deviation = match &case.file.deviation {
        Some(id) => Some(
            registry
                .get(id)
                .ok_or_else(|| format!("the case cites Deviation {id:?}, which does not exist"))?,
        ),
        None => None,
    };
    let (expected, decided_by) = expected_status(case, &oracle, deviation)?;
    if ours != expected {
        return Err(format!(
            "acceptance differs: {decided_by} expects it {expected}, Elmforge {ours} it\n  \
             Oracle exceptions: {}\n  Elmforge diagnostics: {}",
            oracle.exceptions.render(800),
            describe(&compilation),
        ));
    }
    if let Some(code) = deviation.and_then(|deviation| deviation.diagnostic.as_deref())
        && !compilation
            .diagnostics
            .iter()
            .any(|d| d.is_error() && d.code.as_str() == code)
    {
        return Err(format!(
            "{decided_by} expects a {code} error, but Elmforge reported: {}",
            describe(&compilation),
        ));
    }

    let Some(library) = &compilation.elm else {
        return Ok(());
    };
    let departing =
        deviation.filter(|deviation| deviation.departs_from.contains(&Reference::Translator));
    let mut oracle_elm = oracle.elm.clone();
    let Some((mut expected, hand_written)) = expected_elm(case, oracle, departing)? else {
        return Ok(());
    };
    let mut actual = json::parse(&elmforge::to_json(library))
        .map_err(|e| format!("Elmforge wrote invalid JSON: {e}"))?;
    check_no_local_id_references(&expected).map_err(|e| format!("in the expected ELM, {e}"))?;
    check_no_local_id_references(&actual).map_err(|e| format!("in Elmforge's ELM, {e}"))?;
    normalize(&mut expected);
    normalize(&mut actual);
    substitute_definitions(case, registry, &mut expected)?;
    compare(&expected, &actual).map_err(|mismatch| match &hand_written {
        Some(path) => format!("{mismatch}\n  (the Oracle side is {})", path.display()),
        None => mismatch.to_string(),
    })?;
    // A `wrong-elm` Deviation holds only while the translator's ELM still differs.
    if let (Some(deviation), Some(oracle_elm)) = (
        departing.filter(|deviation| deviation.kind == Kind::WrongElm),
        oracle_elm.as_mut(),
    ) {
        normalize(oracle_elm);
        if compare(oracle_elm, &expected).is_ok() {
            return Err(format!(
                "the Reference Translator now emits the ELM Deviation {} expects; remove the \
                 Deviation",
                deviation.id
            ));
        }
    }
    Ok(())
}

/// Compiles one case, with its own cache when it supplies its own Model Infos. Returns its
/// source text and what Elmforge made of it.
pub fn compile_case(case: &Case, cache: &Cache) -> Result<(String, Compilation), String> {
    let text = fs::read_to_string(&case.path).map_err(|e| format!("{}: {e}", case.name))?;
    let resolver = CaseResolver::new(case);
    let own_cache = resolver
        .has_model_infos()
        .then(|| Cache::new(cache.options().clone()));
    let compilation = elmforge::compile(
        &Source::new(case.path.to_string_lossy(), text.as_str()),
        &resolver,
        own_cache.as_ref().unwrap_or(cache),
    );
    // Validate the final ELM independently of the lowerer's checks, before normalization.
    if let Some(library) = &compilation.elm {
        let version = cache.options().language_version;
        library.check_version(version).map_err(|kind| {
            format!(
                "{}: {kind} uses ELM unavailable in CQL {version}",
                case.name
            )
        })?;
    }
    Ok((text, compilation))
}

/// Fails if an Oracle's ELM has a `localId` reference. The differential run also checks every
/// Oracle on its own, so a case the ratchet marks `fail` cannot hide one.
pub fn check_oracle_references(oracle: &Oracle) -> Result<(), String> {
    oracle.elm.as_ref().map_or(Ok(()), |elm| {
        check_no_local_id_references(elm).map_err(|e| format!("in the Oracle, {e}"))
    })
}

/// Replaces each definition that cites a Deviation with its hand-written expected ELM, in a
/// normalized Oracle. Comparing the result with Elmforge's ELM then checks one direction; this
/// checks the other, that the Oracle's definition still differs (ADR 0006).
fn substitute_definitions(
    case: &Case,
    registry: &Registry,
    oracle: &mut Json,
) -> Result<(), String> {
    if case.file.definitions.is_empty() {
        return Ok(());
    }
    let statements = statements_mut(oracle)
        .ok_or_else(|| format!("{}: the Oracle has no definitions", case.name))?;
    for definition in &case.file.definitions {
        let Definition {
            name,
            deviation: id,
            ..
        } = definition;
        let deviation = registry.get(id).ok_or_else(|| {
            format!("definition {name:?} cites Deviation {id:?}, which does not exist")
        })?;
        if deviation.kind != Kind::WrongElm {
            return Err(format!(
                "definition {name:?} cites Deviation {id}, which is not `wrong-elm`; only the \
                 ELM of one definition can differ"
            ));
        }
        let path = case.path.with_file_name(&definition.expected);
        let expected = read_json(&path)?;
        check_no_local_id_references(&expected).map_err(|e| format!("{}: {e}", path.display()))?;
        let expected = normalize_statement(expected);
        if statement_key(&expected) != *name {
            return Err(format!(
                "{} defines {:?}, not {name:?}",
                path.display(),
                statement_key(&expected)
            ));
        }
        let statement = statements
            .iter_mut()
            .find(|statement| statement_key(statement) == *name)
            .ok_or_else(|| {
                format!("{name:?} cites Deviation {id}, but the Oracle has no such definition")
            })?;
        if compare(statement, &expected).is_ok() {
            return Err(format!(
                "the Reference Translator now emits the ELM Deviation {id} expects of {name:?}; \
                 remove the citation"
            ));
        }
        *statement = expected;
    }
    Ok(())
}

/// The ELM an accepted case must match, and the hand-written file it came from, if any.
/// `departing` is the cited Deviation when it departs from the translator: the translator
/// rejects the Library or, for `wrong-elm`, emits other ELM, so the case commits a hand-written
/// expected ELM instead (ADR 0006).
fn expected_elm(
    case: &Case,
    oracle: Oracle,
    departing: Option<&Deviation>,
) -> Result<Option<(Json, Option<PathBuf>)>, String> {
    let path = case.sibling(EXPECTED_ELM_SUFFIX);
    match (departing, path.exists()) {
        (Some(_), true) => Ok(Some((read_json(&path)?, Some(path)))),
        (Some(deviation), false) => Err(format!(
            "Deviation {} departs from the translator's ELM or its rejection, so the case \
             needs a hand-written {}",
            deviation.id,
            path.display(),
        )),
        (None, true) => Err(format!(
            "{} is only for a case citing a Deviation that accepts where the translator \
             rejects or emits other ELM; remove it",
            path.display(),
        )),
        (None, false) => Ok(oracle.elm.map(|elm| (elm, None))),
    }
}

/// The status a case must have, and what decided it: the cited Deviation, else the
/// Conformance Suite, else the translator. Every other source must agree with it unless the
/// Deviation departs from it, and every source it departs from must still disagree.
fn expected_status(
    case: &Case,
    oracle: &Oracle,
    deviation: Option<&Deviation>,
) -> Result<(Status, String), String> {
    let suite = case.file.conformance.as_ref().map(|conformance| {
        if conformance.expects_acceptance() {
            Status::Accepted
        } else {
            Status::Rejected
        }
    });
    let (expected, decided_by) = match (deviation, suite) {
        (Some(deviation), _) => (
            match deviation.expected {
                Expected::Accept => Status::Accepted,
                Expected::Reject => Status::Rejected,
            },
            format!("Deviation {}", deviation.id),
        ),
        (None, Some(suite)) => (suite, Reference::ConformanceSuite.describe().to_owned()),
        (None, None) if oracle.status == Status::Crashed => {
            return Err(
                "the Reference Translator crashed on this Library; it needs a Deviation".to_owned(),
            );
        }
        (None, None) => (oracle.status, Reference::Translator.describe().to_owned()),
    };
    let departs = |reference: Reference| {
        deviation.is_some_and(|deviation| deviation.departs_on_status(reference))
    };
    let mut sources = vec![(Reference::Translator, oracle.status)];
    sources.extend(suite.map(|suite| (Reference::ConformanceSuite, suite)));
    for (reference, status) in &sources {
        match (departs(*reference), *status == expected) {
            (false, false) => {
                return Err(format!(
                    "{} {status} it, but {decided_by} expects it {expected}; the sources disagree, so \
                     record a Deviation or mark the case failing\n  Oracle exceptions: {}",
                    reference.describe(),
                    oracle.exceptions.render(800),
                ));
            }
            (true, true) => {
                return Err(format!(
                    "{} now {status} it, as {decided_by} expects; remove the Deviation",
                    reference.describe(),
                ));
            }
            _ => {}
        }
    }
    if let Some(deviation) = deviation
        && deviation.kind != Kind::WrongElm
        && !sources.iter().any(|(reference, _)| departs(*reference))
    {
        return Err(format!(
            "Deviation {} departs from {:?}, which this case has no expectation from",
            deviation.id, deviation.departs_from
        ));
    }
    Ok((expected, decided_by))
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
