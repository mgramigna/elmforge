/**
 * The sources `elmforge-cli` bundles, read from its own copies so that both compilers load one file (ADR 0013). A
 * request with a version wants exactly that version; one without accepts the bundled one.
 */
import * as fs from "node:fs";
import * as path from "node:path";

const BUNDLED = path.resolve(import.meta.dirname, "../../crates/elmforge-cli/bundled");
const VERSION = "4.0.1";

function read(name: string, extension: string, id: string, version: string | null): string | null {
  if (id !== name || (version != null && version !== VERSION)) return null;
  return fs.readFileSync(path.join(BUNDLED, `${name}-${VERSION}.${extension}`), "utf8");
}

/** The bundled Model Info XML for a request, or `null`. */
export function bundledModelInfo(id: string, version: string | null): string | null {
  return read("FHIR", "xml", id, version);
}

/** The bundled Library's CQL for a request, or `null`. */
export function bundledLibrary(id: string, version: string | null): string | null {
  return read("FHIRHelpers", "cql", id, version);
}
