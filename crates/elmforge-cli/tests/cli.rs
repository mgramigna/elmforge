//! Runs the `elmforge` binary on temporary corpus directories.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside `#[test]` fns should fail the test on setup errors"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn elmforge(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elmforge"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn corpus(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

const GOOD: &str = "library Good version '1.0'\ndefine X: 1 + 2\n";
const OTHER: &str = "library Other\ndefine Y: true\n";
const BAD: &str = "library Bad version '1'\ndefine X: Missing\n";

#[test]
fn compiles_a_corpus_into_name_version_files() {
    let dir = corpus(&[("Good.cql", GOOD), ("other.cql", OTHER)]);
    let output = elmforge(
        dir.path(),
        &["compile", "Good.cql", "other.cql", "--out-dir", "out"],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");

    let good = read_json(&dir.path().join("out/Good-1.0.json"));
    assert_eq!(
        good["library"]["identifier"],
        json!({"id": "Good", "version": "1.0"})
    );
    let statements = &good["library"]["statements"]["def"];
    assert_eq!(statements[0]["name"], "X");
    assert_eq!(statements[0]["expression"]["type"], "Add");
    // An unversioned Library is written as `<Name>.json`.
    let other = read_json(&dir.path().join("out/Other.json"));
    assert_eq!(other["library"]["identifier"], json!({"id": "Other"}));
    let mut written: Vec<_> = fs::read_dir(dir.path().join("out"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    assert_eq!(written, ["Good-1.0.json", "Other.json"]);
}

#[test]
fn any_failing_library_fails_the_run_but_the_rest_still_compile() {
    let dir = corpus(&[("Good.cql", GOOD), ("Bad.cql", BAD)]);
    let output = elmforge(dir.path(), &["compile", "Bad.cql", "Good.cql"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(dir.path().join("Good-1.0.json").is_file());
    assert!(!dir.path().join("Bad-1.json").exists());
}

#[test]
fn cql_2_operators_require_opt_in_and_keep_their_operands_without_metadata() {
    let dir = corpus(&[(
        "Bounds.cql",
        "library Bounds\nvalueset \"VS\": 'http://example.invalid/vs'\n\
         define X: Slice({1, 2}, -1)\ndefine Y: 'ab'.matchesFull('a|b')\n\
         define A: 1 ~in {2.5}\ndefine B: {'A'} ~contains 'a'\n\
         define C: 'a' ~in \"VS\"\ndefine D: \"VS\" ~contains 'a'",
    )]);
    let old = elmforge(
        dir.path(),
        &["compile", "Bounds.cql", "--diagnostics", "json"],
    );
    assert_eq!(old.status.code(), Some(1));
    let document: Value = serde_json::from_slice(&old.stdout).unwrap();
    let diagnostics = document["libraries"][0]["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 6);
    for (diagnostic, (line, column)) in
        diagnostics
            .iter()
            .zip([(3, 11), (4, 11), (5, 13), (6, 17), (7, 15), (8, 16)])
    {
        assert_eq!(diagnostic["code"], "version/required");
        assert_eq!(
            diagnostic["span"]["startPosition"],
            json!({"line": line, "column": column})
        );
    }
    assert!(!dir.path().join("Bounds.json").exists());

    let new = elmforge(
        dir.path(),
        &[
            "compile",
            "Bounds.cql",
            "--language-version",
            "2.0",
            "--no-result-types",
            "--no-locators",
            "--no-local-ids",
            "--no-signatures",
            "--no-narrative",
        ],
    );
    assert!(new.status.success(), "{}", stderr(&new));
    let document = read_json(&dir.path().join("Bounds.json"));
    let defs = &document["library"]["statements"]["def"];
    let slice = &defs[0]["expression"];
    assert_eq!(slice["type"], "Slice");
    assert_eq!(slice["source"]["element"][1]["value"], "2");
    assert_eq!(slice["startIndex"]["type"], "Negate");
    assert_eq!(slice["startIndex"]["operand"]["value"], "1");
    assert_eq!(slice["endIndex"]["type"], "Null");

    let matches = &defs[1]["expression"];
    assert_eq!(matches["type"], "Matches");
    assert_eq!(matches["operand"][0]["value"], "ab");
    let pattern = &matches["operand"][1];
    assert_eq!(pattern["type"], "Concatenate");
    let prefix = &pattern["operand"][0];
    assert_eq!(prefix["type"], "Concatenate");
    assert_eq!(prefix["operand"][0]["value"], "^(?:");
    assert_eq!(prefix["operand"][1]["value"], "a|b");
    assert_eq!(pattern["operand"][1]["value"], ")$");

    let inside = &defs[2]["expression"];
    assert_eq!(inside["type"], "EquivalentIn");
    assert_eq!(inside["operand"][0]["type"], "ToDecimal");
    assert_eq!(inside["operand"][1]["element"][0]["value"], "2.5");
    let contains = &defs[3]["expression"];
    assert_eq!(contains["type"], "EquivalentContains");
    assert_eq!(contains["operand"][0]["element"][0]["value"], "A");
    assert_eq!(contains["operand"][1]["value"], "a");
    for expression in [inside, contains] {
        assert_eq!(expression["signature"], json!([]));
        assert!(expression.get("resultTypeName").is_none());
        assert!(expression["operand"][0].get("localId").is_none());
    }

    let in_vs = &defs[4]["expression"];
    assert_eq!(in_vs["type"], "InValueSet");
    assert_eq!(in_vs["code"]["value"], "a");
    assert_eq!(in_vs["valueset"]["name"], "VS");
    let vs_contains = &defs[5]["expression"];
    assert_eq!(vs_contains["type"], "ValueSetContains");
    assert_eq!(vs_contains["valueset"]["name"], "VS");
    assert_eq!(vs_contains["code"]["value"], "a");
    for expression in [in_vs, vs_contains] {
        assert_eq!(expression["signature"], json!([]));
        assert!(expression.get("resultTypeName").is_none());
        assert!(expression["valueset"].get("localId").is_none());
        assert!(expression["code"].get("localId").is_none());
    }
}

#[test]
fn metadata_flags_drop_their_fields() {
    let dir = corpus(&[("Good.cql", GOOD)]);
    let full = elmforge(dir.path(), &["compile", "Good.cql", "--out-dir", "full"]);
    assert!(full.status.success(), "{}", stderr(&full));
    let text = fs::read_to_string(dir.path().join("full/Good-1.0.json")).unwrap();
    for field in [
        "\"localId\"",
        "\"locator\"",
        "\"resultTypeName\"",
        "\"signature\":[{",
        "\"s\":{",
    ] {
        assert!(text.contains(field), "{field} missing from {text}");
    }

    let bare = elmforge(
        dir.path(),
        &[
            "compile",
            "Good.cql",
            "--out-dir",
            "bare",
            "--no-result-types",
            "--no-locators",
            "--no-local-ids",
            "--no-signatures",
            "--no-narrative",
            "--language-version",
            "1.5",
        ],
    );
    assert!(bare.status.success(), "{}", stderr(&bare));
    let text = fs::read_to_string(dir.path().join("bare/Good-1.0.json")).unwrap();
    for field in [
        "\"localId\"",
        "\"locator\"",
        "\"resultTypeName\"",
        "\"signature\":[{",
        "\"s\":{",
    ] {
        assert!(!text.contains(field), "{field} kept in {text}");
    }
}

#[test]
fn human_diagnostics_quote_the_source() {
    let dir = corpus(&[("Bad.cql", BAD)]);
    let output = elmforge(dir.path(), &["compile", "Bad.cql"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    assert!(text.contains("error[name/unresolved]"), "{text}");
    assert!(text.contains("Bad.cql:2:11"), "{text}");
    assert!(text.contains("define X: Missing"), "{text}");
}

#[test]
fn json_diagnostics_have_a_stable_shape() {
    let dir = corpus(&[("Good.cql", GOOD), ("Bad.cql", BAD)]);
    let output = elmforge(
        dir.path(),
        &[
            "compile",
            "Good.cql",
            "Bad.cql",
            "Missing.cql",
            "--diagnostics",
            "json",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
    let mut document: Value = serde_json::from_slice(&output.stdout).unwrap();
    // Message wording is not part of the contract.
    for library in document["libraries"].as_array_mut().unwrap() {
        for diagnostic in library["diagnostics"].as_array_mut().unwrap() {
            diagnostic["message"] = json!("<message>");
        }
    }
    assert_eq!(
        document,
        json!({
            "format": 1,
            "success": false,
            "libraries": [
                {
                    "input": "Good.cql",
                    "library": {"name": "Good", "version": "1.0"},
                    "output": "./Good-1.0.json",
                    "success": true,
                    "diagnostics": [],
                },
                {
                    "input": "Bad.cql",
                    "library": null,
                    "output": null,
                    "success": false,
                    "diagnostics": [{
                        "code": "name/unresolved",
                        "severity": "error",
                        "message": "<message>",
                        "span": {
                            "source": "Bad.cql",
                            "start": 34,
                            "end": 41,
                            "startPosition": {"line": 2, "column": 11},
                            "endPosition": {"line": 2, "column": 18},
                        },
                        "labels": [],
                        "notes": [],
                        "suggestions": [],
                    }],
                },
                {
                    "input": "Missing.cql",
                    "library": null,
                    "output": null,
                    "success": false,
                    "diagnostics": [{
                        "code": "cli/read-failed",
                        "severity": "error",
                        "message": "<message>",
                        "span": null,
                        "labels": [],
                        "notes": [],
                        "suggestions": [],
                    }],
                },
            ],
        })
    );
}

#[test]
fn two_inputs_for_one_output_file_fail() {
    let dir = corpus(&[("a.cql", GOOD), ("b.cql", GOOD)]);
    let output = elmforge(dir.path(), &["compile", "a.cql", "b.cql"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("cli/duplicate-output"),
        "{}",
        stderr(&output)
    );
    assert!(dir.path().join("Good-1.0.json").is_file());
}

#[test]
fn an_included_library_that_a_precision_policy_changes_is_written_too() {
    let shared = "library Shared version '1'\ndefine X: Now() before Now()\n";
    let root = |name: &str, precision: &str| {
        format!(
            "#DefaultComparisonPrecision: '{precision}' override included libraries\n\
             library {name}\ninclude Shared version '1'\ndefine Y: Shared.X\n"
        )
    };
    let dir = corpus(&[
        ("Shared.cql", shared),
        ("Minutes.cql", &root("Minutes", "minutes")),
        ("AlsoMinutes.cql", &root("AlsoMinutes", "minute")),
        ("Days.cql", &root("Days", "day")),
    ]);
    let run = |files: &[&str]| {
        let mut args = vec!["compile", "--language-version", "2.0", "--lib-path", "."];
        args.extend(["--diagnostics", "json"]);
        args.extend(files);
        let output = elmforge(dir.path(), &args);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.success(), report)
    };
    let precision = || {
        let elm = read_json(&dir.path().join("Shared-1.json"));
        elm["library"]["statements"]["def"][0]["expression"]["precision"].clone()
    };
    // Two roots that agree share the file.
    let (success, report) = run(&["Minutes.cql", "AlsoMinutes.cql"]);
    assert!(success, "{report:#}");
    assert_eq!(
        report["libraries"][1]["included"],
        json!(["./Shared-1.json"])
    );
    assert_eq!(precision(), "Minute");
    // Two that do not, or the Library compiled on its own, cannot, in either order.
    for (files, kept) in [
        (["Minutes.cql", "Days.cql"], json!("Minute")),
        (["Days.cql", "Minutes.cql"], json!("Day")),
        (["Shared.cql", "Minutes.cql"], Value::Null),
        (["Minutes.cql", "Shared.cql"], json!("Minute")),
    ] {
        let (success, report) = run(&files);
        assert!(!success, "{files:?}");
        assert_eq!(
            report["libraries"][1]["diagnostics"][0]["code"],
            "cli/duplicate-output"
        );
        assert_eq!(precision(), kept, "{files:?}");
    }
}

/// Compiles `files` as CQL 2.0 into a new directory, and returns the report and that directory.
fn compile_v2(dir: &Path, files: &[&str]) -> (Value, tempfile::TempDir) {
    let out = tempfile::tempdir().unwrap();
    let mut args = vec!["compile", "--language-version", "2.0", "--lib-path", "."];
    args.extend(["--diagnostics", "json", "--out-dir"]);
    args.push(out.path().to_str().unwrap());
    args.extend(files);
    let output = elmforge(dir, &args);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut libraries = report["libraries"].as_array().unwrap().iter();
    let succeeded = libraries.all(|library| library["success"] == true);
    assert_eq!(output.status.success(), succeeded);
    (report, out)
}

/// The Diagnostic codes of each input, in order.
fn codes(report: &Value) -> Vec<Vec<&str>> {
    let libraries = report["libraries"].as_array().unwrap().iter();
    libraries
        .map(|library| {
            let diagnostics = library["diagnostics"].as_array().unwrap().iter();
            diagnostics.map(|d| d["code"].as_str().unwrap()).collect()
        })
        .collect()
}

/// A Library that declares types over FHIR, one that uses them, and one of the same type name.
const MODEL_LIBRARIES: [(&str, &str); 3] = [
    (
        "Doses.cql",
        "library Doses version '1'\nusing FHIR version '4.0.1'\n\
         define type Dose extends FHIR.Element { amount Decimal }\n\
         define private type Note\n",
    ),
    (
        "Other.cql",
        "library Other version '2'\ndefine type Dose { amount Integer }\n",
    ),
    (
        "Use.cql",
        "library Use version '3'\ninclude Doses version '1' called D\ninclude Other\n\
         parameter P D.Dose\nparameter Q Other.Dose\n\
         define Extensions: P.extension\ndefine Sum: P.amount + Q.amount\n",
    ),
];

#[test]
fn a_model_library_on_the_path_gives_its_types_to_a_consumer() {
    let dir = corpus(&MODEL_LIBRARIES);
    // In one batch the inputs share a cache, in any order.
    let mut written = Vec::new();
    for files in [
        ["Use.cql", "Doses.cql", "Other.cql"],
        ["Other.cql", "Doses.cql", "Use.cql"],
    ] {
        let (report, out) = compile_v2(dir.path(), &files);
        assert_eq!(codes(&report), [[""; 0], [""; 0], [""; 0]]);
        let consumer = read_json(&out.path().join("Use-3.json"));
        let model = read_json(&out.path().join("Doses-1.json"));
        let parameters = &consumer["library"]["parameters"]["def"];
        assert_eq!(parameters[0]["resultTypeName"], "{Doses}Dose");
        assert_eq!(parameters[1]["resultTypeName"], "{Other}Dose");
        assert_eq!(consumer["library"].get("infoDefs"), None);
        assert_eq!(
            model["library"]["infoDefs"]["def"][0]["baseTypeSpecifier"]["name"],
            "{http://hl7.org/fhir}Element"
        );
        written.push([consumer, model]);
    }
    assert_eq!(written[0], written[1]);

    // The scan of each has what a host supplies for both.
    for (file, expected) in [
        ("Use.cql", "include Doses version '1'\ninclude Other\n"),
        ("Doses.cql", "using FHIR version '4.0.1'\n"),
    ] {
        let output = elmforge(dir.path(), &["deps", file]);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }

    // The default version reports the declarations, and nothing at their use.
    let output = elmforge(
        dir.path(),
        &[
            "compile",
            "Use.cql",
            "--lib-path",
            ".",
            "--diagnostics",
            "json",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(codes(&report), [["version/required"; 3]]);
}

#[test]
fn a_consumer_gets_the_code_of_a_private_or_ambiguous_type() {
    let mut files = MODEL_LIBRARIES.to_vec();
    files.push((
        "Private.cql",
        "library Private\ninclude Doses\nparameter P Doses.Note\n",
    ));
    files.push((
        "Ambiguous.cql",
        "library Ambiguous\ninclude Doses\ninclude Other\nparameter P Dose\n",
    ));
    let dir = corpus(&files);
    let (report, _out) = compile_v2(dir.path(), &["Private.cql", "Ambiguous.cql"]);
    assert_eq!(codes(&report), [["name/private"], ["name/ambiguous-type"]]);
}

/// Libraries that declare contexts over FHIR, one with retrievable types, and one that uses both.
const CONTEXT_LIBRARIES: [(&str, &str); 3] = [
    (
        "Clinic.cql",
        "library Clinic version '1'\nusing FHIR version '4.0.1'\n\
         define context Patient of type FHIR.Patient with key { id }\n\
         define type Visit { subject FHIR.Reference, reason Concept }\n  \
         retrievable primary code path reason\n  related to Patient by { subject }\n",
    ),
    (
        "Staff.cql",
        "library Staff\nusing FHIR version '4.0.1'\n\
         define context Nurse of type FHIR.Practitioner with key { id.value }\n",
    ),
    (
        "Report.cql",
        "library Report version '2'\nusing FHIR version '4.0.1'\n\
         include Clinic version '1' called C\ninclude Staff\n\
         valueset \"Reasons\": 'http://example.org/vs'\n\
         context C.Patient\ndefine Visits: [Visit: \"Reasons\"]\n\
         define Adult: AgeInYears() >= 18\n\
         context Nurse\ndefine Mine: [C.Visit]\ndefine Encounters: [Encounter]\n",
    ),
];

#[test]
fn a_model_library_on_the_path_gives_its_contexts_to_a_consumer() {
    let dir = corpus(&CONTEXT_LIBRARIES);
    let mut written = Vec::new();
    for files in [
        ["Report.cql", "Clinic.cql", "Staff.cql"],
        ["Staff.cql", "Clinic.cql", "Report.cql"],
    ] {
        let (report, out) = compile_v2(dir.path(), &files);
        assert_eq!(codes(&report), [[""; 0], [""; 0], [""; 0]]);
        let report = read_json(&out.path().join("Report-2.json"));
        let clinic = read_json(&out.path().join("Clinic-1.json"));
        let context = &clinic["library"]["infoDefs"]["def"][0];
        assert_eq!(context["type"], "ContextInfoDef");
        assert_eq!(
            context["contextType"]["name"],
            "{http://hl7.org/fhir}Patient"
        );
        let statement = |name: &str| {
            let mut defs = report["library"]["statements"]["def"]
                .as_array()
                .unwrap()
                .iter();
            defs.find(|def| def["name"] == name).unwrap().clone()
        };
        let visits = statement("Visits");
        assert_eq!(visits["context"], "C.Patient");
        assert_eq!(visits["expression"]["dataType"], "{Clinic}Visit");
        assert_eq!(visits["expression"]["codeProperty"], "reason");
        let nurse = statement("Nurse");
        assert_eq!(
            nurse["expression"]["operand"]["dataType"],
            "{http://hl7.org/fhir}Practitioner"
        );
        written.push([report, clinic]);
    }
    assert_eq!(written[0], written[1]);
}

/// A model over the bundled FHIR Model Info, shared logic over it, and a measure that uses both.
const MEASURE_LIBRARIES: [(&str, &str); 3] = [
    (
        "ClinicModel.cql",
        "library ClinicModel version '1'\nusing FHIR version '4.0.1'\n\
         define context Patient of type FHIR.Patient with key { id }\n\
         define type Dose extends FHIR.Element { amount Decimal }\n\
         define type Visit { subject FHIR.Reference, reason Concept, dose Dose, at DateTime }\n\
         retrievable primary code path reason related to Patient by { subject }\n\
         define implicit conversion from Dose to System.Quantity using ToMg\n\
         define function ToMg(dose Dose): System.Quantity { value: dose.amount, unit: 'mg' }\n",
    ),
    (
        "Shared.cql",
        "library Shared version '2'\ninclude ClinicModel version '1' called C\n\
         parameter Cutoff DateTime\n\
         define function Early(visit C.Visit): visit.at before Cutoff\n",
    ),
    (
        "Measure.cql",
        "#DefaultComparisonPrecision: 'minute' override included libraries\n\
         library Measure version '3'\ninclude ClinicModel version '1' called C\n\
         include Shared version '2' called S bind { Cutoff: end of Period }\n\
         valueset Reasons: 'http://example.org/reasons'\n\
         parameter Period Interval<DateTime>\ncontext C.Patient\n\
         define Large: [C.Visit: Reasons] V where S.Early(V) and V.dose > 5 'mg'\n",
    ),
];

#[test]
fn a_measure_over_a_model_library_comes_with_the_library_its_policy_changes() {
    let dir = corpus(&MEASURE_LIBRARIES);
    let (report, out) = compile_v2(dir.path(), &["Measure.cql"]);
    assert_eq!(codes(&report), [[""; 0]]);
    let included = report["libraries"][0]["included"].as_array().unwrap();
    assert_eq!(included.len(), 1);
    assert!(included[0].as_str().unwrap().ends_with("Shared-2.json"));
    // The model does not depend on the policy, so it is not written.
    assert!(!out.path().join("ClinicModel-1.json").exists());
    let shared = read_json(&out.path().join("Shared-2.json"));
    let function = &shared["library"]["statements"]["def"][0];
    assert_eq!(function["expression"]["precision"], "Minute");
    let measure = read_json(&out.path().join("Measure-3.json"));
    let include = &measure["library"]["includes"]["def"][1];
    assert_eq!(include["bind"]["element"][0]["name"], "Cutoff");
    let defs = measure["library"]["statements"]["def"].as_array().unwrap();
    let large = defs.iter().find(|def| def["name"] == "Large").unwrap();
    let query = &large["expression"];
    assert_eq!(
        query["source"][0]["expression"]["dataType"],
        "{ClinicModel}Visit"
    );
    let conversion = &query["where"]["operand"][1]["operand"][0];
    assert_eq!(conversion["type"], "FunctionRef");
    assert_eq!(conversion["libraryName"], "C");
    assert_eq!(conversion["name"], "ToMg");

    // The policy and its `Shared` do not fit a run that writes `Shared` as a root too.
    let (report, _) = compile_v2(dir.path(), &["Shared.cql", "Measure.cql"]);
    assert_eq!(codes(&report), [vec![], vec!["cli/duplicate-output"]]);
}

#[test]
fn a_consumer_gets_the_code_of_a_context_it_cannot_use() {
    let mut files = CONTEXT_LIBRARIES.to_vec();
    files.push((
        "Again.cql",
        "library Again\nusing FHIR version '4.0.1'\n\
         define context Person of type FHIR.Patient with key { id }\n",
    ));
    files.push((
        "Conflict.cql",
        "library Conflict\ninclude Clinic\ninclude Again\ncontext Patient\ndefine X: 1\n",
    ));
    files.push((
        "Unknown.cql",
        "library Unknown\ninclude Clinic\ncontext Nurse\ndefine X: 1\n",
    ));
    let dir = corpus(&files);
    let (report, _out) = compile_v2(dir.path(), &["Conflict.cql", "Unknown.cql"]);
    assert_eq!(
        codes(&report),
        [["context/duplicate-type"], ["name/unresolved"]]
    );
    // The default version reports the declarations, and nothing at their use.
    let output = elmforge(
        dir.path(),
        &[
            "compile",
            "Report.cql",
            "--lib-path",
            ".",
            "--diagnostics",
            "json",
        ],
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(codes(&report), [["version/required"; 3]]);
}

#[test]
fn inputs_that_rely_on_different_elm_for_an_included_library_fail() {
    let dir = corpus(&[
        (
            "Shared.cql",
            "library Shared\ndefine X: Now() before Now()\n",
        ),
        (
            "Plain.cql",
            "library Plain\ninclude Shared\ndefine Y: Shared.X\n",
        ),
        // Reaches it through another Library.
        ("Deep.cql", "library Deep\ninclude Plain\n"),
        (
            "Minutes.cql",
            "#DefaultComparisonPrecision: 'minute' override included libraries\n\
             library Minutes\ninclude Shared\ndefine Y: Shared.X\n",
        ),
    ]);
    let duplicate = "cli/duplicate-output";
    for (files, expected) in [
        (&["Plain.cql", "Minutes.cql"][..], &[0, 1][..]),
        (&["Minutes.cql", "Plain.cql"], &[0, 1]),
        (&["Deep.cql", "Minutes.cql"], &[0, 1]),
        (&["Minutes.cql", "Deep.cql"], &[0, 1]),
        (&["Shared.cql", "Plain.cql", "Minutes.cql"], &[0, 0, 1]),
        (&["Plain.cql", "Shared.cql", "Minutes.cql"], &[0, 0, 1]),
        (&["Plain.cql", "Minutes.cql", "Shared.cql"], &[0, 1, 0]),
        (&["Minutes.cql", "Plain.cql", "Shared.cql"], &[0, 1, 1]),
        // These agree.
        (&["Plain.cql", "Shared.cql", "Deep.cql"], &[0, 0, 0]),
        (&["Shared.cql", "Deep.cql", "Plain.cql"], &[0, 0, 0]),
    ] {
        let (report, out) = compile_v2(dir.path(), files);
        let expected: Vec<Vec<&str>> = expected.iter().map(|&n| vec![duplicate; n]).collect();
        assert_eq!(codes(&report), expected, "{files:?}");
        // The file is what the first input that needs it asks for, and written only if one does.
        let shared = out.path().join("Shared.json");
        let changed = files[0] == "Minutes.cql";
        assert_eq!(shared.is_file(), changed || files.contains(&"Shared.cql"));
        if shared.is_file() {
            let elm = read_json(&shared);
            let precision = &elm["library"]["statements"]["def"][0]["expression"]["precision"];
            assert_eq!(*precision == "Minute", changed, "{files:?}");
        }
    }
}

#[test]
fn an_included_library_that_only_compiles_under_the_input_is_written_too() {
    let dir = corpus(&[
        (
            "Shared.cql",
            "#DefaultComparisonPrecision: 'day'\nlibrary Shared\ndefine X: Now() before Now()\n",
        ),
        (
            "Mid.cql",
            "#DefaultComparisonPrecision: 'minute' check included libraries\n\
             library Mid\ninclude Shared\ndefine Y: Shared.X\n",
        ),
        (
            "Root.cql",
            "#DefaultComparisonPrecision: 'minute' override included libraries\n\
             library Root\ninclude Mid\ndefine Z: Mid.Y\n",
        ),
    ]);
    let (report, _out) = compile_v2(dir.path(), &["Mid.cql"]);
    assert_eq!(codes(&report), [["directive/precision-conflict"]]);
    let (report, out) = compile_v2(dir.path(), &["Root.cql"]);
    assert_eq!(codes(&report), [[""; 0]]);
    for name in ["Root", "Mid", "Shared"] {
        let elm = read_json(&out.path().join(format!("{name}.json")));
        assert_eq!(elm["library"]["identifier"]["id"], name);
    }
}

#[test]
fn deps_prints_the_dependency_scan() {
    let dir = corpus(&[(
        "Measure.cql",
        "library Measure version '1'\n\
         using FHIR version '4.0.1'\n\
         using QDM\n\
         include Common.Helpers version '2' called H\n\
         include FHIRHelpers\n",
    )]);
    let output = elmforge(dir.path(), &["deps", "Measure.cql"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "using FHIR version '4.0.1'\n\
         using QDM\n\
         include Common.Helpers version '2'\n\
         include FHIRHelpers\n"
    );
}

#[test]
fn deps_prints_the_model_a_qualified_or_aliased_using_requests() {
    let dir = corpus(&[(
        "Measure.cql",
        "library Measure version '1'\n\
         using hl7.fhir.us.core.USCore version '7.0.0'\n\
         using FHIR version '4.0.1' called F\n\
         using org.example.QualityModel version '2' called QM\n",
    )]);
    let output = elmforge(dir.path(), &["deps", "Measure.cql"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "using hl7.fhir.us.core.USCore version '7.0.0'\n\
         using FHIR version '4.0.1'\n\
         using org.example.QualityModel version '2'\n"
    );
}

#[test]
fn deps_reads_past_bind_clauses_whatever_they_hold() {
    let dir = corpus(&[(
        "Measure.cql",
        "library Measure version '1'\n\
         include Shared version '2' called S\n  \
         bind { Rate: if 1 ~in { 1 } then 1.0 else 0.0, AsOf: end of Period }\n\
         include Other bind { Limit: Count({ 1 } union all ordered { 2 }) }\n\
         include Last\n\
         parameter Period Interval<DateTime>\n",
    )]);
    let output = elmforge(dir.path(), &["deps", "Measure.cql"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "include Shared version '2'\n\
         include Other\n\
         include Last\n"
    );
}

#[test]
fn deps_on_a_missing_file_fails() {
    let dir = corpus(&[]);
    let output = elmforge(dir.path(), &["deps", "Nope.cql"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("Nope.cql"), "{}", stderr(&output));
}

#[test]
fn quantity_operators_follow_the_cli_version_in_root_and_included_libraries() {
    let dir = corpus(&[
        (
            "Root.cql",
            "library Root\ninclude Lengths called L\ndefine X: L.Rounded.comparable(1 'm')",
        ),
        (
            "Lengths.cql",
            "library Lengths\ndefine Rounded: Round(2.54 'cm', 1)",
        ),
    ]);
    let mut args = vec![
        "compile",
        "Root.cql",
        "--lib-path",
        ".",
        "--diagnostics",
        "json",
    ];
    let default = elmforge(dir.path(), &args);
    assert_eq!(default.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&default.stdout).unwrap();
    let diagnostics = report["libraries"][0]["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    assert_eq!(diagnostics[0]["code"], "version/required");
    assert_eq!(
        diagnostics[0]["span"]["source"],
        Path::new(".").join("Lengths.cql").to_str().unwrap()
    );
    assert_eq!(
        diagnostics[0]["span"]["startPosition"],
        json!({"line": 2, "column": 17})
    );
    assert!(!dir.path().join("Root.json").exists());

    args.extend([
        "--language-version",
        "2.0",
        "--no-result-types",
        "--no-signatures",
        "--no-narrative",
        "--no-locators",
        "--no-local-ids",
    ]);
    let new = elmforge(dir.path(), &args);
    assert!(
        new.status.success(),
        "{}",
        String::from_utf8_lossy(&new.stdout)
    );
    let root = read_json(&dir.path().join("Root.json"));
    let comparison = &root["library"]["statements"]["def"][0]["expression"];
    assert_eq!(comparison["type"], "Comparable");
    assert_eq!(comparison["signature"], json!([]));
    assert_eq!(comparison["operand"][0]["libraryName"], "L");
    assert_eq!(comparison["operand"][0]["name"], "Rounded");
    assert_eq!(comparison["operand"][1]["unit"], "m");
}

#[test]
fn set_operator_modifiers_follow_the_cli_version_in_root_and_included_libraries() {
    let dir = corpus(&[
        (
            "Root.cql",
            "library Root\ninclude Lists called L\n\
             define X: L.Kept | all ordered { 3, 3 }\ndefine Y: { 1 }.combine(L.Kept, true)",
        ),
        (
            "Lists.cql",
            "library Lists\ndefine Kept: { 1, 1 } except all { 2 }",
        ),
    ]);
    let mut args = vec![
        "compile",
        "Root.cql",
        "--lib-path",
        ".",
        "--diagnostics",
        "json",
    ];
    let default = elmforge(dir.path(), &args);
    assert_eq!(default.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&default.stdout).unwrap();
    let diagnostics = report["libraries"][0]["diagnostics"].as_array().unwrap();
    let found: Vec<(&str, &Value)> = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic["code"], "version/required", "{report}");
            (
                diagnostic["span"]["source"].as_str().unwrap(),
                &diagnostic["span"]["startPosition"],
            )
        })
        .collect();
    let included = Path::new(".").join("Lists.cql");
    assert_eq!(
        found,
        [
            ("Root.cql", &json!({"line": 3, "column": 20})),
            ("Root.cql", &json!({"line": 4, "column": 11})),
            (
                included.to_str().unwrap(),
                &json!({"line": 2, "column": 30})
            ),
        ],
        "{report}"
    );
    assert!(!dir.path().join("Root.json").exists());

    args.extend([
        "--language-version",
        "2.0",
        "--no-result-types",
        "--no-signatures",
        "--no-narrative",
        "--no-locators",
        "--no-local-ids",
    ]);
    let new = elmforge(dir.path(), &args);
    assert!(
        new.status.success(),
        "{}",
        String::from_utf8_lossy(&new.stdout)
    );
    let root = read_json(&dir.path().join("Root.json"));
    let defs = &root["library"]["statements"]["def"];
    for def in [&defs[0], &defs[1]] {
        let union = &def["expression"];
        assert_eq!(union["type"], "Union", "{union}");
        assert_eq!(union["all"], true, "{union}");
        assert_eq!(union["ordered"], true, "{union}");
    }
    assert_eq!(defs[0]["expression"]["operand"][0]["libraryName"], "L");
    assert_eq!(defs[1]["expression"]["operand"][1]["name"], "Kept");

    args[1] = "Lists.cql";
    let lists = elmforge(dir.path(), &args);
    assert!(
        lists.status.success(),
        "{}",
        String::from_utf8_lossy(&lists.stdout)
    );
    let lists = read_json(&dir.path().join("Lists.json"));
    let except = &lists["library"]["statements"]["def"][0]["expression"];
    assert_eq!(except["type"], "Except");
    assert_eq!(except["all"], true);
    assert!(except.get("ordered").is_none(), "{except}");
}

#[test]
fn repeat_all_follows_the_cli_version_in_root_and_included_libraries() {
    let dir = corpus(&[
        (
            "Root.cql",
            "library Root\ninclude Trees called T\n\
             define X: T.Nodes.repeatAll($this)\ndefine Y: { 1 }.repeatAll($this + 1)",
        ),
        (
            "Trees.cql",
            "library Trees\ndefine Nodes: { 3 }.repeatAll(if $this > 0 then $this - 1 else null)",
        ),
    ]);
    let mut args = vec![
        "compile",
        "Root.cql",
        "--lib-path",
        ".",
        "--diagnostics",
        "json",
    ];
    let default = elmforge(dir.path(), &args);
    assert_eq!(default.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&default.stdout).unwrap();
    let diagnostics = report["libraries"][0]["diagnostics"].as_array().unwrap();
    let found: Vec<(&str, &Value)> = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic["code"], "version/required", "{report}");
            (
                diagnostic["span"]["source"].as_str().unwrap(),
                &diagnostic["span"]["startPosition"],
            )
        })
        .collect();
    // The failed include leaves `T.Nodes` untyped, so `X` reports nothing more.
    let included = Path::new(".").join("Trees.cql");
    assert_eq!(
        found,
        [
            ("Root.cql", &json!({"line": 4, "column": 11})),
            (
                included.to_str().unwrap(),
                &json!({"line": 2, "column": 15})
            ),
        ],
        "{report}"
    );
    assert!(!dir.path().join("Root.json").exists());

    args.extend([
        "--language-version",
        "2.0",
        "--no-result-types",
        "--no-signatures",
        "--no-narrative",
        "--no-locators",
        "--no-local-ids",
    ]);
    let new = elmforge(dir.path(), &args);
    assert!(
        new.status.success(),
        "{}",
        String::from_utf8_lossy(&new.stdout)
    );
    let root = read_json(&dir.path().join("Root.json"));
    let defs = &root["library"]["statements"]["def"];
    for def in [&defs[0], &defs[1]] {
        let repeat = &def["expression"];
        assert_eq!(repeat["type"], "Repeat", "{repeat}");
        assert_eq!(repeat["all"], true, "{repeat}");
        assert_eq!(repeat["scope"], "$this", "{repeat}");
    }
    assert_eq!(defs[0]["expression"]["source"]["libraryName"], "T");

    args[1] = "Trees.cql";
    let trees = elmforge(dir.path(), &args);
    assert!(
        trees.status.success(),
        "{}",
        String::from_utf8_lossy(&trees.stdout)
    );
    let trees = read_json(&dir.path().join("Trees.json"));
    let repeat = &trees["library"]["statements"]["def"][0]["expression"];
    assert_eq!(repeat["all"], true, "{repeat}");
    assert_eq!(repeat["element"]["type"], "If", "{repeat}");
}

/// A Model Info whose `NotDone` has the value set extent of an activity not done as its primary
/// code path, and whose `Obs` has a list of Concepts.
const NEGATION_MODEL: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
     xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" url=\"urn:M\">\
     <typeInfo xsi:type=\"ClassInfo\" name=\"NotDone\" retrievable=\"true\" primaryCodePath=\"extent\">\
     <element name=\"extent\" elementType=\"System.ValueSet\"/></typeInfo>\
     <typeInfo xsi:type=\"ClassInfo\" name=\"Obs\" retrievable=\"true\"><element name=\"concepts\">\
     <elementTypeSpecifier xsi:type=\"ListTypeSpecifier\">\
     <elementTypeSpecifier xsi:type=\"NamedTypeSpecifier\" namespace=\"System\" name=\"Concept\"/>\
     </elementTypeSpecifier></element></typeInfo></modelInfo>";

#[test]
fn retrieve_comparisons_follow_the_cli_version_in_root_and_included_libraries() {
    let terminology =
        "codesystem \"CS\": 'http://example.invalid/cs'\ncode \"C\": '1' from \"CS\"\n";
    let dir = corpus(&[
        (
            "Root.cql",
            &format!(
                "library Root\nusing M\ninclude Negations called N\n{terminology}\
                 define Absent: [NotDone: \"C\"]\ndefine Reason: [Obs: concepts ~contains \"C\"]\n\
                 define Shared: N.Absent"
            ),
        ),
        (
            "Negations.cql",
            &format!("library Negations\nusing M\n{terminology}define Absent: [NotDone: \"C\"]"),
        ),
        ("M.xml", NEGATION_MODEL),
    ]);
    let mut args = vec![
        "compile",
        "Root.cql",
        "--lib-path",
        ".",
        "--model-path",
        ".",
        "--diagnostics",
        "json",
    ];
    let default = elmforge(dir.path(), &args);
    assert_eq!(default.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&default.stdout).unwrap();
    let diagnostics = report["libraries"][0]["diagnostics"].as_array().unwrap();
    let found: Vec<(String, Value)> = diagnostics
        .iter()
        .map(|diagnostic| {
            assert_eq!(diagnostic["code"], "version/required", "{report}");
            let source = diagnostic["span"]["source"].as_str().unwrap().to_owned();
            (source, diagnostic["span"]["startPosition"].clone())
        })
        .collect();
    let at = |source: &str, line: u32, column: u32| {
        (source.to_owned(), json!({"line": line, "column": column}))
    };
    // The root is named as given; an included Library by where `--lib-path` found it.
    let included = Path::new(".").join("Negations.cql");
    assert_eq!(
        found,
        [
            at("Root.cql", 6, 26),
            at("Root.cql", 7, 31),
            at(included.to_str().unwrap(), 5, 26),
        ],
        "{report}"
    );
    assert!(!dir.path().join("Root.json").exists());

    args.extend(["--language-version", "2.0", "--no-narrative"]);
    let new = elmforge(dir.path(), &args);
    assert!(
        new.status.success(),
        "{}",
        String::from_utf8_lossy(&new.stdout)
    );
    let root = read_json(&dir.path().join("Root.json"));
    let defs = &root["library"]["statements"]["def"];
    for (def, path) in [(&defs[0], "extent"), (&defs[1], "concepts")] {
        let retrieve = &def["expression"];
        assert_eq!(retrieve["type"], "Retrieve");
        assert_eq!(retrieve["codeProperty"], path);
        assert_eq!(retrieve["codeComparator"], "~contains");
        assert_eq!(retrieve["codes"]["type"], "ToList");
        assert_eq!(retrieve["codes"]["operand"]["name"], "C");
    }
    assert_eq!(defs[2]["expression"]["libraryName"], "N");
}

#[test]
fn lib_path_finds_included_libraries() {
    let dir = corpus(&[
        (
            "Root.cql",
            "library Root version '1'\ninclude Helpers version '2' called H\n\
             define X: H.Twice(3)\n",
        ),
        ("Helpers-2.cql", HELPERS),
    ]);
    fs::create_dir(dir.path().join("lib")).unwrap();
    fs::rename(
        dir.path().join("Helpers-2.cql"),
        dir.path().join("lib/Helpers-2.cql"),
    )
    .unwrap();
    let output = elmforge(dir.path(), &["compile", "Root.cql", "--lib-path", "lib"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let root = read_json(&dir.path().join("Root-1.json"));
    let include = &root["library"]["includes"]["def"][0];
    assert_eq!(
        include,
        &json!({"localId": include["localId"],
        "locator": "2:1-2:36", "localIdentifier": "H", "path": "Helpers",
        "version": "2", "annotation": [{
            "type": "Annotation", "t": [],
            "s": {"r": include["localId"],
                  "value": ["include Helpers version '2' called H"]},
        }]})
    );
    let call = &root["library"]["statements"]["def"][0]["expression"];
    assert_eq!(call["type"], "FunctionRef");
    assert_eq!(call["libraryName"], "H");
    // Only the root is written: included Libraries are checked, not lowered.
    assert!(!dir.path().join("Helpers-2.json").exists());

    // Without the lib path the include is not found.
    let output = elmforge(dir.path(), &["compile", "Root.cql"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("library/not-found"),
        "{}",
        stderr(&output)
    );
}

const HELPERS: &str = "library Helpers version '2'\ndefine function Twice(i Integer): i * 2\n";

/// Compiles a Library that includes `FHIRHelpers` as `include` says, with `lib/` on the path.
fn with_helpers(include: &str, on_path: &[(&str, &str)]) -> Output {
    let dir = corpus(&[(
        "Root.cql",
        &format!("library Root\ninclude FHIRHelpers {include} called F\ndefine X: F.Twice(3)\n"),
    )]);
    fs::create_dir(dir.path().join("lib")).unwrap();
    for (name, text) in on_path {
        fs::write(dir.path().join("lib").join(name), text).unwrap();
    }
    elmforge(dir.path(), &["compile", "Root.cql", "--lib-path", "lib"])
}

const PATH_HELPERS: &str =
    "library FHIRHelpers version '4.0.1'\ndefine function Twice(i Integer): i * 2\n";
const BUNDLED_HELPERS: &str = "<bundled>/FHIRHelpers-4.0.1.cql";

#[test]
fn a_library_on_the_path_wins_over_the_bundled_one() {
    for file in ["FHIRHelpers.cql", "FHIRHelpers-4.0.1.cql"] {
        for include in ["version '4.0.1'", ""] {
            let output = with_helpers(include, &[(file, PATH_HELPERS)]);
            assert!(output.status.success(), "{}", stderr(&output));
        }
    }
}

#[test]
fn a_wrong_version_on_the_path_does_not_fall_through_to_the_bundle() {
    let wrong = PATH_HELPERS.replace("4.0.1", "4.0.0");
    let output = with_helpers("version '4.0.1'", &[("FHIRHelpers.cql", &wrong)]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.contains("error[library/version-mismatch]"), "{text}");
    assert!(!text.contains(BUNDLED_HELPERS), "{text}");
}

#[test]
fn the_bundle_answers_its_own_version_and_unversioned_requests() {
    for include in ["version '4.0.1'", ""] {
        // FHIRHelpers has no `Twice`, so this fails either way; what matters is that it was found.
        let text = stderr(&with_helpers(include, &[]));
        assert!(!text.contains("library/not-found"), "{text}");
        let missing = "no function named `Twice` is declared in `F`";
        assert!(text.contains(missing), "{text}");
    }
}

#[test]
fn the_bundle_lacks_other_versions() {
    let output = with_helpers("version '4.0.001'", &[]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.contains("error[library/not-found]"), "{text}");
    assert!(!text.contains(BUNDLED_HELPERS), "{text}");
}

#[test]
fn the_bundled_model_info_needs_no_setup() {
    let dir = corpus(&[(
        "Root.cql",
        "library Root\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n",
    )]);
    let output = elmforge(dir.path(), &["compile", "Root.cql"]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn a_malformed_model_info_on_the_path_is_quoted() {
    let dir = corpus(&[
        ("Root.cql", "library Root\nusing FHIR version '4.0.1'\n"),
        ("FHIR.xml", "<modelInfo>\n  <oops\n</modelInfo>\n"),
    ]);
    let output = elmforge(dir.path(), &["compile", "Root.cql", "--model-path", "."]);
    assert_eq!(output.status.code(), Some(1));
    let shown = stderr(&output);
    assert!(shown.contains("model/malformed"), "{shown}");
    assert!(shown.contains("FHIR.xml:3"), "{shown}");
    assert!(shown.contains("</modelInfo>"), "{shown}");
}
