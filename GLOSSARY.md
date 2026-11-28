# Elmforge

Elmforge compiles HL7 Clinical Quality Language (CQL) into ELM JSON that execution engines, such as Efficacy, consume.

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

**Model Info**:
A description of a data model's types (System, FHIR, QDM, and others) that a Library's types and retrieves resolve against.
_Avoid_: schema, profile, model definition

### Verification

**Reference Translator**:
The cqframework CQL-to-ELM translator pinned in `references.toml`, used as the oracle for what ELM JSON a Library should produce.
_Avoid_: the Java translator, cql-to-elm, the reference implementation

**Differential Test**:
A comparison of Elmforge's ELM JSON with the Reference Translator's for the same Library, language version, Model Info, and translator options, after normalization.
_Avoid_: golden test, snapshot test

**Deviation**:
A recorded case where Elmforge's ELM JSON or diagnostics intentionally differ from the Reference Translator's, because the translator contradicts the CQL spec or the spec leaves the behavior undefined.
_Avoid_: known difference, exception, compat bug

**Conformance Suite**:
The official cqframework/cql-tests cases pinned in `tools/spec/sources.json`, which judge observable CQL behavior apart from ELM shape.
_Avoid_: the tests, spec tests
