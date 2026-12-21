//! The `elmforge` command-line tool.
//!
//! `elmforge compile` compiles many Libraries with one shared cache and writes
//! `<Name>-<version>.json` for each, and for each included Library whose ELM depends on a
//! CQL 2.0 directive in one; `elmforge deps` prints the declared dependencies of a Library. FHIR 4.0.1 is bundled (ADR 0013); `--lib-path` and `--model-path` supply anything else.

mod bundled;
mod report;
mod resolver;

use std::collections::HashMap;
use std::fs;
use std::io::{self, IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use elmforge::elm::{Library, VersionedIdentifier};
use elmforge::{Cache, LanguageVersion, Options, Source, SourceId, compile, scan_dependencies};

use crate::report::{Failure, Outcome};
use crate::resolver::CliResolver;

#[derive(Debug, Parser)]
#[command(name = "elmforge", version, about = "Compile CQL to ELM JSON")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Compile Libraries to ELM JSON, writing `<Name>-<version>.json` for each.
    ///
    /// With CQL 2.0, an included Library whose ELM depends on a `#DefaultComparisonPrecision`
    /// directive of a Library that includes it is written too, compiled for that Library.
    Compile(CompileArgs),
    /// Print the `using` and `include` declarations of a Library.
    Deps {
        /// The CQL file to scan.
        file: PathBuf,
    },
}

#[derive(Debug, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag drops one independent metadata field (ADR 0004)"
)]
struct CompileArgs {
    /// The CQL files to compile.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Where to write the ELM JSON files.
    #[arg(long, default_value = ".")]
    out_dir: PathBuf,
    /// A directory to search for included Libraries, named `<Name>[-<version>].cql`.
    #[arg(long = "lib-path", value_name = "DIR")]
    lib_paths: Vec<PathBuf>,
    /// A directory to search for Model Infos, named `<Name>[-<version>].xml`.
    #[arg(long = "model-path", value_name = "DIR")]
    model_paths: Vec<PathBuf>,
    /// The edition of CQL to read every Library as. Support for 2.0 is experimental.
    #[arg(long, value_enum, default_value_t = Version::V1_5)]
    language_version: Version,
    /// Leave out `resultTypeName` and `resultTypeSpecifier`.
    #[arg(long)]
    no_result_types: bool,
    /// Leave out `locator`.
    #[arg(long)]
    no_locators: bool,
    /// Leave out `localId`.
    #[arg(long)]
    no_local_ids: bool,
    /// Leave out `signature` on invocations.
    #[arg(long)]
    no_signatures: bool,
    /// Leave out source narrative (`Annotation.s`).
    #[arg(long)]
    no_narrative: bool,
    /// How to print Diagnostics: human-readable on stderr, or one JSON document on stdout.
    #[arg(long, value_enum, default_value_t = Format::Human)]
    diagnostics: Format,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Version {
    #[value(name = "1.5")]
    V1_5,
    #[value(name = "2.0")]
    V2_0,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Human,
    Json,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Compile(args) => run_compile(&args),
        Command::Deps { file } => run_deps(&file),
    };
    result.unwrap_or_else(|error| {
        let _ = writeln!(io::stderr(), "error: {error}");
        ExitCode::FAILURE
    })
}

fn run_compile(args: &CompileArgs) -> io::Result<ExitCode> {
    let mut options = Options::default();
    options.language_version = match args.language_version {
        Version::V1_5 => LanguageVersion::V1_5,
        Version::V2_0 => LanguageVersion::V2_0,
    };
    options.result_types = !args.no_result_types;
    options.locators = !args.no_locators;
    options.local_ids = !args.no_local_ids;
    options.signatures = !args.no_signatures;
    options.narrative = !args.no_narrative;
    let cache = Cache::new(options);
    let resolver = CliResolver::new(args.lib_paths.clone(), args.model_paths.clone());

    let mut roots: HashMap<SourceId, String> = HashMap::new();
    let mut outputs = Outputs {
        dir: &args.out_dir,
        input: String::new(),
        uses: HashMap::new(),
    };
    let mut outcomes = Vec::new();
    for file in &args.files {
        let input = file.display().to_string();
        let mut outcome = Outcome::new(input.clone());
        outputs.input.clone_from(&input);
        match fs::read_to_string(file) {
            Ok(text) => {
                let source = Source::new(input.as_str(), text);
                let compilation = compile(&source, &resolver, &cache);
                outcome.diagnostics = compilation.diagnostics;
                if let Some(elm) = compilation.elm {
                    let mut library = elm.identifier.clone();
                    library.id.get_or_insert_with(|| file_stem(file));
                    outcome.output =
                        outputs.write(&library, &elm, Use::Root, &mut outcome.failures);
                    outcome.library = library.id.map(|name| (name, library.version));
                }
                for elm in &compilation.included {
                    let failures = &mut outcome.failures;
                    let output = outputs.write(&elm.identifier, elm, Use::Included, failures);
                    outcome.included.extend(output);
                }
                for library in &compilation.unchanged {
                    outcome.failures.extend(outputs.rely(library));
                }
                roots.insert(source.id, source.text);
            }
            Err(error) => outcome.failures.push(Failure {
                code: "cli/read-failed",
                message: format!("cannot read {input}: {error}"),
            }),
        }
        outcomes.push(outcome);
    }

    let texts = |id: &SourceId| roots.get(id).cloned().or_else(|| resolver.loaded_text(id));
    match args.diagnostics {
        Format::Human => {
            let color = io::stderr().is_terminal();
            io::stderr().write_all(report::human(&outcomes, &texts, color).as_bytes())?;
        }
        Format::Json => {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{}", report::json(&outcomes, &texts))?;
        }
    }
    Ok(if outcomes.iter().any(Outcome::failed) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// The ELM JSON files of one run.
struct Outputs<'a> {
    dir: &'a Path,
    /// The input file being compiled.
    input: String,
    /// The first use of each file, and the input that has it.
    uses: HashMap<PathBuf, (String, Use)>,
}

/// What an input uses an ELM JSON file for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// It holds the input's own Library.
    Root,
    /// It holds a Library the input includes, as compiled for that input.
    Included,
    /// It is not written for the input, which needs it to hold what compiling an included Library
    /// as an input gives.
    Unchanged,
}

impl Outputs<'_> {
    fn path(&self, library: &VersionedIdentifier) -> PathBuf {
        let name = library.id.as_deref().unwrap_or("Library");
        self.dir.join(output_name(name, library.version.as_deref()))
    }

    /// Writes `elm`, the input's own Library or one it includes, and returns the path. Two inputs
    /// may include the same Library with the same ELM, but a file cannot hold two versions of it.
    fn write(
        &mut self,
        library: &VersionedIdentifier,
        elm: &Library,
        wanted: Use,
        failures: &mut Vec<Failure>,
    ) -> Option<PathBuf> {
        let path = self.path(library);
        let json = elmforge::to_json(elm);
        match (wanted, self.uses.get(&path)) {
            (_, None) | (Use::Root, Some((_, Use::Unchanged))) => {}
            (Use::Root, Some((earlier, Use::Root))) => {
                failures.push(Failure {
                    code: "cli/duplicate-output",
                    message: format!(
                        "{} compiles to {}, which {earlier} already wrote",
                        self.input,
                        path.display()
                    ),
                });
                return None;
            }
            (_, Some((_, Use::Root | Use::Included)))
                if fs::read_to_string(&path).is_ok_and(|written| written == json) =>
            {
                return Some(path);
            }
            (_, Some((earlier, _))) => {
                failures.push(self.incompatible(earlier, library, &path));
                return None;
            }
        }
        match write_elm(&path, &json) {
            Ok(()) => {
                self.uses.insert(path.clone(), (self.input.clone(), wanted));
                Some(path)
            }
            Err(error) => {
                failures.push(Failure {
                    code: "cli/write-failed",
                    message: format!("cannot write {}: {error}", path.display()),
                });
                None
            }
        }
    }

    /// Records that the input needs `library`, one it includes, as compiling that as an input
    /// gives it, and returns the failure if the file has the ELM another input's directive gives.
    fn rely(&mut self, library: &VersionedIdentifier) -> Option<Failure> {
        let path = self.path(library);
        if let Some((earlier, Use::Included)) = self.uses.get(&path) {
            return Some(self.incompatible(earlier, library, &path));
        }
        self.uses
            .entry(path)
            .or_insert_with(|| (self.input.clone(), Use::Unchanged));
        None
    }

    fn incompatible(&self, earlier: &str, library: &VersionedIdentifier, path: &Path) -> Failure {
        Failure {
            code: "cli/duplicate-output",
            message: format!(
                "{} and {earlier} need different ELM in {}, because a \
                 `#DefaultComparisonPrecision` directive changes `{}` for the Libraries that \
                 include it; compile them with separate `--out-dir`s",
                self.input,
                path.display(),
                library.id.as_deref().unwrap_or("Library"),
            ),
        }
    }
}

/// `<Name>-<version>.json`, or `<Name>.json` for an unversioned Library.
fn output_name(name: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("{name}-{version}.json"),
        None => format!("{name}.json"),
    }
}

fn file_stem(file: &Path) -> String {
    file.file_stem().map_or_else(
        || "Library".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    )
}

fn write_elm(path: &Path, json: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, json)
}

fn run_deps(file: &Path) -> io::Result<ExitCode> {
    let text = fs::read_to_string(file).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot read {}: {error}", file.display()),
        )
    })?;
    let dependencies = scan_dependencies(&text);
    let mut stdout = io::stdout().lock();
    for using in &dependencies.usings {
        write!(stdout, "using ")?;
        if let Some(namespace) = &using.namespace {
            write!(stdout, "{namespace}.")?;
        }
        write!(stdout, "{}", using.name)?;
        if let Some(version) = &using.version {
            write!(stdout, " version '{version}'")?;
        }
        writeln!(stdout)?;
    }
    for include in &dependencies.includes {
        write!(stdout, "include ")?;
        if let Some(namespace) = &include.namespace {
            write!(stdout, "{namespace}.")?;
        }
        write!(stdout, "{}", include.name)?;
        if let Some(version) = &include.version {
            write!(stdout, " version '{version}'")?;
        }
        writeln!(stdout)?;
    }
    Ok(ExitCode::SUCCESS)
}
