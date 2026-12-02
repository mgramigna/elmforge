/**
 * The only module that touches the Reference Translator's Kotlin/JS API. Its `.d.mts` types come from Kotlin's
 * experimental TypeScript generator, so they are kept behind this one function.
 *
 * Provider setup follows issue #9's findings: JS has no provider discovery, so the System Model Info and the bundled
 * ones (ADR 0013) are registered by hand, and there is no default UCUM service, so a validate-only one is built from `@lhncbc/ucum-lhc` (quantity
 * validation ignores `validateUnits` at v5.7.0). Each translation gets a fresh `LibraryManager`, because the
 * manager owns both the options and the compiled-library cache. It also gets a fresh `ModelManager`, which remembers
 * one version per model name, but those that bring no Model Infos of their own share one
 * cache of built models: building FHIR takes 1-3 s.
 */
import { createRequire } from "node:module";
import * as c2e from "@cqframework/cql/cql-to-elm";
import { SystemModelInfoProvider } from "@cqframework/cql/cql";
import { bundledModelInfo } from "./bundled.ts";
import { PROFILE } from "./pin.ts";

const require = createRequire(import.meta.url);
const ucumUtils = require("@lhncbc/ucum-lhc").UcumLhcUtils.getInstance();

const unsupported = (): never => {
  throw new Error("UCUM operation not supported by the Oracle tool");
};

// The translator only calls validate(); the engine-only operations are left unsupported on purpose.
const ucumService = c2e.createUcumService(
  unsupported,
  (unit: string) => {
    const result = ucumUtils.validateUnitString(unit);
    return result.status === "valid" ? null : (result.msg[0] ?? "invalid unit");
  },
  unsupported,
  unsupported,
);

function makeOptions(): c2e.CqlCompilerOptions {
  const options = new c2e.CqlCompilerOptions();
  options.setOptions(PROFILE.options.map((name) => c2e.CqlCompilerOptions.Options.valueOf(name)));
  options.signatureLevel = c2e.LibraryBuilder.SignatureLevel.valueOf(PROFILE.signatureLevel);
  options.compatibilityLevel = PROFILE.compatibilityLevel;
  options.errorLevel = c2e.CqlCompilerException.ErrorSeverity.valueOf(PROFILE.errorLevel);
  options.validateUnits = PROFILE.validateUnits;
  options.enableCqlOnly = PROFILE.enableCqlOnly;
  return options;
}

// Keyed by model name and version, so a request can only reuse a model that the same request built. The bundled
// provider answers a request the same way every time and never with another version, which the cache would not
// re-check. A caller's own Model Infos may do either, so they never go through it.
const modelCache = new c2e.ModelManager().globalCache;

function makeModelManager(modelInfoSource: ModelInfoSource | null): c2e.ModelManager {
  const manager =
    modelInfoSource == null
      ? new c2e.ModelManager(undefined, undefined, undefined, modelCache)
      : new c2e.ModelManager();
  manager.modelInfoLoader.registerModelInfoProvider(new SystemModelInfoProvider());
  manager.modelInfoLoader.registerModelInfoProvider(
    c2e.createModelInfoProvider((id: string, _system: string | null, version: string | null) => {
      const xml = modelInfoSource?.(id, version) ?? bundledModelInfo(id, version);
      return xml == null ? null : c2e.stringAsSource(xml);
    }),
  );
  return manager;
}

/** Looks up an included Library's CQL text by name and version; `null` when it isn't in the corpus. */
export type IncludeSource = (id: string, version: string | null) => string | null;

/**
 * Looks up a Model Info's XML by name and version, before the bundled ones; `null` when it isn't there.
 */
export type ModelInfoSource = (id: string, version: string | null) => string | null;

export type Translation =
  | { kind: "translated"; json: string; exceptions: TranslatorException[] }
  | { kind: "crashed"; message: string };

/** One `translator.exceptions` entry. Positions are read from the matching `CqlToElmError` annotation. */
export type TranslatorException = { severity: string; annotation: Record<string, unknown> };

/** `modelInfoSource` is for a Library that brings its own Model Infos; it makes the translation build every model. */
export function translate(
  cql: string,
  includeSource: IncludeSource,
  modelInfoSource: ModelInfoSource | null = null,
): Translation {
  const libraryManager = new c2e.LibraryManager(makeModelManager(modelInfoSource), makeOptions(), null, ucumService);
  libraryManager.librarySourceLoader.registerProvider(
    c2e.createLibrarySourceProvider((id: string, _system: string | null, version: string | null) => {
      const text = includeSource(id, version);
      return text == null ? null : c2e.stringAsSource(text);
    }),
  );

  let translator: c2e.CqlTranslator;
  let json: string;
  try {
    translator = c2e.CqlTranslator.fromText(cql, libraryManager);
    json = translator.toJson();
  } catch (error) {
    // A translator crash is data, not a tool failure. Keep only the message: stacks hold machine paths.
    return { kind: "crashed", message: String((error as Error)?.message ?? error) };
  }

  // Every exception goes through LibraryBuilder.recordParsingException, which (at errorLevel=Info) also writes one
  // CqlToElmError annotation, in the same order. The exception's own locator is an unexported, name-mangled
  // TrackBack in JS, so the annotation is the stable source of positions and library identity.
  const exceptions = [...translator.exceptions.asJsReadonlyArrayView()];
  const annotations: Record<string, unknown>[] = (JSON.parse(json).library?.annotation ?? []).filter(
    (a: { type?: string }) => a.type === "CqlToElmError",
  );
  if (exceptions.length !== annotations.length) {
    throw new Error(
      `translator reported ${exceptions.length} exceptions but ${annotations.length} CqlToElmError annotations`,
    );
  }
  return {
    kind: "translated",
    json,
    exceptions: exceptions.map((exception, i) => {
      const annotation = annotations[i];
      if (annotation.message !== exception.message) {
        throw new Error(`exception ${i} does not match its annotation: ${exception.message}`);
      }
      return { severity: exception.severity.name, annotation };
    }),
  };
}
