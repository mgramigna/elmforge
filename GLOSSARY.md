# Elmforge

Elmforge compiles HL7 Clinical Quality Language (CQL) into ELM JSON that execution engines consume.

## Language

### Inputs and outputs

**Library**:
A unit of CQL source headed by one `library` declaration, together with everything it declares.
_Avoid_: module, file, script

**ELM**:
Expression Logical Model: HL7's canonical tree representation of compiled CQL logic, defined by the ELM schemas.
_Avoid_: AST, IR

**ELM Library**:
The ELM tree that Elmforge produces from one Library.
_Avoid_: compiled library, output

**ELM JSON**:
The JSON serialization of an ELM Library, and the only output format Elmforge produces.
_Avoid_: the JSON, ELM XML

**Diagnostic**:
An error or warning about a Library, located in its source, that Elmforge returns alongside its output and never writes into ELM.
_Avoid_: error annotation, CqlToElmError, message

**Source Narrative**:
The CQL text of a declaration, carried in its ELM Library as nested chunks that each name the ELM node built from that text.
_Avoid_: annotation, narrative annotation, source map

**Literal Check**:
A compile-time check that a literal, as written, denotes a value its type can hold, never extended to calls or operators whose arguments are literals.
_Avoid_: value check, range check, constant check

**Model Info**:
A description of a data model's types (System, FHIR, QDM, and others) that a Library's types and retrieves resolve against.
_Avoid_: schema, profile, model definition

**Profile-informed Model Info**:
A Model Info whose types flatten profiles of a base model and carry Target Mappings back to that base model, as QI-Core 6 and earlier and US Core 6.1 and earlier do.
_Avoid_: legacy Model Info, flattened model

**Derived Model Info**:
A Model Info whose profile types derive from the types of another Model Info it requires, with no Target Mappings, as QI-Core 7 and US Core 7 and later do.
_Avoid_: new-style Model Info, chained model

**Declared Type**:
A class type that a Library defines in CQL source, making that Library the model the type belongs to, for itself and for each Library that includes it.
_Avoid_: inline model class, inline type, custom type

**Context Relationship**:
What a Declared Type says of a Context: which of its elements identify the subject it belongs to.
_Avoid_: context link, foreign key

**Target Mapping**:
A note on a Profile-informed Model Info element that says how an access to that element is expressed against the base model in ELM.
_Avoid_: target map, target note, expansion rule

**Retrieve**:
An expression that asks for the instances of one Model Info type, optionally filtered by terminology.
_Avoid_: query, fetch, data request

**Context**:
The scope a definition is evaluated in, either one that a Model Info or a Library declares, such as Patient, or `Unfiltered`.
_Avoid_: scope, subject

**Resolver**:
The host-supplied lookup that provides the Model Info and Library source a compilation needs.
_Avoid_: provider, loader, library manager

**Language Version**:
The edition of the CQL specification, 1.5 or 2.0, that a compilation applies to every Library it compiles, chosen by the host because CQL source never declares it.
_Avoid_: compatibility level, CQL version, spec version

**System Catalog**:
The built-in set of CQL operator signatures and implicit conversions that invocations resolve against.
_Avoid_: operator table, system library

**Declared Conversion**:
An implicit or explicit conversion between two types that a CQL 2.0 Library defines by naming a function, used in that Library and, if public, in each one that includes it directly.
_Avoid_: custom conversion, user-defined cast, conversion function

**Checked Tree**:
Elmforge's fully resolved, typed form of one definition, sitting between the syntax tree and ELM, in which every name, operator, and implicit conversion has been decided.
_Avoid_: typed AST, HIR, IR, annotated tree

### Verification

**Reference Translator**:
The cqframework CQL-to-ELM translator pinned in `references.toml`, used as the oracle for what ELM JSON a Library should produce.
_Avoid_: the Java translator, cql-to-elm, the reference implementation

**Differential Test**:
A comparison of Elmforge's ELM JSON with the Reference Translator's for the same Library, language version, Model Info, and translator options, after normalization.
_Avoid_: golden test, snapshot test

**Oracle**:
The Reference Translator's recorded output for one Library: its acceptance status, its errors, and, when it accepts, its ELM JSON, which a Differential Test compares against.
_Avoid_: golden file, snapshot, expected output

**Measure Corpus**:
The pinned published FHIR 4.0.1 measure Libraries, and the Libraries they include, that Differential Tests and performance baselines use.
_Avoid_: CMS bundles, measures, sample content

**Deviation**:
A recorded case where Elmforge's ELM JSON or diagnostics intentionally differ from the Reference Translator's, because the translator contradicts the CQL spec or the spec leaves the behavior undefined.
_Avoid_: known difference, exception, compat bug

**Conformance Suite**:
The official cqframework/cql-tests cases pinned in `tools/spec/sources.json`, which judge observable CQL behavior apart from ELM shape.
_Avoid_: the tests, spec tests
