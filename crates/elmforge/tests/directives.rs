//! Directives and the default comparison precision under CQL 2.0, through the public compile
//! seam (#136).
//!
//! - Directives come first in a Library: `#`, an identifier, and an optional value
//!   (spec: 03-developersguide#directives). The ELM `Library` keeps each as a `DirectiveDef`
//!   with an `identifier` and a `value` (`library.xsd`).
//! - `#DefaultComparisonPrecision` makes a date or time comparison that names no precision
//!   compile to ELM with the given one (03-developersguide#defaultcomparisonprecision). Which
//!   precisions each type has is from 09-b-cqlreference#before, and which operators take one is
//!   from `expression.xsd`.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification. Its grammar allows only a string value, while its examples write a bare
//! `minutes` and words after the precision. Elmforge reads both.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, scan_dependencies, to_json,
};
use serde_json::{Value, json};

/// Included Libraries, by name.
struct Libraries(Vec<(&'static str, String)>);

impl Resolver for Libraries {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let (name, text) = self.0.iter().find(|(name, _)| *name == request.name)?;
        Some(Source::new(format!("{name}.cql"), text.as_str()))
    }
}

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn run(version: LanguageVersion, text: &str) -> Compilation {
    let cache = Cache::new(options(version));
    compile(
        &Source::new("Root.cql", text),
        &Libraries(Vec::new()),
        &cache,
    )
}

/// The ELM JSON of a compilation without errors.
#[track_caller]
fn json_of(compilation: &Compilation) -> Value {
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let elm = compilation
        .elm
        .as_ref()
        .expect("ELM for a Library without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

/// The ELM of `text`, which must compile under 2.0 without any Diagnostic.
#[track_caller]
fn clean(text: &str) -> Value {
    let compilation = run(LanguageVersion::V2_0, text);
    assert_eq!(compilation.diagnostics, [], "{text}");
    json_of(&compilation)
}

fn statement<'a>(elm: &'a Value, name: &str) -> &'a Value {
    let defs = elm["library"]["statements"]["def"]
        .as_array()
        .expect("statements");
    let def = defs.iter().find(|def| def["name"] == name);
    &def.expect("the statement")["expression"]
}

/// Each node with a `precision`, or of a type that takes one, as `(type, precision)`.
fn precisions(node: &Value, found: &mut Vec<(String, Option<String>)>) {
    const TAKE: [&str; 21] = [
        "SameAs",
        "SameOrBefore",
        "SameOrAfter",
        "Before",
        "After",
        "In",
        "Contains",
        "ProperIn",
        "ProperContains",
        "Includes",
        "IncludedIn",
        "ProperIncludes",
        "ProperIncludedIn",
        "Meets",
        "MeetsBefore",
        "MeetsAfter",
        "Overlaps",
        "OverlapsBefore",
        "OverlapsAfter",
        "Starts",
        "Ends",
    ];
    match node {
        Value::Object(fields) => {
            let ty = node["type"].as_str().unwrap_or_default();
            let precision = node["precision"].as_str();
            if TAKE.contains(&ty) || precision.is_some() {
                found.push((ty.to_owned(), precision.map(str::to_owned)));
            }
            fields.values().for_each(|value| precisions(value, found));
        }
        Value::Array(items) => items.iter().for_each(|item| precisions(item, found)),
        _ => {}
    }
}

const PARAMETERS: &str = "parameter D Date\nparameter T DateTime\nparameter U DateTime\n\
                          parameter C Time\nparameter I Interval<DateTime>\n\
                          parameter J Interval<DateTime>\nparameter K Interval<Date>\n\
                          parameter N Interval<Integer>\nparameter L List<DateTime>\n";

/// The precisions in `expression`, in a Library whose default is `default`.
#[track_caller]
fn compared(default: &str, expression: &str) -> Vec<(String, Option<String>)> {
    let elm = clean(&format!(
        "#DefaultComparisonPrecision: '{default}'\nlibrary Root\n{PARAMETERS}define X: {expression}"
    ));
    let mut found = Vec::new();
    precisions(statement(&elm, "X"), &mut found);
    found
}

#[track_caller]
fn applies(default: &str, expression: &str, node: &str, precision: Option<&str>) {
    assert_eq!(
        compared(default, expression),
        [(node.to_owned(), precision.map(str::to_owned))],
        "{expression}"
    );
}

/// Compiles `text` under 2.0 and checks that it gets exactly one error, with `code` on `at`, the
/// `nth` occurrence of that text, and no ELM.
#[track_caller]
fn rejects_at(text: &str, code: Code, at: &str, nth: usize) {
    let compilation = run(LanguageVersion::V2_0, text);
    assert!(compilation.elm.is_none(), "{text}");
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.severity, d.span.range()))
        .collect();
    let start = text.match_indices(at).nth(nth).expect("the text").0;
    assert_eq!(
        found,
        [(code, Severity::Error, start..start + at.len())],
        "{text}: {:?}",
        compilation.diagnostics
    );
}

#[track_caller]
fn rejects(text: &str, code: Code, at: &str) {
    rejects_at(text, code, at, 0);
}

#[test]
fn every_comparison_that_takes_a_precision_gets_the_default() {
    for (expression, node) in [
        ("T same as U", "SameAs"),
        ("T same or before U", "SameOrBefore"),
        ("T on or before U", "SameOrBefore"),
        ("T same or after U", "SameOrAfter"),
        ("I same as J", "SameAs"),
        ("I same or before J", "SameOrBefore"),
        ("T before U", "Before"),
        ("T after U", "After"),
        ("I before J", "Before"),
        ("T before J", "Before"),
        ("I starts after end J", "After"),
        ("T in I", "In"),
        ("T during I", "In"),
        ("T included in I", "In"),
        ("T properly included in I", "ProperIn"),
        ("I contains T", "Contains"),
        ("I includes T", "Contains"),
        ("I properly includes T", "ProperContains"),
        ("I includes J", "Includes"),
        ("I included in J", "IncludedIn"),
        ("I during J", "IncludedIn"),
        ("I properly includes J", "ProperIncludes"),
        ("I properly included in J", "ProperIncludedIn"),
        ("I meets J", "Meets"),
        ("I meets before J", "MeetsBefore"),
        ("I meets after J", "MeetsAfter"),
        ("I overlaps J", "Overlaps"),
        ("I overlaps before J", "OverlapsBefore"),
        ("I overlaps after J", "OverlapsAfter"),
        ("I starts J", "Starts"),
        ("I ends J", "Ends"),
        // Phrases the compiler spells with one of those.
        ("T 3 days before U", "SameAs"),
        ("T 3 days or more before U", "SameOrBefore"),
        ("T more than 3 days after U", "After"),
        ("T 3 days or less before U", "In"),
        ("T within 3 days of U", "In"),
        // A Date compared with a DateTime converts to one.
        ("D before U", "Before"),
    ] {
        applies("minute", expression, node, Some("Minute"));
    }
}

#[test]
fn the_elm_is_that_of_the_written_precision() {
    for (default, written) in [
        ("T before U", "T before minute of U"),
        ("I overlaps J", "I overlaps minute of J"),
        ("T in I", "T in minute of I"),
        ("T same or after U", "T same minute or after U"),
    ] {
        let plain = |mut elm: Value| {
            elm["library"].as_object_mut().unwrap().remove("directives");
            elm
        };
        let compiled = |directive: &str, expression: &str| {
            let mut options = options(LanguageVersion::V2_0);
            options.narrative = false;
            options.locators = false;
            options.local_ids = false;
            let text = format!("{directive}library Root\n{PARAMETERS}define X: {expression}");
            let source = Source::new("Root.cql", text.as_str());
            let compilation = compile(&source, &Libraries(Vec::new()), &Cache::new(options));
            plain(json_of(&compilation))
        };
        assert_eq!(
            compiled("#DefaultComparisonPrecision: 'minute'\n", default),
            compiled("", written)
        );
    }
}

#[test]
fn an_explicit_precision_wins() {
    for (expression, node, precision) in [
        ("T same day as U", "SameAs", "Day"),
        ("T same second or before U", "SameOrBefore", "Second"),
        ("T before month of U", "Before", "Month"),
        ("T in day of I", "In", "Day"),
        ("I contains hour of T", "Contains", "Hour"),
        ("I overlaps millisecond of J", "Overlaps", "Millisecond"),
        ("T 3 days or more before day of U", "SameOrBefore", "Day"),
        ("T 3 days or less before day of U", "In", "Day"),
    ] {
        applies("minute", expression, node, Some(precision));
    }
}

#[test]
fn each_precision_applies_singular_or_plural() {
    for (word, precision) in [
        ("year", "Year"),
        ("month", "Month"),
        ("day", "Day"),
        ("hour", "Hour"),
        ("minute", "Minute"),
        ("second", "Second"),
        ("millisecond", "Millisecond"),
    ] {
        applies(word, "T before U", "Before", Some(precision));
        applies(&format!("{word}s"), "T before U", "Before", Some(precision));
    }
}

#[test]
fn a_precision_the_type_does_not_have_does_not_apply() {
    // spec: 09-b-cqlreference#before: a Date has year, month, and day; a Time has the rest.
    for (default, expression, node, precision) in [
        ("day", "D before D", "Before", Some("Day")),
        ("hour", "D before D", "Before", None),
        ("minute", "D in K", "In", None),
        ("minute", "K overlaps K", "Overlaps", None),
        ("day", "C before C", "Before", None),
        ("minute", "C same as C", "SameAs", Some("Minute")),
    ] {
        applies(default, expression, node, precision);
    }
}

#[test]
fn other_operations_keep_their_meaning() {
    for expression in [
        "T = U",
        "T != U",
        "T ~ U",
        "T < U",
        "T >= U",
        "T between U and U",
        "I = J",
        "date from T",
        "I union J",
        "T + 1 day",
    ] {
        assert_eq!(compared("minute", expression), [], "{expression}");
    }
    // Not over dates and times, or a list, which compares by equality.
    for (expression, node) in [
        ("N overlaps N", "Overlaps"),
        ("1 in N", "In"),
        ("N before N", "Before"),
        ("T in L", "In"),
        ("L contains T", "Contains"),
        ("L includes L", "Includes"),
        ("{1, 2} contains 1", "Contains"),
    ] {
        applies("minute", expression, node, None);
    }
    // A duration's precision is its unit.
    applies(
        "minute",
        "days between T and U",
        "DurationBetween",
        Some("Day"),
    );
    applies(
        "minute",
        "difference in years between T and U",
        "DifferenceBetween",
        Some("Year"),
    );
    applies(
        "minute",
        "month from T",
        "DateTimeComponentFrom",
        Some("Month"),
    );
}

#[test]
fn the_default_reaches_functions_queries_and_parameter_defaults() {
    let elm = clean(
        "#DefaultComparisonPrecision: 'day'\nlibrary Root\n\
         parameter P Boolean default @2020-01-01T10 before @2020-01-02T10\n\
         define function Early(a DateTime, b DateTime): if a before b then 1 else 2\n\
         define Q: ({ @2020-01-01T10 }) A where A same as @2020-01-01T11 return A",
    );
    for (node, expected) in [
        (&elm["library"]["parameters"], "Before"),
        (statement(&elm, "Early"), "Before"),
        (statement(&elm, "Q"), "SameAs"),
    ] {
        let mut found = Vec::new();
        precisions(node, &mut found);
        assert_eq!(found, [(expected.to_owned(), Some("Day".to_owned()))]);
    }
}

#[test]
fn directives_stay_in_the_elm_as_written() {
    let text = "// what this Library needs\n#DefaultComparisonPrecision: minutes\n\
                #\"Other One\": 'it\\'s'\n#AllowFluent\nlibrary Root\ndefine X: 1";
    let compilation = run(LanguageVersion::V2_0, text);
    let elm = json_of(&compilation);
    let defs = elm["library"]["directives"]["def"]
        .as_array()
        .expect("defs");
    let shown: Vec<_> = defs
        .iter()
        .map(|def| (&def["identifier"], def.get("value"), &def["locator"]))
        .collect();
    assert_eq!(
        shown,
        [
            (
                &json!("DefaultComparisonPrecision"),
                Some(&json!("minutes")),
                &json!("2:1-2:36")
            ),
            (
                &json!("Other One"),
                Some(&json!("it's")),
                &json!("3:1-3:21")
            ),
            (&json!("AllowFluent"), None, &json!("4:1-4:12")),
        ]
    );
    // The comment belongs to the directive it precedes.
    let chunk = json!({
        "r": defs[0]["localId"],
        "value": ["#DefaultComparisonPrecision: minutes"],
    });
    assert_eq!(
        defs[0]["annotation"][0]["s"],
        json!({ "value": ["// what this Library needs\n", chunk] })
    );
    assert_eq!(
        elm["library"]["annotation"][0]["s"]["value"],
        json!(["library Root"])
    );
    // Only the directive with a defined meaning has an effect.
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.severity, &text[d.span.range()]))
        .collect();
    assert_eq!(
        found,
        [
            (Code::DirectiveIgnored, Severity::Warning, "\"Other One\""),
            (Code::DirectiveIgnored, Severity::Warning, "AllowFluent"),
        ]
    );
}

#[test]
fn a_directive_keeps_its_meaning_without_metadata() {
    let mut options = options(LanguageVersion::V2_0);
    options.narrative = false;
    options.locators = false;
    options.local_ids = false;
    options.result_types = false;
    options.signatures = false;
    let text = "#DefaultComparisonPrecision: 'day'\nlibrary Root\ndefine X: Now() before Now()";
    let source = Source::new("Root.cql", text);
    let elm = json_of(&compile(
        &source,
        &Libraries(Vec::new()),
        &Cache::new(options),
    ));
    assert_eq!(
        elm["library"]["directives"],
        json!({ "def": [
            { "identifier": "DefaultComparisonPrecision", "value": "day", "annotation": [] }
        ] })
    );
    assert_eq!(statement(&elm, "X")["precision"], "Day");
}

#[test]
fn a_misspelled_name_is_a_warning_with_the_right_one() {
    let text = "#defaultComparisonPrecision: 'day'\nlibrary Root\ndefine X: Now() before Now()";
    let compilation = run(LanguageVersion::V2_0, text);
    let elm = json_of(&compilation);
    assert_eq!(statement(&elm, "X").get("precision"), None);
    assert_eq!(compilation.diagnostics.len(), 1);
    let diagnostic = &compilation.diagnostics[0];
    assert_eq!(diagnostic.code, Code::DirectiveIgnored);
    assert_eq!(
        diagnostic.suggestions[0].replacement,
        "DefaultComparisonPrecision"
    );
}

#[test]
fn a_directive_comes_before_every_declaration() {
    let directive = "#DefaultComparisonPrecision";
    for text in [
        "library Root\n#DefaultComparisonPrecision: 'day'\ndefine X: 1",
        "library Root\n#DefaultComparisonPrecision: minutes\nusing System\ndefine X: 1",
        "library Root\ndefine X: 1\n#DefaultComparisonPrecision: 'day'",
        "library Root\ndefine X: 1\n#DefaultComparisonPrecision\ndefine Y: 1",
    ] {
        rejects(text, Code::UnexpectedToken, directive);
    }
    rejects("library Root\ndefine X: 1 #Foo", Code::UnexpectedToken, "#");
}

#[test]
fn a_directive_is_a_name_and_an_optional_string() {
    for (text, at) in [
        ("#: 'day'\nlibrary Root", ":"),
        ("#'day'\nlibrary Root", "'day'"),
        ("#Foo: bar\nlibrary Root", "bar"),
        ("#Foo: 5\nlibrary Root", "5"),
        ("#Foo 'bar'\nlibrary Root", "'bar'"),
        ("#Foo:\nlibrary Root", "library"),
        ("#DefaultComparisonPrecision: 5\nlibrary Root", "5"),
        ("#DefaultComparisonPrecision:\nlibrary Root", "library"),
        (
            "#DefaultComparisonPrecision: 'day' extra\nlibrary Root",
            "extra",
        ),
        (
            "#DefaultComparisonPrecision: check included libraries\nlibrary Root",
            "included",
        ),
    ] {
        rejects(text, Code::UnexpectedToken, at);
    }
}

#[test]
fn the_precision_must_be_one_that_comparisons_support() {
    for (value, at) in [
        ("'week'", "'week'"),
        ("weeks", "weeks"),
        ("'fortnight'", "'fortnight'"),
        ("fortnight", "fortnight"),
        ("'Minute'", "'Minute'"),
        ("''", "''"),
        ("'minute '", "'minute '"),
        (
            "'minutes some included libraries'",
            "'minutes some included libraries'",
        ),
    ] {
        let text = format!(
            "#DefaultComparisonPrecision: {value}\nlibrary Root\ndefine X: Now() before Now()"
        );
        rejects(&text, Code::DirectiveInvalid, at);
    }
    rejects(
        "#DefaultComparisonPrecision\nlibrary Root",
        Code::DirectiveInvalid,
        "#DefaultComparisonPrecision",
    );
}

#[test]
fn a_library_has_one_default() {
    let same =
        "#DefaultComparisonPrecision: 'day'\n#DefaultComparisonPrecision: 'day'\nlibrary Root";
    rejects_at(
        same,
        Code::DirectiveInvalid,
        "#DefaultComparisonPrecision: 'day'",
        1,
    );
    let text =
        "#DefaultComparisonPrecision: 'day'\n#DefaultComparisonPrecision: hours\nlibrary Root";
    rejects(
        text,
        Code::DirectiveInvalid,
        "#DefaultComparisonPrecision: hours",
    );
    let compilation = run(LanguageVersion::V2_0, text);
    let label = &compilation.diagnostics[0].labels[0];
    assert_eq!(
        &text[label.span.range()],
        "#DefaultComparisonPrecision: 'day'"
    );
}

#[test]
fn an_inclusion_behavior_also_applies_the_default_locally() {
    // What it does to included Libraries is in `precision_policies.rs`.
    for behavior in ["default", "override", "check"] {
        let clause = format!("{behavior} included libraries");
        for value in [
            format!("minutes {clause}"),
            format!("'minutes' {clause}"),
            format!("'minutes {clause}'"),
        ] {
            let elm = clean(&format!(
                "#DefaultComparisonPrecision: {value}\nlibrary Root\ndefine X: Now() before Now()"
            ));
            assert_eq!(statement(&elm, "X")["precision"], "Minute", "{value}");
        }
    }
}

#[test]
fn a_directive_has_one_inclusion_behavior() {
    for (inside, after) in [
        ("override", "check"),
        ("check", "default"),
        // Two that agree are still two.
        ("override", "override"),
    ] {
        let second = format!("{after} included libraries");
        let text = format!(
            "#DefaultComparisonPrecision: 'minute {inside} included libraries' {second}\n\
             library Root\ndefine X: Now() before Now()"
        );
        let occurrence = usize::from(inside == after);
        rejects_at(&text, Code::DirectiveInvalid, &second, occurrence);
    }
}

#[test]
fn a_directive_needs_cql_2_0() {
    for directive in [
        "#DefaultComparisonPrecision: 'day'",
        "#DefaultComparisonPrecision: minutes",
        "#DefaultComparisonPrecision: 'day' default included libraries",
        "#DefaultComparisonPrecision: 5",
        "# AllowFluent",
    ] {
        let text = format!("{directive}\nlibrary Root\ndefine X: Now() before Now()");
        let compilation = run(LanguageVersion::V1_5, &text);
        assert!(compilation.elm.is_none());
        let found: Vec<_> = compilation
            .diagnostics
            .iter()
            .map(|d| (d.code, &text[d.span.range()]))
            .collect();
        assert_eq!(found, [(Code::LanguageVersionRequired, directive)]);
    }
    // A directive after a declaration is not CQL in either version.
    let compilation = run(LanguageVersion::V1_5, "library Root\n#Foo\ndefine X: 1");
    assert_eq!(compilation.diagnostics[0].code, Code::InvalidCharacter);
}

#[test]
fn the_dependency_scan_reads_past_directives() {
    let dependencies = scan_dependencies(
        "#DefaultComparisonPrecision: 'day' check included libraries\n#Foo\nlibrary Root\n\
         include Shared version '1'",
    );
    assert_eq!(dependencies.includes.len(), 1);
    assert_eq!(dependencies.includes[0].name, "Shared");
}

#[test]
fn without_directives_the_elm_is_the_same_under_both_versions() {
    let text = format!(
        "library Root\n{PARAMETERS}define X: T before U\ndefine Y: I overlaps day of J\n\
         define function F(a DateTime): a in I"
    );
    let json = |version| {
        let compilation = run(version, &text);
        assert_eq!(compilation.diagnostics, []);
        to_json(compilation.elm.as_ref().expect("ELM"))
    };
    let elm = json(LanguageVersion::V2_0);
    assert_eq!(elm, json(LanguageVersion::V1_5));
    assert!(!elm.contains("directives"));
    assert!(!elm.contains("Minute"));
}

/// The precision of `X` in the root `name` of `libraries`, compiled with `cache`.
#[track_caller]
fn root_precision(libraries: &Libraries, name: &str, cache: &Cache) -> Option<String> {
    let (_, text) = libraries.0.iter().find(|(n, _)| *n == name).expect("root");
    let source = Source::new(format!("{name}.cql"), text.as_str());
    let compilation = compile(&source, libraries, cache);
    assert_eq!(compilation.diagnostics, []);
    let elm = json_of(&compilation);
    statement(&elm, "X")["precision"]
        .as_str()
        .map(str::to_owned)
}

#[test]
fn the_default_is_local_to_its_library() {
    let library = |directive: &str, name: &str, include: &str| {
        format!(
            "{directive}library {name}\n{include}define X: Now() before Now()\n\
             define function F(a DateTime): a before Now()"
        )
    };
    let day = "#DefaultComparisonPrecision: 'day'\n";
    let hour = "#DefaultComparisonPrecision: 'hour'\n";
    let libraries = Libraries(vec![
        ("Plain", library("", "Plain", "")),
        ("Daily", library(day, "Daily", "")),
        // A default over an include without one, the reverse, and two that differ.
        ("DayRoot", library(day, "DayRoot", "include Plain\n")),
        ("PlainRoot", library("", "PlainRoot", "include Daily\n")),
        ("HourRoot", library(hour, "HourRoot", "include Daily\n")),
    ]);
    let expected = [
        ("DayRoot", Some("Day")),
        ("PlainRoot", None),
        ("HourRoot", Some("Hour")),
        ("Plain", None),
        ("Daily", Some("Day")),
    ];
    // In both orders, sharing a cache, and each with a cache of its own.
    let shared = [(); 2].map(|()| Cache::new(options(LanguageVersion::V2_0)));
    for (name, precision) in expected {
        let fresh = Cache::new(options(LanguageVersion::V2_0));
        for cache in [&fresh, &shared[0]] {
            assert_eq!(
                root_precision(&libraries, name, cache).as_deref(),
                precision
            );
        }
    }
    for (name, precision) in expected.into_iter().rev() {
        assert_eq!(
            root_precision(&libraries, name, &shared[1]).as_deref(),
            precision,
            "{name}"
        );
    }
}

#[test]
fn a_bound_value_takes_the_default_of_the_including_library() {
    let shared = "#DefaultComparisonPrecision: 'hour'\nlibrary Shared\nparameter Early Boolean";
    let libraries = Libraries(vec![("Shared", shared.to_owned())]);
    let source = Source::new(
        "Root.cql",
        "#DefaultComparisonPrecision: 'day'\nlibrary Root\n\
         include Shared bind { Early: AsOf before Now() }\nparameter AsOf DateTime",
    );
    let cache = Cache::new(options(LanguageVersion::V2_0));
    let elm = json_of(&compile(&source, &libraries, &cache));
    let mut found = Vec::new();
    precisions(&elm["library"]["includes"], &mut found);
    assert_eq!(found, [("Before".to_owned(), Some("Day".to_owned()))]);
}
