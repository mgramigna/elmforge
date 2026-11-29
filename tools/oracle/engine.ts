/**
 * The only module that touches the translator's own engine (`@cqframework/cql/engine`, the same pinned package as
 * `translate.ts`). It runs ELM JSON, never CQL: the source provider serves JSON only, so the engine can't silently
 * recompile a Library from source.
 *
 * At v5.7.0 the `LibraryManager` loads ELM only when it carries a `CqlToElmInfo` annotation that names this
 * translator version and exactly this manager's compiler options; otherwise it falls back to CQL source. Elmforge
 * emits no `CqlToElmInfo` (ADR 0004) and the Oracles drop `translatorVersion`, so every Library is stamped with the
 * same annotation before it is served. The engine reads nothing else from it.
 */
import * as c2e from "@cqframework/cql/cql-to-elm";
import * as engine from "@cqframework/cql/engine";
import { SystemModelInfoProvider } from "@cqframework/cql/cql";
import { PROFILE, TRANSLATOR_VERSION } from "./pin.ts";

/** ELM JSON as parsed: `{ library: { identifier: { id }, ... } }`. */
export type Elm = { library: { identifier: { id: string }; annotation?: { type?: string }[] } & Record<string, unknown> };

export type Evaluation =
  /** The engine could not read the named Library's ELM. */
  | { kind: "unloadable"; library: string }
  /** Loading or evaluation threw, or the engine reported an exception. */
  | { kind: "error"; message: string }
  /** Every define of the root Library, by name. Values are the engine's runtime objects. */
  | { kind: "values"; values: Map<string, unknown> };

// One ModelManager for every run: it only caches the System Model Info.
const modelManager = new c2e.ModelManager();
modelManager.modelInfoLoader.registerModelInfoProvider(new SystemModelInfoProvider());

function makeOptions(): c2e.CqlCompilerOptions {
  const options = new c2e.CqlCompilerOptions();
  options.setOptions(PROFILE.options.map((name) => c2e.CqlCompilerOptions.Options.valueOf(name)));
  options.signatureLevel = c2e.LibraryBuilder.SignatureLevel.valueOf(PROFILE.signatureLevel);
  options.compatibilityLevel = PROFILE.compatibilityLevel;
  options.enableCqlOnly = false;
  return options;
}

function stamped(elm: Elm): string {
  const annotation = (elm.library.annotation ?? []).filter((a) => a.type !== "CqlToElmInfo");
  const info = {
    type: "CqlToElmInfo",
    translatorVersion: TRANSLATOR_VERSION,
    translatorOptions: PROFILE.options.join(","),
    signatureLevel: PROFILE.signatureLevel,
  };
  return JSON.stringify({ ...elm, library: { ...elm.library, annotation: [info, ...annotation] } });
}

const message = (error: unknown) => String((error as Error)?.message ?? error);

/**
 * Evaluates every define of `root`, loading it and anything it includes from `libraries` (keyed by Library id).
 * Each call gets a fresh `LibraryManager`, so nothing compiled in one run is reused by the next.
 */
export function evaluate(libraries: Map<string, Elm>, root: string): Evaluation {
  const sources = new Map([...libraries].map(([id, elm]) => [id, stamped(elm)]));
  let unloadable: string | null = null;
  const libraryManager = new c2e.LibraryManager(modelManager, makeOptions());
  // Built from the CQL-only factory, then given JSON content. The enum's own name is mangled in JS; toString isn't.
  const provider = c2e.createLibrarySourceProvider(() => null) as c2e.LibrarySourceProvider & {
    getLibraryContent: (identifier: { id: string }, type: unknown) => unknown;
  };
  provider.getLibraryContent = (identifier, type) => {
    const kind = String(type);
    // The manager asks for CQL only once it has refused the ELM.
    if (kind === "CQL") unloadable ??= identifier.id;
    const source = kind === "JSON" ? sources.get(identifier.id) : undefined;
    return source === undefined ? null : c2e.stringAsSource(source);
  };
  libraryManager.librarySourceLoader.registerProvider(provider);

  try {
    const params = new engine.EvaluationParams.Builder();
    params.libraryByName(root, new engine.EvaluationParams.LibraryParams.Builder().build());
    const results = new engine.CqlEngine(new engine.Environment(libraryManager)).evaluate(params.build());
    if (unloadable !== null) return { kind: "unloadable", library: unloadable };
    const exceptions = [...results.exceptions.asJsReadonlyMapView().values()];
    if (exceptions.length > 0) return { kind: "error", message: exceptions.map(message).join("; ") };
    const values = new Map<string, unknown>();
    for (const result of results.results.asJsReadonlyMapView().values()) {
      for (const [name, expression] of result.expressionResults.asJsReadonlyMapView()) {
        values.set(name, expression.value);
      }
    }
    return { kind: "values", values };
  } catch (error) {
    if (unloadable !== null) return { kind: "unloadable", library: unloadable };
    return { kind: "error", message: message(error) };
  }
}

/** A runtime value as the engine prints it, for reports. */
export function display(value: unknown): string {
  return value === null || value === undefined ? "null" : String(value);
}

/** A runtime Boolean as `true`, `false`, or `null`. Throws on any other value. */
export function truth(value: unknown): boolean | null {
  if (value === null || value === undefined) return null;
  if (value instanceof engine.Boolean) return value.value;
  throw new Error(`expected a Boolean, got ${display(value)}`);
}
