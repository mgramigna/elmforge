# Model Info format, sources, and licensing

Research for [#6](https://github.com/mgramigna/elmforge/issues/6) (child of map #1), feeding [Model Info ingestion and library resolution](https://github.com/mgramigna/elmforge/issues/15) and [Type system and overload resolution design](https://github.com/mgramigna/elmforge/issues/16). Date: 2026-11-27.

**Question.** What is Model Info, where do the System, FHIR, and QDM Model Infos come from, and what does a compiler need from them? This covers the modelinfo schema, where each Model Info is published (versions and licenses), how the Reference Translator loads and resolves Model Info, and which Model Info features type resolution and `Retrieve` emission depend on. It also covers JSON variants, Rust XML parsing for a pure wasm32 core, QI-Core and US Core, the System Model Info, and related translator bugs.

## Summary

- **Model Info is an XML document in namespace `urn:hl7-org:elm-modelinfo:r1`, defined by `modelinfo.xsd`, and the spec calls it non-normative.** The CQL spec says Model Info is "part of the reference implementation for CQL and not a normative aspect of the CQL specification". The XSD is still the de-facto contract. The 2.0 XSD adds only metadata on top of 1.5.3: bindings, constraints, descriptions, cardinality, search typing, and `ModelSpecifier.url`.
- **The schema is small but polymorphic.** A `modelInfo` holds `requiredModelInfo`, `typeInfo`, `conversionInfo`, and `contextInfo`. Each `typeInfo` is selected by `xsi:type`: `SimpleTypeInfo`, `ClassInfo`, `ProfileInfo`, `ListTypeInfo`, `IntervalTypeInfo`, `TupleTypeInfo`, or `ChoiceTypeInfo`. Each has deprecated and current spellings of the same data, and the translator accepts both.
- **The System Model Info is a 39-line file with 17 types.** It contains no conversions or contexts. It is Apache-2.0 in the translator repo and can be embedded. The translator always loads it implicitly, and every ELM library gets a `System` `UsingDef` with uri `urn:hl7-org:elm-types:r1`. In the JS and Wasm builds no provider is auto-registered, so callers must register System Model Info themselves (the translator's own Node example does this).
- **FHIR, US Core, and QI-Core Model Infos come from two sources.** One is the translator jar: FHIR 1.0.2–4.0.1, QI-Core 4.0.0–6.0.0, US Core 3.1.0/3.1.1/6.1.0 (Apache-2.0). The other is HL7 IG packages, as `Library/<Name>-ModelInfo` resources with base64 XML content: FHIR 4.0.1 in `hl7.fhir.uv.cql`, QI-Core 4.1.1/6.0.0/7.x in `hl7.fhir.us.qicore`, US Core 7.0.0 and 6.1.0-derived in `hl7.fhir.us.cql`, and US Core 9.0.0 in `hl7.fhir.us.core`. All packages checked are CC0-1.0. Either source can be redistributed.
- **I found QDM Model Info (4.1.2–5.6) only in the translator repo (Apache-2.0).** QDM 5.6 uses `ProfileInfo` for positive and negative datatypes, a QDM-specific `targetContextRelationship`, and `strictRetrieveTyping="true"`.
- **Type resolution needs these features:** class names, labels, and base types; element names and types (including choice, list, and interval types); `prohibited`; `ConversionInfo` (264 implicit FHIRHelpers conversions in FHIR 4.0.1); contexts; `requiredModelInfo` chaining; and the model's `url`, `targetUrl`, and `targetQualifier` for ELM type names.
- **`Retrieve` emission needs these features:** `retrievable`, `primaryCodePath`, `identifier` (becomes `templateId`), the class `target` and model `targetUrl` (become the `dataType` QName), `strictRetrieveTyping` (error versus warning), and the path types used to pick the code comparator. The translator ignores `primaryValueSetPath`, `search` for retrieve, and context relationships when emitting a retrieve.
- **"Profile-informed" Model Infos are the biggest hidden cost.** These are QI-Core ≤6 and US Core ≤6.1. Their element `target` mappings make the translator rewrite property access into `FHIRHelpers.ToConcept(%value)` calls, `Case` over types, and indexer queries. QI-Core 6.0.0 has 1,312 such mappings. "Derived" Model Infos (QI-Core 7, US Core 7+) replace this with `requiredModelInfo` chains (QICore 7.0.2 → USCore 7.0.0 → FHIR 4.0.1) and FHIR-typed elements.
- **Use roxmltree for Rust parsing.** No JSON Model Info format exists; the IG "JSON" is a FHIR Library wrapping base64 XML. `roxmltree` 0.21.2 is a read-only DOM with namespace resolution, licensed MIT OR Apache-2.0, and its only dependency is `memchr`. `quick-xml` 0.42.0 (MIT, same single dependency) also works. Both are pure Rust and should build for wasm32. Avoid serde-driven XML because the format relies on `xsi:type` polymorphism.

## 1. What Model Info is (spec position)

Throughout, `CQL@6ce7dfc` means https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/. That is the pinned Reference Translator v5.7.0 (`references.toml`).

- ELM itself is data-model-agnostic. A `UsingDef` names a model, and "the details of how that model description is provided are part of the physical representation" (`spec/v2.0.0/sections/04-logicalspecification/data-model/index.md`, https://cql.hl7.org/04-logicalspecification.html#data-model).
- The physical representation chapter lists what a data model reference must supply: name, version, URL (the XML namespace used for ELM type QNames), schema location, target qualifier, and context information with patient birth date. For each type it lists name, identifier, label, primary code filter, retrievable, context relationships, and target context relationships. It then says: "The information defined here is formally described in the modelinfo.xsd document… Note that the actual model info definition and associated artifacts are part of the reference implementation for CQL and not a normative aspect of the CQL specification" (`spec/v2.0.0/sections/07-physicalrepresentation/index.md` lines 68–99, https://cql.hl7.org/07-physicalrepresentation.html).
- `Retrieve.codeProperty`, `contextProperty`, and related attributes exist so that "ELM can be processed without reference to the model information" (`spec/v2.0.0/sections/04-logicalspecification/external-data/retrieve.md` lines 116–146). The compiler resolves Model Info facts into the ELM, so engines do not need Model Info.
- Model resolution rules (`spec/v2.0.0/sections/03-developersguide/data-models.md`, https://cql.hl7.org/03-developersguide.html#data-models-1):
  - An unqualified class name is searched in every model the library uses. A match in more than one model is an ambiguity error.
  - A qualified name searches only the named model.
  - The implicit System model is not counted for ambiguity. With only `using FHIR`, `Quantity` resolves to `FHIR.Quantity`.
  - Versions must match the supplied model.
  - Multiple versions of one model in a library SHALL NOT be used.
  - Model namespaces and aliases (`using hl7.fhir.us.core.USCore … called X`) are 2.0 trial-use.
- CQL 2.0 also lets libraries *define* models: `define type`, `define implicit conversion`, and `define context`, with tags such as `@retrievable` and `@primaryCodePath`. These are trial-use. The spec encourages implementations to compile them into 1.x-compatible Model Info (`spec/v2.0.0/sections/03-developersguide/defining-models.md`). ELM 2.0 adds matching `ClassInfoDef`, `ContextInfoDef`, and related nodes, also trial-use (`spec/v2.0.0/sections/04-logicalspecification/data-model/index.md`). None of this is in the 1.5.3 core.

## 2. The modelinfo schema

Sources:
- 2.0 / translator: `CQL@6ce7dfc/schemas/model/modelinfo.xsd` (654 lines). It is byte-identical to the 2.0.0 IG's `spec/v2.0.0/elm/schema/modelinfo.xsd` (no diff).
- 1.5.3: `.cache/spec-src/elm-1.5.3/schema/modelinfo.xsd`, pinned from HL7/cql@9c8135ad in `tools/spec/sources.json`.

Element and attribute names below are from the translator XSD; line numbers refer to it.

| Construct | Content | What matters to a compiler |
| --- | --- | --- |
| `modelInfo` / `ModelInfo` (l.3, 97–172) | children: `requiredModelInfo*`, `typeInfo*`, `conversionInfo*`, `contextInfo*`; attrs: `name` (req), `version`, `url` (req), `targetUrl`, `targetVersion`, `schemaLocation`, `targetQualifier`, deprecated `patientClassName`/`patientClassIdentifier`/`patientBirthDatePropertyName`, `caseSensitive`, `strictRetrieveTyping`, `defaultContext` | `name` matches the `using` identifier; `url` becomes the `UsingDef.uri` and the namespace of ELM type QNames; `targetUrl`/`targetVersion` override both at emit time |
| `ModelSpecifier` (`requiredModelInfo`, l.520–529) | `name` (req), `version`, `url` (2.0 only) | Dependency edges between models |
| `TypeInfo` (abstract, l.413–418) | `baseType` attr or `baseTypeSpecifier` child | Subtype graph |
| `SimpleTypeInfo` (l.419–439) | `namespace`, `name`, `target` | System primitives |
| `ClassInfo` (l.325–412) | children `parameter*` (generics), `element*`, `contextRelationship*`, `targetContextRelationship*`, `search*`, `inferenceExpression*`, `constraint*`; attrs `namespace`, `name` (req), `identifier`, `label`, `description`/`definition`/`comment`, `target`, `retrievable` (default false), `primaryCodePath`, `primaryValueSetPath` | Core of type resolution and retrieve |
| `ProfileInfo` (l.492–496) | extends `ClassInfo` with nothing added | Used by QDM negation profiles; becomes a `ProfileType` |
| `ClassInfoElement` (l.209–277) | `typeSpecifier` (deprecated) / `elementTypeSpecifier`, `binding`, `constraint*`; attrs `name`, `type` (deprecated) / `elementType`, `prohibited`, `oneBased`, `target`, `label`, `description`, `definition`, `comment`, `min`, `max`, `mustSupport` | Property types; `target` drives the profile-informed rewrite (§5.3) |
| `ListTypeInfo` / `IntervalTypeInfo` / `TupleTypeInfo` / `ChoiceTypeInfo` (l.440–519) | element/point type, tuple elements, choices (`type*` deprecated, `choice*` current) | Named structural types |
| `TypeSpecifier` family (l.530–654) | `NamedTypeSpecifier` (`namespace`, deprecated `modelName`, `name`), `ListTypeSpecifier`, `IntervalTypeSpecifier`, `ChoiceTypeSpecifier`, `TupleTypeSpecifier`, `ParameterTypeSpecifier`, `BoundParameterTypeSpecifier` | Inline types; choice and list types for elements come through here |
| `ConversionInfo` (l.497–505) | `functionName` (req, e.g. `FHIRHelpers.ToCode`), `fromType`/`fromTypeSpecifier`, `toType`/`toTypeSpecifier` | Implicit conversions for overload resolution |
| `ContextInfo` (l.8–34) | `contextType` (NamedTypeSpecifier), `name`, `keyElement` (`;`-separated), `birthDateElement` | `context Patient` resolution |
| `RelationshipInfo` (l.35–49) | `context`, `relatedKeyElement` (`;`-separated) | Related-context retrieve (spec intent) |
| `SearchInfo` (l.50–96) | `name`, `path`, `type`/`typeSpecifier`, … | `?name` search-path property access (1.5 trial-use) |

Notes:
- **Two spellings everywhere.** `type` versus `elementType`, `typeSpecifier` versus `elementTypeSpecifier`, `ChoiceTypeInfo.type` versus `choice`, and `modelName` versus `namespace`. Real files mix them. FHIR 4.0.1 still uses `<typeSpecifier xsi:type="ChoiceTypeSpecifier">` (`CQL@6ce7dfc/quick/src/main/resources/org/hl7/fhir/fhir-modelinfo-4.0.1.xml` l.39). The translator reads the new spelling first and falls back to the old one (`CQL@6ce7dfc/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/ModelImporter.kt` l.372–407, 687–699, 184–194).
- **String type names are a second encoding.** Type names in attributes may be qualified (`System.Integer`) or bare. They may also use legacy string forms `List<X>` and `Interval<X>`, which the importer parses by hand (`ModelImporter.kt` l.245–278 and 324–345).
- **What 1.5.3 lacks compared with 2.0.** Diffing the two XSDs shows 2.0 adds `SearchInfo` typing and labels, `BindingInfo`/`BindingStrength`, `ConstraintInfo`/`ExpressionInfo`, `inferenceExpression`, element `label`/`description`/`definition`/`comment`/`min`/`max`/`mustSupport`, class `description`/`definition`/`comment`, and `ModelSpecifier.url`. None of these affect translation. A parser written to the 2.0 XSD handles 1.5.3 files.

## 3. Where Model Infos are published, versions, licensing

### 3.1 System

- File: `CQL@6ce7dfc/cql/src/commonMain/resources/org/hl7/elm/r1/system-modelinfo.xml` (39 lines). Header: `name="System" version="1.0.0" url="urn:hl7-org:elm-types:r1" targetQualifier="system"`.
- Contents: `SimpleTypeInfo` Any, Boolean, Integer, Long, Decimal, String, DateTime, Date, Time; `ClassInfo` Quantity, Ratio, Code, Concept, Vocabulary, ValueSet and CodeSystem (both extend Vocabulary). There are no List, Interval, Tuple, or Choice entries; those are structural, built into the compiler.
- An identical copy ships as `CQL@6ce7dfc/examples/js/cql2elm-nodejs/models/system-modelinfo.xml`.
- License: Apache-2.0 (`CQL@6ce7dfc/LICENSE`; README "License" section l.148–167). It can be embedded. It is also small enough to replace with a hard-coded Rust table, as long as the result matches the file exactly.

### 3.2 FHIR

| Source | Versions | License |
| --- | --- | --- |
| Translator jar, `CQL@6ce7dfc/quick/src/main/resources/org/hl7/fhir/` | `fhir-modelinfo-` 1.0.2, 1.4, 1.6, 1.8, 3.0.0, 3.0.1, 3.2.0, 4.0.0, 4.0.1 (4.0.1: 3.48 MB, 931 ClassInfos) | Apache-2.0 |
| `hl7.fhir.uv.cql#2.0.0` ("Using CQL With FHIR"), `Library/FHIR-ModelInfo` at canonical `http://hl7.org/fhir/uv/cql/Library/FHIR-ModelInfo`, https://hl7.org/fhir/uv/cql/Library-FHIR-ModelInfo.html | 4.0.1 (761 KB XML) | package `license: CC0-1.0` (`package/package.json`, fetched from https://packages.fhir.org/hl7.fhir.uv.cql/2.0.0) |

- The two FHIR 4.0.1 files agree on type count (931), conversions (264), contexts, and `primaryCodePath` count (67).
- The IG copy drops descriptions, bindings, and `search` entries. It writes fewer choice specifiers as `ChoiceTypeSpecifier` (186 versus 492). It also has one more `retrievable="true"` (148 versus 147). These are counts I measured on the files.
- Differential tests must load the *same* file into both compilers.

### 3.3 QI-Core and US Core (used by CMS measures)

| Model Info | Where | Internal `version` / notes |
| --- | --- | --- |
| QICore 4.0.0, 4.1.0, 4.1.1, 5.0.0, 6.0.0 | translator jar, `CQL@6ce7dfc/quick/src/main/resources/org/hl7/fhir/qicore-modelinfo-*.xml` | profile-informed |
| QICore 4.1.1 | `hl7.fhir.us.qicore#4.1.1`, `package/Library-QICore-ModelInfo.json` | **XML says `version="4.1.0"`** while the Library says 4.1.1. `using QICore version '4.1.1'` would fail the translator's version check if this copy were used (§4.2) |
| QICore 6.0.0 | `hl7.fhir.us.qicore#6.0.0` (https://hl7.org/fhir/us/qicore/STU6/Library-QICore-ModelInfo.html) | profile-informed; 1,312 element `target`s |
| QICore 7.0.0 / 7.0.2 | `hl7.fhir.us.qicore#7.0.2` (https://hl7.org/fhir/us/qicore/Library-QICore-ModelInfo.html) | derived; `requiredModelInfo` System 1.0.0, **FHIR 4.0.1, USCore 7.0.0**; 0 element targets; package depends on `hl7.fhir.us.core 7.0.0` and `hl7.fhir.uv.cql 2.0.0` |
| USCore 3.1.0, 3.1.1, 6.1.0 | translator jar | profile-informed |
| USCore 7.0.0 | `hl7.fhir.us.cql#1.0.0` ("Common CQL Assets for FHIR (US-Based)"), `Library/USCore-ModelInfo` at `http://hl7.org/fhir/us/cql/Library/USCore-ModelInfo` | derived; requires FHIR 4.0.1. **Not** in the `hl7.fhir.us.core#7.0.0` package |
| USCore 6.1.0-derived, QICore 6.0.0-derived, C4BB | `hl7.fhir.us.cql#2.0.0` | derived variants; QICore-derived requires `USCore 6.1.0-derived` |
| USCore 9.0.0 | `hl7.fhir.us.core#9.0.0`, under `package/example/Library-USCore-ModelInfo.json` (https://hl7.org/fhir/us/core/Library-USCore-ModelInfo.html) | Library `url` is `http://hl7.org/fhir/Library/USCore-ModelInfo`, which does **not** follow the `<namespace url>/Library/<name>-ModelInfo` convention |

- US Core packages 6.1.0, 7.0.0, and 8.0.0 contain no ModelInfo. I checked by listing package tarballs from packages.fhir.org.
- Every package checked declares `"license": "CC0-1.0"`: `hl7.fhir.us.qicore` 4.1.1/6.0.0/7.0.2, `hl7.fhir.us.core` 6.1.0–9.0.0, `hl7.fhir.uv.cql` 2.0.0, and `hl7.fhir.us.cql` 1.0.0/2.0.0. The IG page footers link a CC0 badge to http://hl7.org/fhir/R4/license.html.
- **Packaging convention** (https://hl7.org/fhir/uv/cql/using-modelinfo.html):
  - Libraries "SHALL conform to the CQLModelInfo profile".
  - The canonical is `<CQL model namespace url>/Library/<CQL model name>-ModelInfo`.
  - `Library.name` is the model name and `Library.version` is the model version.
  - The namespace name is the IG packageId.
  - Settings for generating Model Info come from `cqf-modelInfo-*` extensions or a `cqf-modelInfoSettings` Parameters resource.
  - The page defines **derived** Model Info (profile → ClassInfo whose `baseType` is its `baseDefinition`; supports logic reuse) and **profile-informed** Model Info (`baseType` from the profile `type`, slices and extensions flattened into elements, each element carrying a `target` mapping "that specifies an expansion to be performed by the translator"; "used for USCore and QICore versions 6 and below").
- The translator's NPM loader follows this convention. It looks up `<system or package canonical>/Library/<id>-ModelInfo` at the requested version and returns the first `application/xml` attachment (`CQL@6ce7dfc/cqf-fhir-npm/src/main/kotlin/org/cqframework/fhir/npm/NpmModelInfoProvider.kt`).

### 3.4 QDM

- Translator jar, `CQL@6ce7dfc/qdm/src/main/resources/gov/healthit/qdm/`: 4.1.2 (`qdm-modelinfo.xml`), 4.2, 4.3, 5.0, 5.0.1, 5.0.2, 5.3, 5.4, 5.5, 5.6. License Apache-2.0.
- QDM 5.6 header: `url="urn:healthit-gov:qdm:v5_6" … version="5.6" strictRetrieveTyping="true"`, deprecated patient attributes, 65 `ClassInfo` plus 65 `ProfileInfo` such as `PositiveAssessmentOrder`/`NegativeAssessmentOrder` with labels like `"Assessment, Not Ordered"` (`qdm-modelinfo-5.6.xml` l.2–4, l.1034–1037).
- The QDM specification is published by CMS on the eCQI Resource Center (https://ecqi.healthit.gov/qdm/versions). I found no Model Info XML published outside the translator repo. Treat the cqframework copy as the authoritative source.

### 3.5 Licensing conclusion

- Translator-bundled files are Apache-2.0. IG-packaged files are CC0-1.0.
- Both allow embedding and redistribution. Apache-2.0 requires keeping the license and NOTICE attribution, so add an entry to `THIRD_PARTY_NOTICES.md`.
- Model Info is *not* part of the "© HL7, all rights reserved" CQL spec text. The XSD also exists in the Apache-2.0 translator repo (`schemas/model/modelinfo.xsd`), so a Rust reimplementation derived from it is fine.

## 4. How the Reference Translator loads and resolves Model Info

### 4.1 Providers and loading

- `ModelInfoProvider.load(ModelIdentifier): ModelInfo?` (`CQL@6ce7dfc/cql/src/commonMain/kotlin/org/hl7/cql/model/ModelInfoProvider.kt` l.8–9). `ModelIdentifier` is `(id, system?, version?)` (`ModelIdentifier.kt`).
- `ModelInfoLoader.getModelInfo` asks providers in registration order and returns the first non-null result. If none answers, it throws "Could not resolve model info provider…" (`CQL@6ce7dfc/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/ModelInfoLoader.kt` l.33–47). `registerModelInfoProvider(provider, priority)` can prepend a provider (l.51–62).
- Providers are discovered through the platform `getModelInfoProviders`:
  - JVM uses `ServiceLoader` (`cql-to-elm/src/jvmMain/.../ModelInfoProviderJvm.kt` l.7). The service files register `SystemModelInfoProvider` (cql module), the FHIR/QICore/USCore/QUICK providers (quick module), and `QdmModelInfoProvider` (qdm module) (`*/META-INF/services/org.hl7.cql.model.ModelInfoProvider`).
  - **JS and Wasm return an empty list** (`ModelInfoProviderJs.kt` l.7, `ModelInfoProviderWasmJs.kt` l.8). Nothing, not even System, is registered automatically. The npm README says "Register the necessary model info providers with the model manager here" (`CQL@6ce7dfc/npm-cql/README.md` l.21–23). The Node example registers a `DefaultModelInfoProvider` over a `models/` directory containing `system-modelinfo.xml` (`CQL@6ce7dfc/examples/js/cql2elm-nodejs/index.mjs` l.12–16).
  - The System XML *is* inlined into the JS and Wasm builds as `systemModelInfoXml` (`CQL@6ce7dfc/cql/build.gradle.kts` l.25–35; `SystemModelInfoProviderJs.kt`). JS callers could register `new SystemModelInfoProvider()` instead of shipping the file.
- `createModelInfoProvider((id, system, version) -> Source?)` is the callback-based provider exposed to JS (`ModelInfoProvider.kt` l.10–24; Wasm `createModelInfoProviderReference` l.12–22). It matches the resolver shape Elmforge wants.
- **Bundled providers match versions exactly**, with one default each for an unversioned `using`:
  - FHIR: `"3.0.0", ""` (`quick/.../FhirModelInfoProvider.kt` l.64–65). An unversioned `using FHIR` gets **3.0.0**, not 4.0.1.
  - QICore: `"6.0.0", ""` (`QICoreModelInfoProvider.kt` l.58–59).
  - USCore: `"6.1.0", ""` (`UsCoreModelInfoProvider.kt` l.50–51).
  - QDM: `"5.6", ""` (`QdmModelInfoProvider.kt` l.80–81).
  - When namespaces are in use, each also checks `system` against its URL. For example FHIR checks `http://hl7.org/fhir` and QDM checks `urn:healthit-gov`.
- `DefaultModelInfoProvider(path)` looks for `<name lowercase>-modelinfo[-<version>].xml`. Failing that, it picks the newest file whose version is `compatibleWith` the request (`DefaultModelInfoProvider.kt` l.15, 36–110). This is filesystem behaviour that Elmforge's pure core should keep out.
- Parsing: `parseModelInfoXml(String)` → generic XML tree → `ModelInfo.fromXmlElement`, where `ModelInfo` classes are generated from `modelinfo.xsd` (`cql/src/commonMain/kotlin/org/hl7/elm_modelinfo/r1/serializing/XmlModelInfoReader.kt` l.11–18; `cql/build.gradle.kts` l.9–15). The JS and Wasm XML backends use the DOM `DOMParser` or the `saxes` polyfill (`shared/src/jsMain/.../XmlJs.kt`, `XmlParserPolyfill.kt`). There is no JSON Model Info reader anywhere in the repo.

### 4.2 Model manager, versions, implicit System

- `ModelManager.resolveModel` caches per translation by path (namespace + name) and globally by `ModelIdentifier` (`ModelManager.kt` l.151–173).
- `checkModelVersion` rejects a request whose version is non-null and differs from the loaded `modelInfo.version` (l.175–183). This is an exact string comparison. A `using` without a version accepts whatever loads.
- Circular references are detected (l.130).
- The `System` id builds a `SystemModel` (l.104–124). `SystemModel` is a typed accessor over the System types (`model/SystemModel.kt`).
- `isWellKnownModelName` lets FHIR, QDM, USCore, QICore, and QUICK resolve without a namespace inside a namespace-aware library (`ModelManager.kt` l.93–102; used in `Cql2ElmVisitor.visitUsingDefinition` l.117–126). `called` aliases must equal the model name in this translator: "Local identifiers for models must be the same as the name of the model in this release" (l.139–141). The 2.0 alias feature is therefore not supported at v5.7.0.
- `requiredModelInfo` entries are resolved recursively through the same manager. **System is always imported into each model's index** (`ModelImporter.kt` l.60–80).
- In `LibraryBuilder`:
  - `beginTranslation()` loads the System library (l.583–585, 464–468) through `systemModel` → `getModel(ModelIdentifier("System"), "System")` (l.437–439).
  - `getModel` adds a `UsingDef` to the ELM for every model it loads, System included. The `UsingDef` has the local identifier, the requested version, and `uri = modelInfo.url` (l.213–228, 251–265). That is why translator ELM always starts with `{"localIdentifier":"System","uri":"urn:hl7-org:elm-types:r1"}`. See every `usings` in `spec/v2.0.0/examples/*.json`, e.g. `CMS146v2QDM.json`.
  - `endTranslation()` → `applyTargetModelMaps()` rewrites each `UsingDef.uri`/`version` to `targetUrl`/`targetVersion` when `targetUrl` is set (l.594–596, 2842–2852). Going by the code, a QICore `using` is emitted with uri `http://hl7.org/fhir` and a null version, because the QICore files set no `targetVersion`. I read this from code only and did not run it.
  - `getModel("FHIR")` has a special case: with no `using FHIR`, it resolves by URI `http://hl7.org/fhir`, "for FHIR-derived models that include FHIR Helpers" (l.442–450).
- Model loading also merges each model's `conversionInfo` into the library's `ConversionMap` (l.206–210, 245–249). Every model conversion is imported as **implicit** (`ModelImporter.kt` l.91–106).

### 4.3 Type-name resolution (model-qualified names)

`LibraryBuilder.resolveTypeName(modelName?, typeName)` (l.337–386):
1. It tries **labels** first, across all models or within the named model (`resolveLabel` l.285–301). An ambiguous label is an error.
2. For unqualified names it tries the **default model** first. The default model is the first non-System model loaded (l.92–98). Only then does it scan all models and raise an error if more than one matches.
3. For qualified names (`FHIR.Quantity`, `System.Integer`) it looks only in that model.
4. It enforces language version: Long, Vocabulary, CodeSystem, and ValueSet require compatibility level 1.5, except inside FHIRHelpers (l.367–384).

The "default model first" step differs from the spec's "ambiguous among explicit models" rule (§1). With `using FHIR` and `using QDM`, an unqualified name present in both resolves to whichever model was declared first instead of raising an error. Elmforge has to reproduce this to match ELM, so flag it in #16.

`Model.resolveTypeName` looks up qualified names first and then simple names (`model/Model.kt` l.38–60).

**`caseSensitive` is inverted:** when it is `true`, both indexes lowercase their keys (`Model.kt` l.103–107; `ModelImporter.kt` l.163–168). That makes lookup case-*insensitive*, the opposite of the XSD documentation (XSD l.157–161). No shipped or IG file sets `caseSensitive` (grep over all bundled and downloaded files), so this is latent.

Context resolution:
- It checks the default model first, then scans all models (`LibraryBuilder.resolveContextName` l.303–330).
- `Model.resolveContextName` falls back to a "default context" for any class type whose name matches exactly, keyed by `id` (`Model.kt` l.63–97).
- Older files with no `contextInfo` get a context synthesized from `patientClassName` (`ModelImporter.kt` l.121–137).
- `AgeInYears()`-style rewriting into `CalculateAgeInYears(…birthDate…)` reads the **deprecated `patientBirthDatePropertyName` of the default model**, not `ContextInfo.birthDateElement` (`SystemFunctionResolver.kt` l.375–390).

## 5. What type resolution and `Retrieve` emission depend on

### 5.1 Type system (#16)

`ModelImporter` turns Model Info into `DataType`s (`ModelImporter.kt` l.139–149, 170–180, 347–699):
- Simple and class types are qualified as `<model>.<name>`. `baseType` defaults to `System.Any`. A `ProfileInfo` becomes a `ProfileType`.
- Element types are resolved from specifiers. An unresolvable element type becomes `System.Any` (l.467–496).
- Element flags `prohibited`, `oneBased`, and `target` are carried. Property access to a `prohibited` element is an error (`LibraryBuilder.resolveProperty` l.2461–2467).
- Class attributes `identifier`, `label`, `target`, `retrievable`, and `primaryCodePath` are copied (l.638–644). **`primaryValueSetPath` is never copied.** The `ClassType` field exists but nothing in the translator sets it (`cql/src/commonMain/kotlin/org/hl7/cql/model/ClassType.kt` l.50–54).
- `search` entries become `SearchType`s, accessed as `?name` at 1.5 (`LibraryBuilder.kt` l.2453–2459).
- Choice types: property access on a `Choice<…>` resolves against every alternative and returns a choice of the results (`LibraryBuilder.kt` l.2491–2535). List types: property access on a list traverses into the elements unless list traversal is disabled (l.2536–2542). Both shapes come straight from the Model Info, e.g. FHIR `value[x]` written as `ChoiceTypeSpecifier`.
- Generic class parameters (`parameter`, `ParameterTypeSpecifier`, `BoundParameterTypeSpecifier`, `Map<K,V>` names) are supported (l.409–578, 701–770). They appear only in test Model Infos.
- Model conversions (FHIR 4.0.1: 264 `FHIRHelpers.ToX` entries starting at l.28734) feed implicit conversion in overload resolution, through the `ConversionMap` (§4.2).

Related open translator bugs:
- **#1872** (open): overload resolution compares a choice-typed argument's alternatives by type equality instead of subtyping. https://github.com/cqframework/clinical_quality_language/issues/1872. Choice types come from Model Info `ChoiceTypeSpecifier`s.
- **#1871** (open): a null `else` branch is replaced with an Interval when built from a choice-typed QICore 6.0.0 property (`condition.abatement`). https://github.com/cqframework/clinical_quality_language/issues/1871. This involves profile-informed choice elements and their target mappings.
- **#1831** (open): function resolution and casting fail for a choice of *sibling* profiles that both derive from the declared parameter type. https://github.com/cqframework/clinical_quality_language/issues/1831. This shows up with derived Model Infos (USQualityCore/QICore), where profiles are distinct ClassInfos.

Differential tests over QICore or US Core content will hit these. Decide per bug whether to match the translator or the spec.

### 5.2 `Retrieve` emission

From `Cql2ElmVisitor.visitRetrieve` / `buildRetrieve` (`CQL@6ce7dfc/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt` l.2880–3405):
- Resolve the topic through `resolveTypeName` (labels allowed, e.g. QDM `"Encounter, Performed"`). The resolved type must be a `ClassType` with `retrievable` set, or the error is "does not support retrieval" (l.2889–2894). The result type is the declared class or profile itself, not its base type (l.2897–2907).
- **`strictRetrieveTyping`** from the type's model decides whether code-path and terminology problems are errors or warnings (l.2908–2910 and every `useStrictRetrieveTyping` branch).
- Code path: an explicit `[X: path in …]` path wins. Otherwise use `primaryCodePath`. With neither, the warning or error is "does not specify a code path and … no primary code path" (l.2916–2933). The path is type-checked with `resolvePath` (l.2935–2952).
- If the code path is choice-typed and no comparator is given, the visitor emits **one Retrieve per alternative joined with `Union`**. A hard-coded QI-Core special case covers Medication* `Reference` alternatives: it emits a `[MedicationRequest] with [Medication] such that …` query (l.2966–3137).
- The comparator (`in`, `~`, `=`, `contains`) is inferred from the code property and terminology types. `System.Vocabulary` matters here, and the 1.5 compatibility level changes the result (l.3183–3330). A `List<Concept>` terminology target is rewritten to codes (l.3332–3373).
- ELM fields come from Model Info (l.3172–3176, `TypeBuilder.dataTypeToQName` l.25–33):
  - `dataType` = QName(`targetUrl` ?: `url`, class `target` ?: simple name). JSON writes this as `"{uri}Name"`, e.g. `"{urn:healthit-gov:qdm:v5_5}PositiveEncounterPerformed"`.
  - `templateId` = class `identifier`.
  - `codeProperty` = the code path.
  - `context` = the related-context expression.
  - The translator **does not emit** `idProperty`, `contextProperty`, `valueSetProperty`, or `date*Property`.
- **Related-context retrieve and the relationship data disagree.**
  - The spec says Model Info determines the context-id attribute, e.g. `linkedPatientId` (`spec/v2.0.0/sections/03-developersguide/related-context-retrieves.md`). The spec's example ELM has `context: Property(path "linkedPatientId", source ExpressionRef "Mother")` (`spec/v2.0.0/examples/Example.RelatedContextRetrieve-0.1.0.json`).
  - At v5.7.0 the translator emits the bare `ExpressionRef` (`Cql2ElmVisitor.kt` l.3177–3182). Its own test asserts `retrieve.context as ExpressionRef` with name `Mother` (`cql-to-elm/src/jvmTest/kotlin/org/cqframework/cql/cql2elm/SemanticTests.kt` l.369–388).
  - `contextRelationship` and `targetContextRelationship` are imported (`ModelImporter.kt` l.145–147, 660–675) but never read during translation (grep: `getRelationships` and `getTargetRelationships` have no callers).
  - Spec example and translator output disagree here. Match the translator for differential tests and record the divergence.

### 5.3 Profile-informed `target` mappings

- **How it works.** When a property resolves to an element with `target`, `applyTargetMap` rewrites the access (`LibraryBuilder.kt` l.2855 onward; grammar comment l.2867–2886):
  - `%value.x` becomes a property access.
  - `Lib.Fn(%value)` becomes a `FunctionRef`.
  - `T1:map;T2:map` becomes a `Case` of `Is` tests.
  - `%parent.path[k=v,…].tail` becomes a query with a where clause, optionally wrapped in `SingletonFrom`.
  - `[x]` is stripped.
- **Scale.** QICore 6.0.0 has 560 `%value.value`, 482 `FHIRHelpers.ToConcept(%value)`, 113 `FHIRHelpers.ToValue(%value)`, and more. Examples: `qicore-modelinfo-6.0.0.xml` l.34 and l.1117.
- **ELM effect.** Together with `targetUrl="http://hl7.org/fhir"` and class `target="Condition"`, the ELM refers to base FHIR. The using URI is rewritten and `dataType` becomes `{http://hl7.org/fhir}Condition` with `templateId` set to the profile URL.
- **Consequence.** Supporting QICore ≤6 or US Core ≤6.1 means implementing this mini-language. Derived Model Infos (QICore 7.x, US Core 7.0.0+) have no element targets. They use `requiredModelInfo` chains and FHIR-typed elements with `baseType` such as `USCore.ConditionEncounterDiagnosisProfile`, and lean on FHIR `ConversionInfo` instead.

## 6. Implications for Elmforge's pure wasm32 core

- **Ingestion API.** The core should accept Model Info as already-provided bytes or strings, keyed by `(name, namespace-uri?, version?)`, through the resolver the caller passes in. That mirrors `createModelInfoProvider`'s callback (§4.1).
  - The core must handle `requiredModelInfo` recursion through the same resolver, plus cycle detection.
  - It must apply exact-match version checks with the translator's quirk that an unversioned `using` accepts anything.
  - Defaults such as "unversioned FHIR = 3.0.0" are a host or provider policy, not core logic.
- **Embed System.** Ship the 39-line System Model Info, or an equivalent compiled table, inside the core so callers never have to register it. Emit the System `UsingDef` exactly as the translator does.
- **Parser choice.**
  - `roxmltree` 0.21.2 (MIT OR Apache-2.0; only dependency `memchr`; `std` is an optional feature) gives a read-only DOM with namespace lookup. That is what `xsi:type="ns4:ClassInfo"` needs: resolve the attribute value's prefix against in-scope namespaces, since files use the `ns4:` prefix (System, QDM) and the default namespace (FHIR, QICore) interchangeably.
  - `quick-xml` 0.42.0 (MIT; only dependency `memchr`) is a streaming alternative. Its serde layer does not handle `xsi:type` dispatch well.
  - Crate metadata is from the crates.io API (https://crates.io/crates/roxmltree, https://crates.io/crates/quick-xml). Both are pure Rust with no I/O in the parse path and should compile for `wasm32-unknown-unknown`. I have not tested this.
  - The largest input is FHIR 4.0.1 at 3.5 MB. QICore 6 is 1.4 MB. A DOM parse of that size is fine. Parse once into an owned, interned Rust model, then drop the DOM.
- **JSON.** No JSON Model Info format exists. IG "JSON" downloads are FHIR `Library` resources whose `content` is a base64 `application/xml` attachment. All five Libraries I decoded had only that content type. A host could unwrap `Library` JSON to XML. The core should take XML only, or optionally a precompiled Elmforge-native form produced at build time.
- **Fixtures.**
  - For differential tests, use the translator-bundled files: they are what the Reference Translator loads by default on the JVM.
  - IG-published files differ: FHIR 4.0.1 differs in choice spelling and retrievable count, and QICore 4.1.1 carries the wrong internal version.
  - Record file hashes alongside test cases.

## Sources

- Reference Translator v5.7.0 at `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8`: https://github.com/cqframework/clinical_quality_language/tree/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8 (paths and lines cited inline; LICENSE Apache-2.0).
- CQL 2.0.0 spec sections (local `spec/v2.0.0/…`, canonical https://cql.hl7.org/), 1.5.3 XSD pinned in `tools/spec/sources.json`.
- Using CQL With FHIR 2.0.0: https://hl7.org/fhir/uv/cql/using-modelinfo.html, https://hl7.org/fhir/uv/cql/Library-FHIR-ModelInfo.html.
- QI-Core: https://hl7.org/fhir/us/qicore/STU6/Library-QICore-ModelInfo.html, https://hl7.org/fhir/us/qicore/Library-QICore-ModelInfo.html, https://hl7.org/fhir/us/qicore/STU4.1.1/Library-QICore-ModelInfo.html.
- US Core: https://hl7.org/fhir/us/core/Library-USCore-ModelInfo.html; US CQL IG: https://hl7.org/fhir/us/cql/Library-USCore-ModelInfo.html.
- FHIR packages (license, dependencies, contents): https://packages.fhir.org/hl7.fhir.us.qicore/{4.1.1,6.0.0,7.0.2}, https://packages.fhir.org/hl7.fhir.us.core/{6.1.0,7.0.0,8.0.0,9.0.0}, https://packages.fhir.org/hl7.fhir.uv.cql/2.0.0, https://packages.fhir.org/hl7.fhir.us.cql/{1.0.0,2.0.0}.
- FHIR R4 license: http://hl7.org/fhir/R4/license.html. QDM versions: https://ecqi.healthit.gov/qdm/versions.
- Translator issues: #1872, #1871, #1831 (URLs inline).
- crates.io: https://crates.io/crates/roxmltree, https://crates.io/crates/quick-xml.
