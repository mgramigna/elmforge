//! How a `#DefaultComparisonPrecision` directive applies to included Libraries under CQL 2.0,
//! through the public compile seam (#137).
//!
//! - `default`, `override`, and `check included libraries` are from
//!   03-developersguide#defaultcomparisonprecision. Without one, a directive is local.
//! - The specification does not say how a policy reaches a Library through another, or what
//!   happens when two paths give one Library different precisions. The README records what
//!   Elmforge does.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification.
#![cfg(test)]

use std::sync::Barrier;
use std::thread;

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Source, Span, compile, to_json,
};
use serde_json::Value;

/// Libraries by name, each with its text.
struct Libraries(Vec<(String, String)>);

impl Resolver for Libraries {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        self.source(request.name)
    }
}

impl Libraries {
    /// Each `(name, directive value, includes)`, with a comparison `X` that names no precision
    /// and `Explicit` that does. An empty value is no directive.
    fn new(libraries: &[(&str, &str, &[&str])]) -> Self {
        let text = |&(name, value, includes): &(&str, &str, &[&str])| {
            let directive = match value {
                "" => String::new(),
                value => format!("#DefaultComparisonPrecision: {value}\n"),
            };
            let includes: Vec<_> = includes.iter().map(|i| format!("include {i}\n")).collect();
            let includes = includes.concat();
            let text = format!(
                "{directive}library {name} version '1'\n{includes}\
                 define X: Now() before Now()\ndefine Explicit: Now() before hour of Now()\n"
            );
            (name.to_owned(), text)
        };
        Self(libraries.iter().map(text).collect())
    }

    /// Replaces the definitions of `name`.
    fn defining(mut self, name: &str, definitions: &str) -> Self {
        let (_, text) = self.0.iter_mut().find(|(n, _)| n == name).expect("name");
        let start = text.find("define").expect("a definition");
        text.replace_range(start.., definitions);
        self
    }

    fn source(&self, name: &str) -> Option<Source> {
        let (name, text) = self.0.iter().find(|(n, _)| n == name)?;
        Some(Source::new(format!("{name}.cql"), text.as_str()))
    }

    fn compile(&self, root: &str, cache: &Cache) -> Compilation {
        compile(&self.source(root).expect("the root"), self, cache)
    }

    /// `root` compiled with a cache of its own.
    fn clean(&self, root: &str) -> Compilation {
        self.compile(root, &cache())
    }

    /// The text a span covers, after the name of its source.
    fn at(&self, span: &Span) -> String {
        let source = span.source.as_str();
        let name = source.strip_suffix(".cql").expect("a Library");
        let text = self.source(name).expect("the source").text;
        format!("{name}: {}", &text[span.range()])
    }

    /// Compiles `root`, which must fail with exactly `expected` precision conflicts, each as the
    /// place it is reported at and its labels.
    #[track_caller]
    fn conflicts(&self, root: &str, expected: &[(&str, &[&str])]) {
        let compilation = self.clean(root);
        assert!(compilation.elm.is_none());
        assert_eq!(compilation.included, []);
        assert_eq!(compilation.unchanged, []);
        let found: Vec<(String, Vec<String>)> = compilation
            .diagnostics
            .iter()
            .map(|d| {
                assert_eq!(d.code, Code::DirectivePrecisionConflict, "{d:?}");
                let labels = d.labels.iter().map(|label| self.at(&label.span)).collect();
                (self.at(&d.span), labels)
            })
            .collect();
        let expected: Vec<(String, Vec<String>)> = expected
            .iter()
            .map(|(at, labels)| {
                let labels = labels.iter().map(|&label| label.to_owned()).collect();
                ((*at).to_owned(), labels)
            })
            .collect();
        assert_eq!(found, expected);
    }

    /// The precision of `X` in `root` and in every other Library as `root` needs it: from
    /// [`Compilation::included`], or else from compiling it on its own.
    #[track_caller]
    fn effective(&self, root: &str) -> Vec<(String, String)> {
        let compilation = self.clean(root);
        assert_eq!(compilation.diagnostics, []);
        let from = |name: &str| {
            if let Some(library) = compilation
                .included
                .iter()
                .find(|library| library.identifier.id.as_deref() == Some(name))
            {
                return precision(library, "X");
            }
            let alone = if name == root {
                compilation.elm.clone()
            } else {
                assert!(unchanged_names(&compilation).contains(&name), "{name}");
                self.clean(name).elm
            };
            precision(&alone.expect("ELM"), "X")
        };
        self.0
            .iter()
            .map(|(name, _)| (name.clone(), from(name)))
            .collect()
    }

    #[track_caller]
    fn compares(&self, root: &str, expected: &[(&str, &str)]) {
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|&(name, precision)| (name.to_owned(), precision.to_owned()))
            .collect();
        assert_eq!(self.effective(root), expected);
    }
}

fn cache() -> Cache {
    let mut options = Options::default();
    options.language_version = LanguageVersion::V2_0;
    Cache::new(options)
}

fn json(library: &elmforge::elm::Library) -> Value {
    serde_json::from_str(&to_json(library)).expect("ELM JSON")
}

/// The `precision` of the definition `name`; `-` for none.
fn precision(library: &elmforge::elm::Library, name: &str) -> String {
    let elm = json(library);
    let definitions = elm["library"]["statements"]["def"].as_array().expect("def");
    let definition = definitions.iter().find(|def| def["name"] == name);
    definition.expect("the definition")["expression"]["precision"]
        .as_str()
        .unwrap_or("-")
        .to_owned()
}

fn included_names(compilation: &Compilation) -> Vec<&str> {
    let ids = compilation.included.iter();
    ids.filter_map(|library| library.identifier.id.as_deref())
        .collect()
}

fn unchanged_names(compilation: &Compilation) -> Vec<&str> {
    let ids = compilation.unchanged.iter();
    ids.filter_map(|library| library.id.as_deref()).collect()
}

const DEFAULT: &str = "'minute' default included libraries";
const OVERRIDE: &str = "'minute' override included libraries";
const CHECK: &str = "'minute' check included libraries";

#[test]
fn each_policy_meets_an_absent_matching_or_conflicting_directive() {
    for (policy, own, expected) in [
        ("", "", "-"),
        ("", "'day'", "Day"),
        ("'minute'", "", "-"),
        ("'minute'", "'day'", "Day"),
        (DEFAULT, "", "Minute"),
        (DEFAULT, "minutes", "Minute"),
        (DEFAULT, "'day'", "Day"),
        (OVERRIDE, "", "Minute"),
        (OVERRIDE, "minutes", "Minute"),
        (OVERRIDE, "'day'", "Minute"),
        (CHECK, "", "Minute"),
        // The singular and the plural are the same precision.
        (CHECK, "minutes", "Minute"),
        (CHECK, "'minute'", "Minute"),
    ] {
        let libraries = Libraries::new(&[("Root", policy, &["Shared"]), ("Shared", own, &[])]);
        let root = if policy.is_empty() { "-" } else { "Minute" };
        libraries.compares("Root", &[("Root", root), ("Shared", expected)]);
        // Only a Library that a policy changes comes with the root.
        let compilation = libraries.clean("Root");
        let changed = match (own, expected) {
            ("" | "'day'", "Minute") => vec!["Shared"],
            _ => vec![],
        };
        assert_eq!(included_names(&compilation), changed, "{policy} {own}");
        for library in compilation.elm.iter().chain(&compilation.included) {
            assert_eq!(precision(library, "Explicit"), "Hour");
        }
    }
    let day = Libraries::new(&[("Root", CHECK, &["Shared"]), ("Shared", "'day'", &[])]);
    day.conflicts(
        "Root",
        &[(
            "Root: include Shared",
            &[
                "Root: #DefaultComparisonPrecision: 'minute' check included libraries",
                "Shared: #DefaultComparisonPrecision: 'day'",
            ],
        )],
    );
}

#[test]
fn the_clause_can_be_inside_the_string() {
    let policy = "'minutes override included libraries'";
    let libraries = Libraries::new(&[("Root", policy, &["Shared"]), ("Shared", "'day'", &[])]);
    libraries.compares("Root", &[("Root", "Minute"), ("Shared", "Minute")]);
}

#[test]
fn a_changed_library_is_as_if_it_wrote_the_precision() {
    let definitions = |at: &str| {
        format!(
            "parameter P Boolean default @2020-01-01T10 before {at}@2020-01-02T10\n\
             define function F(a DateTime): a before {at}Now()\n\
             define Dates: @2020-01-01 before @2020-01-02\n"
        )
    };
    let bare = |library: &elmforge::elm::Library| {
        let mut elm = json(library);
        elm["library"].as_object_mut().unwrap().remove("directives");
        elm
    };
    let mut options = Options::default();
    options.language_version = LanguageVersion::V2_0;
    options.narrative = false;
    options.locators = false;
    options.local_ids = false;
    let cache = Cache::new(options);
    let shared = &[
        ("Root", OVERRIDE, &["Shared"][..]),
        ("Shared", "'day'", &[]),
    ];
    let policy = Libraries::new(shared).defining("Shared", &definitions(""));
    let changed = &policy.compile("Root", &cache).included[0];
    // It keeps the directive it wrote, and only that.
    assert_eq!(
        json(changed)["library"]["directives"]["def"][0]["value"],
        "day"
    );
    let written = Libraries::new(&[("Shared", "", &[])]);
    let written = written.defining("Shared", &definitions("minute of "));
    let written = written.compile("Shared", &cache).elm.expect("ELM");
    assert_eq!(bare(changed), bare(&written));
}

#[test]
fn a_policy_reaches_nested_includes() {
    for (policy, a, b, expected) in [
        // Through a Library without a directive.
        (DEFAULT, "", "", ["Minute", "Minute"]),
        (DEFAULT, "", "'day'", ["Minute", "Day"]),
        (OVERRIDE, "", "'day'", ["Minute", "Minute"]),
        (CHECK, "", "'minute'", ["Minute", "Minute"]),
        // Through one whose directive is local.
        (DEFAULT, "'day'", "", ["Day", "Minute"]),
        (OVERRIDE, "'day'", "", ["Minute", "Minute"]),
        (CHECK, "'minute'", "", ["Minute", "Minute"]),
        ("'minute'", "'day'", "", ["Day", "-"]),
        // Through one with a policy of its own.
        ("", "'day' default included libraries", "", ["Day", "Day"]),
        (
            DEFAULT,
            "'day' default included libraries",
            "",
            ["Day", "Day"],
        ),
        (
            DEFAULT,
            "'day' override included libraries",
            "'hour'",
            ["Day", "Day"],
        ),
        (
            OVERRIDE,
            "'day' override included libraries",
            "'hour'",
            ["Minute", "Minute"],
        ),
        (
            OVERRIDE,
            "'day' check included libraries",
            "'hour'",
            ["Minute", "Minute"],
        ),
    ] {
        let libraries =
            Libraries::new(&[("Root", policy, &["A"]), ("A", a, &["B"]), ("B", b, &[])]);
        let root = if policy.is_empty() { "-" } else { "Minute" };
        libraries.compares(
            "Root",
            &[("Root", root), ("A", expected[0]), ("B", expected[1])],
        );
    }
}

#[test]
fn a_library_that_only_compiles_under_the_root_comes_with_it() {
    // `Mid` rejects `Shared`, or gets two precisions for it, until the root's policy decides.
    let day = "'day' default included libraries";
    for (root, mid, other, shared) in [
        (OVERRIDE, CHECK, "", "'day'"),
        (OVERRIDE, "", day, ""),
        // Nothing in `Mid` itself sets a policy, and the root only gives a default.
        (day, "", day, ""),
    ] {
        let libraries = Libraries::new(&[
            ("Root", root, &["Mid"]),
            ("Mid", mid, &["Other", "Shared"]),
            ("Other", other, &["Shared"]),
            ("Shared", shared, &[]),
        ])
        .defining("Mid", "define X: Now() before minute of Now()");
        assert!(libraries.clean("Mid").has_errors());
        let compilation = libraries.clean("Root");
        assert_eq!(compilation.diagnostics, []);
        assert!(included_names(&compilation).contains(&"Mid"));
        // Every other Library comes with the root or compiles on its own.
        libraries.effective("Root");
    }
    // One that a policy neither changes nor rescues does not come with the root.
    let libraries = Libraries::new(&[
        ("Root", OVERRIDE, &["Mid"]),
        ("Mid", CHECK, &["Shared"]),
        ("Shared", "", &[]),
    ]);
    let compilation = libraries.clean("Root");
    assert_eq!(included_names(&compilation), ["Shared"]);
    assert_eq!(unchanged_names(&compilation), ["Mid"]);
}

#[test]
fn every_included_library_is_changed_or_unchanged_once() {
    let libraries = Libraries::new(&[
        ("Root", DEFAULT, &["B version '1'", "A"]),
        ("A", "", &["B", "C"]),
        ("B", "'day'", &["C"]),
        ("C", "'hour'", &[]),
    ]);
    let cache = cache();
    for _ in 0..2 {
        let compilation = libraries.compile("Root", &cache);
        assert_eq!(included_names(&compilation), ["A"]);
        // Asking for a version or not makes no second entry.
        let unchanged: Vec<_> = compilation
            .unchanged
            .iter()
            .map(|library| (library.id.as_deref(), library.version.as_deref()))
            .collect();
        assert_eq!(unchanged, [(Some("B"), Some("1")), (Some("C"), Some("1"))]);
    }
}

#[test]
fn a_check_holds_at_any_depth() {
    let check = "Root: #DefaultComparisonPrecision: 'minute' check included libraries";
    for a in ["", "'minute'", "minutes override included libraries"] {
        let libraries = Libraries::new(&[
            ("Root", CHECK, &["A"]),
            ("A", a, &["B"]),
            ("B", "'day'", &[]),
        ]);
        libraries.conflicts(
            "Root",
            &[(
                "A: include B",
                &[check, "B: #DefaultComparisonPrecision: 'day'"],
            )],
        );
    }
    // Each Library with another precision is reported once, where the check first meets it.
    let libraries = Libraries::new(&[
        ("Root", CHECK, &["A", "B"]),
        ("A", "'hour'", &["B"]),
        ("B", "'day'", &[]),
    ]);
    let a = "A: #DefaultComparisonPrecision: 'hour'";
    let b = "B: #DefaultComparisonPrecision: 'day'";
    libraries.conflicts(
        "Root",
        &[
            ("Root: include A", &[check, a]),
            ("Root: include B", &[check, b]),
        ],
    );
    // A policy starts at the Library that sets it, whatever includes that one.
    let nested = Libraries::new(&[
        ("Root", "", &["A"]),
        ("A", CHECK, &["B"]),
        ("B", "'day'", &[]),
    ]);
    nested.conflicts(
        "Root",
        &[(
            "A: include B",
            &[
                "A: #DefaultComparisonPrecision: 'minute' check included libraries",
                b,
            ],
        )],
    );
}

#[test]
fn a_diamond_whose_paths_agree_compiles() {
    for (root, a, expected) in [
        (OVERRIDE, "'day' override included libraries", "Minute"),
        (DEFAULT, "'day'", "Minute"),
        (CHECK, "'minute' default included libraries", "Minute"),
        ("", "'day'", "-"),
    ] {
        for includes in [["A", "B"], ["B", "A"]] {
            let libraries =
                Libraries::new(&[("Root", root, &includes), ("A", a, &["B"]), ("B", "", &[])]);
            let effective = libraries.effective("Root");
            assert_eq!(effective[2], ("B".to_owned(), expected.to_owned()));
        }
    }
}

#[test]
fn a_diamond_whose_paths_differ_is_an_error_in_any_include_order() {
    let day = "'day' override included libraries";
    let a = "A: #DefaultComparisonPrecision: 'day' override included libraries";
    for includes in [["A", "B"], ["B", "A"]] {
        // Straight from a root without a policy, and through one with a policy.
        let libraries =
            Libraries::new(&[("Root", "", &includes), ("A", day, &["B"]), ("B", "", &[])]);
        libraries.conflicts("Root", &[("Root: include B", &["A: include B", a])]);
        let libraries = Libraries::new(&[
            ("Root", DEFAULT, &includes),
            ("A", day, &["B"]),
            ("B", "", &[]),
        ]);
        let root = "Root: #DefaultComparisonPrecision: 'minute' default included libraries";
        libraries.conflicts("Root", &[("Root: include B", &["A: include B", root, a])]);
        // `include B version '1'` finds the same Library as `include B`.
        let versioned = includes.map(|name| if name == "B" { "B version '1'" } else { name });
        let libraries =
            Libraries::new(&[("Root", "", &versioned), ("A", day, &["B"]), ("B", "", &[])]);
        libraries.conflicts(
            "Root",
            &[("Root: include B version '1'", &["A: include B", a])],
        );
    }
    // Neither path is the root's.
    for includes in [["A", "C"], ["C", "A"]] {
        let libraries = Libraries::new(&[
            ("Root", "", &includes),
            ("A", day, &["B"]),
            ("C", "'hour' default included libraries", &["B"]),
            ("B", "", &[]),
        ]);
        let c = "C: #DefaultComparisonPrecision: 'hour' default included libraries";
        libraries.conflicts("Root", &[("A: include B", &["C: include B", a, c])]);
    }
}

#[test]
fn a_difference_that_changes_no_comparison_is_not_a_conflict() {
    // Two Dates have no minute, and an Integer no precision at all.
    for definitions in [
        "define X: @2020-01-01 before @2020-01-02",
        "define X: Interval[1, 2] overlaps Interval[2, 3]",
        "define X: Now() before hour of Now()",
        "define X: Now() < Now()",
    ] {
        let libraries = Libraries::new(&[
            ("Root", "", &["A", "B"]),
            ("A", OVERRIDE, &["B"]),
            ("B", "", &[]),
        ]);
        let compilation = libraries.defining("B", definitions).clean("Root");
        assert_eq!(compilation.diagnostics, [], "{definitions}");
        assert_eq!(included_names(&compilation), [""; 0]);
    }
    // Losing a precision is a change too.
    let libraries = Libraries::new(&[("Root", OVERRIDE, &["B"]), ("B", "'day'", &[])]);
    let compilation = libraries
        .defining("B", "define X: @2020-01-01 before @2020-01-02")
        .clean("Root");
    assert_eq!(precision(&compilation.included[0], "X"), "-");
}

#[test]
fn an_invalid_directive_is_the_only_error() {
    let libraries = Libraries::new(&[("Root", CHECK, &["Shared"]), ("Shared", "'week'", &[])]);
    let compilation = libraries.clean("Root");
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::DirectiveInvalid]);
}

/// Every kind of root over the same Libraries: they agree on nothing.
fn many_roots() -> (Libraries, Vec<String>) {
    let mut libraries = Libraries::new(&[
        ("A", "", &["B", "C"]),
        ("B", "", &["C"]),
        ("C", "'day'", &[]),
        ("P", "'hour' default included libraries", &["B"]),
    ]);
    let mut roots: Vec<String> = ["A", "B", "C", "P"].map(str::to_owned).to_vec();
    for precision in ["minute", "second"] {
        for (at, policy) in ["", "default", "override", "check"].into_iter().enumerate() {
            let value = match policy {
                "" => format!("'{precision}'"),
                policy => format!("'{precision}' {policy} included libraries"),
            };
            // The second includes `P` too, so that `B` is reached under two policies.
            for (suffix, includes) in [("", &["A", "C"][..]), ("Diamond", &["P", "A"])] {
                let name = format!("{precision}{at}{suffix}");
                libraries
                    .0
                    .extend(Libraries::new(&[(&name, &value, includes)]).0);
                roots.push(name);
            }
        }
    }
    (libraries, roots)
}

#[test]
fn a_shared_cache_gives_what_a_clean_one_does_in_any_order() {
    let (libraries, roots) = many_roots();
    let clean: Vec<_> = roots.iter().map(|root| libraries.clean(root)).collect();
    // The roots do differ, in ELM and in errors.
    assert!(clean.iter().any(Compilation::has_errors));
    assert!(clean.iter().any(|c| !c.included.is_empty()));
    for (first, one) in roots.iter().zip(&clean) {
        for (second, other) in roots.iter().zip(&clean) {
            let cache = cache();
            for (root, expected) in [(first, one), (second, other), (first, one)] {
                let shared = libraries.compile(root, &cache);
                assert_eq!(shared, *expected, "{root} with {first} then {second}");
            }
        }
    }
}

#[test]
fn concurrent_compiles_give_what_clean_ones_do() {
    let (libraries, roots) = many_roots();
    let clean: Vec<_> = roots.iter().map(|root| libraries.clean(root)).collect();
    for _ in 0..20 {
        let (cache, barrier) = (&cache(), &Barrier::new(roots.len()));
        let libraries = &libraries;
        thread::scope(|scope| {
            for (root, expected) in roots.iter().zip(&clean) {
                scope.spawn(move || {
                    barrier.wait();
                    assert_eq!(libraries.compile(root, cache), *expected, "{root}");
                });
            }
        });
    }
}

#[test]
fn warnings_of_an_included_library_are_reported_once() {
    let libraries = Libraries::new(&[
        ("Root", OVERRIDE, &["A", "B"]),
        ("A", "", &["B"]),
        ("B", "'day'\n#Other", &[]),
    ]);
    let cache = cache();
    for _ in 0..2 {
        let compilation = libraries.compile("Root", &cache);
        let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [Code::DirectiveIgnored]);
        assert_eq!(included_names(&compilation), ["A", "B"]);
    }
}

#[test]
fn without_directives_nothing_changes_under_either_version() {
    let libraries = Libraries::new(&[("Root", "", &["A", "B"]), ("A", "", &["B"]), ("B", "", &[])]);
    let older = libraries.compile("Root", &Cache::default());
    let newer = libraries.clean("Root");
    assert_eq!(older, newer);
    assert_eq!(newer.included, []);
    let text = to_json(newer.elm.as_ref().expect("ELM"));
    assert_eq!(text, to_json(older.elm.as_ref().expect("ELM")));
    assert!(!text.contains("directives"));
}

#[test]
fn a_policy_needs_cql_2_0() {
    let libraries = Libraries::new(&[("Root", CHECK, &["Shared"]), ("Shared", "'day'", &[])]);
    let compilation = libraries.compile("Root", &Cache::default());
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::LanguageVersionRequired; 2]);
}
