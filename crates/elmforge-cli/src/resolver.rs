//! The CLI's [`Resolver`]: directories, then the bundled sources (ADR 0013).
//!
//! The `<Name>[-<version>].cql` / `.xml` file naming is this CLI's policy, not core behaviour
//! (ADR 0003): the core only sees the source text it is handed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::bundled::BundledResolver;
use elmforge::{LibraryRequest, ModelInfoRequest, Resolver, Source, SourceId};

/// Finds included Libraries in `--lib-path` directories and Model Infos in `--model-path`
/// directories, and falls back to the bundled sources only when no directory has a matching file.
/// Files are named by the actual model or Library name: a request's namespace does not pick a
/// file, and a model's local alias never reaches the Resolver.
/// Remembers every file it hands out so Diagnostics can quote them.
#[derive(Debug, Default)]
pub(crate) struct CliResolver {
    lib_paths: Vec<PathBuf>,
    model_paths: Vec<PathBuf>,
    loaded: RefCell<HashMap<SourceId, String>>,
}

impl CliResolver {
    pub(crate) fn new(lib_paths: Vec<PathBuf>, model_paths: Vec<PathBuf>) -> Self {
        Self {
            lib_paths,
            model_paths,
            loaded: RefCell::default(),
        }
    }

    /// The text of a source this resolver has handed out.
    pub(crate) fn loaded_text(&self, id: &SourceId) -> Option<String> {
        self.loaded
            .borrow()
            .get(id)
            .cloned()
            .or_else(|| BundledResolver::text(id.as_str()).map(str::to_owned))
    }

    fn load(&self, path: &Path) -> Option<Source> {
        let text = fs::read_to_string(path).ok()?;
        let source = Source::new(path.display().to_string(), text);
        self.loaded
            .borrow_mut()
            .insert(source.id.clone(), source.text.clone());
        Some(source)
    }

    /// The first matching file in `dirs`, else what `bundled` has. A matching file always wins,
    /// even when it cannot be read or declares another version, which the core then reports.
    fn find(
        &self,
        dirs: &[PathBuf],
        name: &str,
        version: Option<&str>,
        ext: &str,
        bundled: impl FnOnce() -> Option<Source>,
    ) -> Option<Source> {
        match dirs.iter().find_map(|dir| find_in(dir, name, version, ext)) {
            Some(path) => self.load(&path),
            None => bundled(),
        }
    }
}

impl Resolver for CliResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        self.find(
            &self.model_paths,
            request.name,
            request.version,
            "xml",
            || BundledResolver.model_info(request),
        )
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        self.find(
            &self.lib_paths,
            request.name,
            request.version,
            "cql",
            || BundledResolver.library(request),
        )
    }
}

/// The file in `dir` for `name` and `version`.
///
/// A versioned request takes `<name>-<version>.<ext>`, then falls back to `<name>.<ext>`, whose
/// declared version the core checks. An unversioned request takes `<name>.<ext>`, then the
/// greatest `<name>-<version>.<ext>` in byte order.
fn find_in(dir: &Path, name: &str, version: Option<&str>, ext: &str) -> Option<PathBuf> {
    if let Some(version) = version {
        let exact = dir.join(format!("{name}-{version}.{ext}"));
        if exact.is_file() {
            return Some(exact);
        }
    }
    let bare = dir.join(format!("{name}.{ext}"));
    if bare.is_file() {
        return Some(bare);
    }
    if version.is_some() {
        return None;
    }
    let prefix = format!("{name}-");
    let suffix = format!(".{ext}");
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_name().to_str().is_some_and(|file| {
                file.len() > prefix.len() + suffix.len()
                    && file.starts_with(&prefix)
                    && file.ends_with(&suffix)
            }) && entry.path().is_file()
        })
        .map(|entry| entry.path())
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_dir(files: &[&str]) -> (tempfile::TempDir, CliResolver) {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            fs::write(dir.path().join(file), *file).unwrap();
        }
        let resolver = CliResolver::new(vec![dir.path().to_owned()], vec![dir.path().to_owned()]);
        (dir, resolver)
    }

    fn library(resolver: &CliResolver, name: &str, version: Option<&str>) -> Option<String> {
        resolver
            .library(&LibraryRequest {
                namespace: None,
                name,
                version,
            })
            .map(|source| source.text)
    }

    fn model(resolver: &CliResolver, name: &str, version: Option<&str>) -> Option<Source> {
        resolver.model_info(&ModelInfoRequest {
            name,
            namespace: None,
            url: None,
            version,
        })
    }

    #[test]
    fn versioned_request_prefers_the_versioned_file() {
        let (_dir, resolver) = in_dir(&["Common.cql", "Common-1.0.cql", "Common-2.0.cql"]);
        assert_eq!(
            library(&resolver, "Common", Some("2.0")).as_deref(),
            Some("Common-2.0.cql")
        );
        assert_eq!(
            library(&resolver, "Common", Some("3.0")).as_deref(),
            Some("Common.cql")
        );
    }

    #[test]
    fn unversioned_request_prefers_the_bare_file_then_the_greatest_version() {
        let (_dir, resolver) = in_dir(&["Common.cql", "Common-1.0.cql"]);
        assert_eq!(
            library(&resolver, "Common", None).as_deref(),
            Some("Common.cql")
        );
        let (_dir, resolver) = in_dir(&["Common-1.0.cql", "Common-2.0.cql", "Commons.cql"]);
        assert_eq!(
            library(&resolver, "Common", None).as_deref(),
            Some("Common-2.0.cql")
        );
    }

    #[test]
    fn missing_versions_and_extensions_are_not_found() {
        let (_dir, resolver) = in_dir(&["Common-1.0.cql", "FHIR-4.0.1.xml"]);
        assert_eq!(library(&resolver, "Common", Some("2.0")), None);
        assert_eq!(library(&resolver, "FHIR", None), None);
        let model = model(&resolver, "FHIR", Some("4.0.1"));
        assert_eq!(
            model.map(|source| source.text).as_deref(),
            Some("FHIR-4.0.1.xml")
        );
    }

    #[test]
    fn a_model_on_the_path_wins_over_the_bundle() {
        let file = |source: Option<Source>| {
            let path = PathBuf::from(source.unwrap().id.as_str());
            path.file_name().unwrap().to_string_lossy().into_owned()
        };
        let (_dir, resolver) = in_dir(&["FHIR-4.0.1.xml"]);
        assert_eq!(
            file(model(&resolver, "FHIR", Some("4.0.1"))),
            "FHIR-4.0.1.xml"
        );
        assert_ne!(
            model(&resolver, "FHIR", None).unwrap().id.as_str(),
            "<bundled>/FHIR-4.0.1.xml"
        );
        // The core checks the version this one declares; it does not fall through.
        let (_dir, resolver) = in_dir(&["FHIR.xml"]);
        assert_eq!(file(model(&resolver, "FHIR", Some("4.0.1"))), "FHIR.xml");
        // Nor does a file that cannot be read as text.
        let (dir, resolver) = in_dir(&[]);
        fs::write(dir.path().join("FHIR.xml"), [0xff]).unwrap();
        assert_eq!(model(&resolver, "FHIR", Some("4.0.1")), None);
    }

    #[test]
    fn the_bundle_answers_its_own_version_and_unversioned_requests() {
        let (_dir, resolver) = in_dir(&["FHIR-4.0.0.xml"]);
        let bundled = model(&resolver, "FHIR", Some("4.0.1")).unwrap();
        assert_eq!(bundled.id.as_str(), "<bundled>/FHIR-4.0.1.xml");
        assert!(bundled.text.contains("name=\"FHIR\" version=\"4.0.1\""));
        assert_eq!(resolver.loaded_text(&bundled.id), Some(bundled.text));

        let (_dir, resolver) = in_dir(&[]);
        assert_eq!(
            model(&resolver, "FHIR", None).unwrap().id.as_str(),
            "<bundled>/FHIR-4.0.1.xml"
        );
        assert_eq!(model(&resolver, "FHIR", Some("3.0.0")), None);
        assert_eq!(model(&resolver, "QDM", None), None);
        assert!(library(&resolver, "FHIRHelpers", Some("4.0.1")).is_some());
        assert_eq!(library(&resolver, "FHIRHelpers", Some("4.0.001")), None);
    }

    #[test]
    fn loaded_sources_are_remembered() {
        let (_dir, resolver) = in_dir(&["Common.cql"]);
        let source = resolver
            .library(&LibraryRequest {
                namespace: None,
                name: "Common",
                version: None,
            })
            .unwrap();
        assert_eq!(
            resolver.loaded_text(&source.id).as_deref(),
            Some("Common.cql")
        );
    }
}
