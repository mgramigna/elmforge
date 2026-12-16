//! Source narrative (`Annotation.s`, ADR 0004) through the public compile seam.

use elmforge::{
    Cache, Compilation, LibraryRequest, ModelInfoRequest, Options, Resolver, Source, compile,
    to_json,
};
use std::collections::HashMap;

use serde_json::{Value, json};

/// Supplies one included Library, `Lib` version `2`, and one Model Info, `M`, with a context
/// `T`.
struct LibResolver;

const MODEL: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
    xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" url=\"urn:M\">\
    <typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"System.Any\"/>\
    <contextInfo name=\"T\" keyElement=\"id\"><contextType namespace=\"M\" name=\"T\"/></contextInfo>\
    </modelInfo>";

/// A Model Info with a retrievable class `E`, coded by `code`, with a `period`.
const RETRIEVABLE: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
    xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"R\" version=\"1\" url=\"urn:R\">\
    <typeInfo xsi:type=\"ClassInfo\" name=\"E\" retrievable=\"true\" primaryCodePath=\"code\">\
    <element name=\"code\" elementType=\"System.Code\"/>\
    <element name=\"status\" elementType=\"System.String\"/>\
    <element name=\"period\"><elementTypeSpecifier xsi:type=\"IntervalTypeSpecifier\" \
    pointType=\"System.DateTime\"/></element></typeInfo>\
    </modelInfo>";

impl Resolver for LibResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        match request.name {
            "M" => Some(Source::new("M.xml", MODEL)),
            "R" => Some(Source::new("R.xml", RETRIEVABLE)),
            _ => None,
        }
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        (request.name == "Lib").then(|| Source::new("Lib.cql", "library Lib version '2'"))
    }
}

const HEADERS: &str = "\
/* @author: Me */
library Foo version '1'

// the system model
using System

include Lib version '2' called L /* trailing */
// the definition
define X: 1
";

#[cfg(test)]
fn compile_with(options: Options, text: &str) -> Compilation {
    compile(
        &Source::new("Foo.cql", text),
        &LibResolver,
        &Cache::new(options),
    )
}

#[cfg(test)]
fn library(options: Options, text: &str) -> Value {
    let compilation = compile_with(options, text);
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    let mut document: Value =
        serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    document["library"].take()
}

#[test]
fn header_using_and_include_carry_narrative_from_their_header_comments() {
    let library = library(Options::default(), HEADERS);
    assert_eq!(
        library["annotation"],
        json!([{
            "type": "Annotation",
            "t": [{"name": "author", "value": "Me"}],
            "s": {"value": ["/* @author: Me */\nlibrary Foo version '1'"]},
        }])
    );
    assert_eq!(
        library["usings"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [],
            "s": {"value": ["// the system model\n", {"r": "1", "value": ["using System"]}]},
        }])
    );
    assert_eq!(
        library["includes"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [],
            "s": {"r": "2", "value": ["include Lib version '2' called L"]},
        }])
    );
}

#[test]
fn qualified_using_keeps_the_alias_in_its_source_narrative() {
    let mut options = Options::default();
    options.language_version = elmforge::LanguageVersion::V2_0;
    let declaration = "using org.example.M version '1' called Local";
    let text = format!("library Foo\n{declaration}");
    let full = library(options.clone(), &text);
    let using = &full["usings"]["def"][1];
    assert_eq!(
        using["annotation"][0]["s"],
        json!({"r": using["localId"], "value": [declaration]})
    );
    assert_eq!(using["locator"], format!("2:1-2:{}", declaration.len()));

    options.narrative = false;
    options.locators = false;
    options.local_ids = false;
    let bare = library(options, &text);
    assert_eq!(
        bare["usings"]["def"][1],
        json!({"name": "org.example.M", "localIdentifier": "Local", "version": "1",
               "uri": "urn:M", "annotation": []})
    );
}

#[test]
fn the_implicit_system_using_carries_no_narrative() {
    let library = library(Options::default(), "library Foo version '1'");
    assert_eq!(library["usings"]["def"][0]["localIdentifier"], "System");
    assert_eq!(library["usings"]["def"][0]["annotation"], json!([]));
    assert_eq!(
        library["annotation"],
        json!([{"type": "Annotation", "t": [], "s": {"value": ["library Foo version '1'"]}}])
    );
}

#[test]
fn without_local_ids_narrative_keeps_its_text_and_drops_every_r() {
    let mut options = Options::default();
    options.local_ids = false;
    let library = library(options, HEADERS);
    assert!(!library.to_string().contains(r#""r":"#), "{library}");
    assert_eq!(
        library["usings"]["def"][0]["annotation"][0]["s"],
        json!({"value": ["// the system model\n", {"value": ["using System"]}]})
    );
    assert_eq!(
        library["includes"]["def"][0]["annotation"][0]["s"],
        json!({"value": ["include Lib version '2' called L"]})
    );
}

#[test]
fn with_narrative_off_the_elm_is_unchanged() {
    let mut options = Options::default();
    options.narrative = false;
    let compilation = compile_with(options.clone(), "library Foo version '1'");
    assert_eq!(
        to_json(&compilation.elm.unwrap()),
        r#"{"library":{"localId":"0","annotation":[],"identifier":{"id":"Foo","version":"1"},"schemaIdentifier":{"id":"urn:hl7-org:elm","version":"r1"},"usings":{"def":[{"localId":"1","localIdentifier":"System","uri":"urn:hl7-org:elm-types:r1","annotation":[]}]}}}"#
    );
    let library = library(options, HEADERS);
    assert_eq!(
        library["annotation"],
        json!([{"type": "Annotation", "t": [{"name": "author", "value": "Me"}]}])
    );
    assert_eq!(library["usings"]["def"][0]["annotation"], json!([]));
    assert_eq!(library["includes"]["def"][0]["annotation"], json!([]));
}

#[test]
fn carriage_returns_and_a_byte_order_mark_stay_out_of_narrative_bounds() {
    let text = "\u{feff}// c\r\nlibrary Foo\r\nusing System\r\n";
    let library = library(Options::default(), text);
    assert_eq!(
        library["annotation"][0]["s"],
        json!({"value": ["// c\r\nlibrary Foo"]})
    );
    assert_eq!(
        library["usings"]["def"][0]["annotation"][0]["s"],
        json!({"r": "1", "value": ["using System"]})
    );
}

/// Every kind of declaration but the library header, `using`, and `include`, with comments,
/// blank lines, and declarations over several lines.
const DECLARATIONS: &str = "\
library D version '1'

codesystem \"LOINC\": 'http://loinc.org'

// a value set
valueset \"VS\": 'http://example.org/vs'
  codesystems { \"LOINC\" }
code \"C\": '1234-5' from \"LOINC\" display 'c'
/* the concept */
concept \"K\": { \"C\" } display 'k'

/*
 * a parameter
 */
parameter P Interval<Integer>
  default Interval[1, 2]

context Unfiltered

// X is

//   one
define X:
  1

    + 2

define private function F(a Integer) returns Integer:
  a
define function G(b String) returns String: external
";

/// The narrative of the `index`th declaration in `section`.
fn narrative_of<'a>(library: &'a Value, section: &str, index: usize) -> &'a Value {
    let annotation = &library[section]["def"][index]["annotation"];
    assert_eq!(annotation.as_array().map(Vec::len), Some(1), "{annotation}");
    assert_eq!(annotation[0]["type"], "Annotation");
    assert_eq!(annotation[0]["t"], json!([]));
    &annotation[0]["s"]
}

#[test]
fn terminology_declarations_carry_narrative() {
    let library = library(Options::default(), DECLARATIONS);
    assert_eq!(library["codeSystems"]["def"][0]["localId"], "3");
    assert_eq!(
        narrative_of(&library, "codeSystems", 0),
        &json!({"r": "3", "value": ["codesystem \"LOINC\": 'http://loinc.org'"]})
    );
    assert_eq!(
        narrative_of(&library, "valueSets", 0),
        &json!({"value": [
            "// a value set\n",
            {"r": "4", "value": [
                "valueset \"VS\": 'http://example.org/vs'\n  codesystems { ",
                {"r": "5", "value": ["\"LOINC\""]},
                " }",
            ]},
        ]})
    );
    assert_eq!(
        narrative_of(&library, "codes", 0),
        &json!({"r": "6", "value": [
            "code \"C\": '1234-5' from ",
            {"r": "7", "value": ["\"LOINC\""]},
            " display 'c'",
        ]})
    );
    assert_eq!(
        narrative_of(&library, "concepts", 0),
        &json!({"value": [
            "/* the concept */\n",
            {"r": "8", "value": [
                "concept \"K\": { ",
                {"r": "9", "value": ["\"C\""]},
                " } display 'k'",
            ]},
        ]})
    );
}

#[test]
fn a_parameter_carries_narrative_with_its_type_and_default() {
    let library = library(Options::default(), DECLARATIONS);
    let parameter = &library["parameters"]["def"][0];
    assert_eq!(parameter["localId"], "10");
    assert_eq!(parameter["parameterTypeSpecifier"]["localId"], "18");
    assert_eq!(parameter["default"]["localId"], "15");
    assert_eq!(
        narrative_of(&library, "parameters", 0),
        &json!({"value": [
            "/*\n * a parameter\n */\n",
            {"r": "10", "value": [
                "parameter P ",
                {"r": "18", "value": ["Interval<", {"r": "21", "value": ["Integer"]}, ">"]},
                "\n  default ",
                {"r": "15", "value": [
                    "Interval[",
                    {"r": "13", "value": ["1"]},
                    ", ",
                    {"r": "14", "value": ["2"]},
                    "]",
                ]},
            ]},
        ]})
    );
}

#[test]
fn a_definition_carries_narrative_from_its_header_comment_across_blank_lines() {
    let library = library(Options::default(), DECLARATIONS);
    let define = &library["statements"]["def"][0];
    assert_eq!(
        (&define["name"], &define["localId"]),
        (&json!("X"), &json!("22"))
    );
    assert_eq!(define["expression"]["localId"], "25");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"value": [
            "// X is\n\n//   one\n",
            {"r": "22", "value": [
                "define X:\n  ",
                {"r": "25", "value": [
                    {"r": "23", "value": ["1"]},
                    "\n\n    + ",
                    {"r": "24", "value": ["2"]},
                ]},
            ]},
        ]})
    );
}

#[test]
fn functions_carry_narrative_with_their_operand_types() {
    let library = library(Options::default(), DECLARATIONS);
    let functions = &library["statements"]["def"];
    assert_eq!(functions[1]["localId"], "28");
    assert_eq!(
        functions[1]["operand"][0]["operandTypeSpecifier"]["localId"],
        "30"
    );
    assert_eq!(
        narrative_of(&library, "statements", 1),
        &json!({"r": "28", "value": [
            "define private function F(",
            {"r": "29", "value": ["a ", {"r": "30", "value": ["Integer"]}]},
            ") returns Integer:\n  ",
            {"r": "31", "value": ["a"]},
        ]})
    );
    assert_eq!(functions[2]["external"], true);
    assert_eq!(
        narrative_of(&library, "statements", 2),
        &json!({"r": "32", "value": [
            "define function G(",
            {"r": "33", "value": ["b ", {"r": "34", "value": ["String"]}]},
            ") returns String: external",
        ]})
    );
}

#[test]
fn a_context_and_its_subject_each_carry_narrative() {
    let library = library(Options::default(), DECLARATIONS);
    assert_eq!(library["contexts"]["def"][0]["localId"], "2");
    assert_eq!(
        narrative_of(&library, "contexts", 0),
        &json!({"r": "2", "value": ["context Unfiltered"]})
    );

    let text = "library Foo\nusing M\n\n// the subject\ncontext T\ndefine X: 1";
    let library = self::library(Options::default(), text);
    assert_eq!(library["contexts"]["def"][0]["localId"], "3");
    assert_eq!(
        narrative_of(&library, "contexts", 0),
        &json!({"value": ["// the subject\n", {"r": "3", "value": ["context T"]}]})
    );
    // The definition of the subject shares the declaration's text, and its Retrieve is written
    // by the `context` itself.
    let subject = &library["statements"]["def"][0];
    assert_eq!(
        (&subject["name"], &subject["localId"]),
        (&json!("T"), &json!("4"))
    );
    assert_eq!(subject["expression"]["operand"]["localId"], "5");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"value": [
            "// the subject\n",
            {"r": "4", "s": [{"r": "5", "value": ["context T"]}]},
        ]})
    );
    assert_eq!(
        narrative_of(&library, "statements", 1),
        &json!({"r": "9", "value": ["define X: ", {"r": "10", "value": ["1"]}]})
    );
}

#[test]
fn definitions_in_an_implicit_context_have_no_context_to_narrate() {
    let library = library(Options::default(), "library Foo\ndefine X: 1");
    assert!(library.get("contexts").is_none(), "{library}");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"r": "2", "value": ["define X: ", {"r": "3", "value": ["1"]}]})
    );
}

#[test]
fn tags_and_narrative_share_one_annotation() {
    let text = "library Foo\n/* @description: the answer\n @comment: tagged */\ndefine X: 42";
    let library = library(Options::default(), text);
    assert_eq!(
        library["statements"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [
                {"name": "description", "value": "the answer"},
                {"name": "comment", "value": "tagged"},
            ],
            "s": {"value": [
                "/* @description: the answer\n @comment: tagged */\n",
                {"r": "2", "value": ["define X: ", {"r": "3", "value": ["42"]}]},
            ]},
        }])
    );
}

/// What each `localId` in `value` names: its node's `type`, or else the field that holds it, as
/// `source` for a query source; and the `localId` of the node it is inside, if any.
#[cfg(test)]
fn nodes(value: &Value) -> HashMap<String, (String, Option<String>)> {
    let mut nodes = HashMap::new();
    let mut stack = vec![(value, String::new(), None::<String>)];
    while let Some((value, key, parent)) = stack.pop() {
        match value {
            Value::Array(items) => {
                stack.extend(items.iter().map(|item| (item, key.clone(), parent.clone())));
            }
            Value::Object(fields) => {
                let id = fields.get("localId").and_then(Value::as_str);
                if let Some(id) = id {
                    let kind = fields.get("type").and_then(Value::as_str).unwrap_or(&key);
                    nodes.insert(id.to_owned(), (kind.to_owned(), parent.clone()));
                }
                let parent = id.map(str::to_owned).or(parent);
                for (field, value) in fields {
                    if field != "annotation" {
                        stack.push((value, field.clone(), parent.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    nodes
}

/// `chunk` with each `r` replaced by what it names, as `«Type text»`, after checking that the
/// node of every chunk is inside the node of the chunk around it.
#[cfg(test)]
fn render(
    chunk: &Value,
    nodes: &HashMap<String, (String, Option<String>)>,
    outer: Option<&str>,
) -> String {
    let r = chunk.get("r").and_then(Value::as_str);
    if let (Some(r), Some(outer)) = (r, outer) {
        let mut at = nodes[r].1.as_deref();
        while at.is_some_and(|at| at != outer) {
            at = at.and_then(|at| nodes[at].1.as_deref());
        }
        assert_eq!(
            at,
            Some(outer),
            "the node of chunk {r} is not inside node {outer}"
        );
    }
    let items = chunk.get("value").or_else(|| chunk.get("s"));
    let inner: String = items
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| match item {
            Value::String(text) => text.clone(),
            chunk => render(chunk, nodes, r.or(outer)),
        })
        .collect();
    match r {
        Some(r) => format!("«{} {inner}»", nodes[r].0),
        None => inner,
    }
}

/// The narrative of each definition and function in `text`, rendered.
#[cfg(test)]
fn rendered(text: &str) -> Vec<String> {
    let library = library(Options::default(), text);
    let nodes = nodes(&library);
    library["statements"]["def"]
        .as_array()
        .unwrap()
        .iter()
        .map(|def| render(&def["annotation"][0]["s"], &nodes, None))
        .collect()
}

/// The narrative of `define X: <expression>` with `prelude` before it, rendered.
#[cfg(test)]
fn expression(prelude: &str, expression: &str) -> String {
    let text = format!("library N\n{prelude}\ndefine X: {expression}");
    let narratives = rendered(&text);
    narratives.last().unwrap().clone()
}

const RETRIEVE: &str = "using R\ncodesystem \"S\": 'urn:s'\nvalueset \"V\": 'urn:v'\n\
    code \"C\": '1' from \"S\"\ncontext Unfiltered";

#[test]
fn retrieves_narrate_their_terminology() {
    assert_eq!(
        expression(RETRIEVE, "[E: \"V\"]"),
        "«def define X: «Retrieve [E: «ValueSetRef \"V\"»]»»"
    );
    // A code is listed by a conversion that shares its span, outside it.
    assert_eq!(
        expression(RETRIEVE, "[E: code ~ \"C\"]"),
        "«def define X: «Retrieve [E: code ~ «ToList «CodeRef \"C\"»»]»»"
    );
}

#[test]
fn query_sources_lets_and_return_each_have_a_chunk() {
    assert_eq!(
        expression(RETRIEVE, "from [E] A, [E] B"),
        "«def define X: «Query from «source «Retrieve [E]» A», «source «Retrieve [E]» B»»»"
    );
    assert_eq!(
        expression(RETRIEVE, "[E] A let s: A.status return s"),
        "«def define X: «Query «source «Retrieve [E]» A» let «let s: «Property A.status»» \
         «return return «QueryLetRef s»»»»"
    );
}

#[test]
fn relationships_where_and_a_distinct_return_each_have_a_chunk() {
    assert_eq!(
        expression(
            RETRIEVE,
            "[E] A with [E] B such that A.status = B.status\n  without [E: \"V\"] C such that \
             true\n  where A.status = 'x' return distinct A.status"
        ),
        "«def define X: «Query «source «Retrieve [E]» A» «With with «Retrieve [E]» B such that \
         «Equal «Property A.status» = «Property B.status»»»\n  «Without without «Retrieve [E: \
         «ValueSetRef \"V\"»]» C such that «Literal true»»\n  where «Equal «Property A.status» = \
         «Literal 'x'»» «return return distinct «Property A.status»»»»"
    );
}

#[test]
fn sort_clauses_hold_their_items() {
    // The clause and its one item share a span, and the item nests inside.
    assert_eq!(
        expression("", "({ 3, 1 }) X sort desc"),
        "«def define X: «Query «source «List ({ «Literal 3», «Literal 1» })» X» \
         «sort «ByDirection sort desc»»»»"
    );
    assert_eq!(
        expression(RETRIEVE, "[E] A return A.status sort by $this"),
        "«def define X: «Query «source «Retrieve [E]» A» «return return «Property A.status»» \
         «sort sort by «ByColumn $this»»»»"
    );
    assert_eq!(
        expression("", "({ Tuple { a: 1 } }) Y sort by a + 1 asc"),
        "«def define X: «Query «source «List ({ «Tuple Tuple { a: «Literal 1» }» })» Y» \
         «sort sort by «ByExpression «Add «IdentifierRef a» + «Literal 1»» asc»»»»"
    );
}

#[test]
fn an_aggregate_clause_holds_its_start_and_value() {
    assert_eq!(
        expression("", "({ 1, 2 }) X aggregate R starting 0: R + X"),
        "«def define X: «Query «source «List ({ «Literal 1», «Literal 2» })» X» «aggregate \
         aggregate R starting «Literal 0»: «Add «QueryLetRef R» + «AliasRef X»»»»»"
    );
}

#[test]
fn timing_phrases_are_one_chunk_around_their_written_operands() {
    // The parts the phrase builds (`In`, the interval, the moved bound) have no chunks; `starts`
    // and `end of` are the `Start` and `End` of their operands.
    assert_eq!(
        expression(
            RETRIEVE,
            "[E] A where A.period starts 3 days or less before day of end of A.period"
        ),
        "«def define X: «Query «source «Retrieve [E]» A» where «And «Start «Property A.period» \
         starts» «Quantity 3 days» or less before day of «End end of «Property A.period»»»»»"
    );
    assert_eq!(
        expression("", "3 within 2 of 4"),
        "«def define X: «And «ToQuantity «Literal 3»» within «Quantity 2» of «ToQuantity \
         «Literal 4»»»»"
    );
    assert_eq!(
        expression(
            "",
            "Interval[@2020-01-01, @2021-01-01] overlaps after Interval[@2020-01-01, @2020-02-01]"
        ),
        "«def define X: «OverlapsAfter «Interval Interval[«Date @2020-01-01», «Date @2021-01-01»]» \
         overlaps after «Interval Interval[«Date @2020-01-01», «Date @2020-02-01»]»»»"
    );
}

#[test]
fn desugared_phrases_have_one_chunk_and_operands_copied_have_none() {
    assert_eq!(
        expression("", "2 between 1 and 3"),
        "«def define X: «And «Literal 2» between «Literal 1» and «Literal 3»»»"
    );
    assert_eq!(
        expression("", "1 != 2"),
        "«def define X: «Not «Literal 1» != «Literal 2»»»"
    );
}

#[test]
fn interval_and_list_selectors_nest_their_converted_bounds() {
    // Each implicit conversion nests outside the node it converts, which holds the text. The
    // first interval converts to the list's element type by being rebuilt, in its place.
    assert_eq!(
        expression("", "{ Interval[1, 2), Interval(1.0, 3] }"),
        "«def define X: «List { «Interval Interval[«ToDecimal «Literal 1»», «ToDecimal «Literal \
         2»»)», «Interval Interval(«Literal 1.0», «ToDecimal «Literal 3»»]» }»»"
    );
}

#[test]
fn fluent_calls_operands_and_tuple_types_each_have_a_chunk() {
    let text = "library N\n\
        define fluent function F(x Integer) returns Integer: x + 1\n\
        define function G(y Tuple { a Integer }): y.a\n\
        define X: 4.F()";
    assert_eq!(
        rendered(text),
        [
            "«FunctionDef define fluent function F(«operand x «NamedTypeSpecifier Integer»») \
             returns Integer: «Add «OperandRef x» + «Literal 1»»»",
            "«FunctionDef define function G(«operand y «TupleTypeSpecifier Tuple { «element a \
             «NamedTypeSpecifier Integer»» }»»): «Property «OperandRef y».a»»",
            "«def define X: «FunctionRef «Literal 4».F()»»",
        ]
    );
}

#[test]
fn ratio_terms_and_method_queries() {
    assert_eq!(
        expression("", "1 'mg' : 2 'mg'"),
        "«def define X: «Ratio «numerator 1 'mg'» : «denominator 2 'mg'»»»"
    );
    // A method's query has no clauses of its own in the source.
    assert_eq!(
        expression("", "{ 1, 2 }.where($this > 1)"),
        "«def define X: «Query «List { «Literal 1», «Literal 2» }».where(«Greater «AliasRef \
         $this» > «Literal 1»»)»»"
    );
}
