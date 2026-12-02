/**
 * Regenerates every Oracle in the corpus with the pinned Reference Translator (ADR 0006).
 *
 *   npm ci --prefix tools/oracle      # once: installs the pinned translator
 *   node tools/oracle/generate.ts     # rewrites every Oracle under tests/corpus/
 *
 * Every `<stem>.cql` under `tests/corpus/` is translated on its own, so each included Library gets its own Oracle.
 * Beside it the tool writes:
 *
 *   <stem>.status.json   status (accepted | rejected | crashed) and the full translator.exceptions list
 *   <stem>.elm.json      the translator's ELM JSON, only when it accepts
 *
 * The ELM is near-raw: made deterministic (keys sorted, two-space indent, `CqlToElmInfo.translatorVersion` dropped)
 * but not normalized. Number tokens keep their exact source digits. Normalization happens only in Rust, at compare
 * time. Includes resolve from `<Name>-<version>.cql`, then `<Name>.cql`, in the same case directory, and Model Infos
 * from `.xml` files named the same way; both fall back to the sources `elmforge-cli` bundles (ADR 0013).
 *
 * Stale `*.status.json` and `*.elm.json` files are deleted, so CI can regenerate and fail on any `git status` change.
 * Dev-only: never part of `cargo build`, and `cargo test` reads only the committed files.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { bundledLibrary } from "./bundled.ts";
import { checkInstalledPin, PROFILE, TRANSLATOR_VERSION } from "./pin.ts";
import { translate } from "./translate.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const CORPUS = path.join(ROOT, "tests/corpus");
const OUTPUT_SUFFIXES = [".status.json", ".elm.json"];

/** Every directory under the corpus, depth-first in byte order of names. */
function directories(dir: string): string[] {
  const children = fs
    .readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  return [dir, ...children.flatMap((name) => directories(path.join(dir, name)))];
}

/**
 * Sorts object keys recursively. Numbers arrive as `JSON.rawJSON` values holding their exact source text, so a
 * decimal such as `1.50` is never reformatted by a round trip through a float.
 */
function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortKeys);
  if (value === null || typeof value !== "object" || JSON.isRawJSON(value)) return value;
  const record = value as Record<string, unknown>;
  return Object.fromEntries(
    Object.keys(record)
      .sort()
      .map((key) => [key, sortKeys(record[key])]),
  );
}

function parseExact(json: string): unknown {
  return JSON.parse(json, (_key, value, context) =>
    typeof value === "number" ? JSON.rawJSON(context.source) : value,
  );
}

function render(value: unknown): string {
  return `${JSON.stringify(sortKeys(value), null, 2)}\n`;
}

/** Drops the one field that changes with nothing but the translator build; everything else stays as emitted. */
function deterministicElm(json: string): string {
  const elm = parseExact(json) as { library?: { annotation?: Record<string, unknown>[] } };
  for (const annotation of elm.library?.annotation ?? []) {
    if (annotation.type !== "CqlToElmInfo") continue;
    if (annotation.translatorVersion !== TRANSLATOR_VERSION) {
      throw new Error(`translator reports version ${annotation.translatorVersion}, pin is ${TRANSLATOR_VERSION}`);
    }
    delete annotation.translatorVersion;
  }
  return render(elm);
}

function oracleFiles(cqlPath: string): Map<string, string> {
  const dir = path.dirname(cqlPath);
  const stem = path.basename(cqlPath, ".cql");
  const find = (id: string, version: string | null, extension: string): string | null => {
    const bare = `${id}.${extension}`;
    for (const name of version == null ? [bare] : [`${id}-${version}.${extension}`, bare]) {
      const candidate = path.join(dir, name);
      if (fs.existsSync(candidate)) return fs.readFileSync(candidate, "utf8");
    }
    return null;
  };
  const hasModelInfos = fs.readdirSync(dir).some((name) => name.endsWith(".xml"));

  const result = translate(
    fs.readFileSync(cqlPath, "utf8"),
    (id, version) => find(id, version, "cql") ?? bundledLibrary(id, version),
    hasModelInfos ? (id, version) => find(id, version, "xml") : null,
  );
  const files = new Map<string, string>();
  if (result.kind === "crashed") {
    files.set(`${stem}.status.json`, render({ status: "crashed", crash: result.message, exceptions: [] }));
    return files;
  }
  const accepted = result.exceptions.every((exception) => exception.severity !== "Error");
  const exceptions = result.exceptions.map(({ annotation: { type: _type, ...fields } }) => fields);
  files.set(`${stem}.status.json`, render({ status: accepted ? "accepted" : "rejected", exceptions }));
  if (accepted) files.set(`${stem}.elm.json`, deterministicElm(result.json));
  return files;
}

function main(): void {
  checkInstalledPin();
  if (!fs.existsSync(CORPUS)) throw new Error(`no corpus at ${path.relative(ROOT, CORPUS)}`);
  const counts = { accepted: 0, rejected: 0, crashed: 0 };
  for (const dir of directories(CORPUS)) {
    const names = fs.readdirSync(dir).sort();
    const expected = new Map<string, string>();
    for (const name of names.filter((n) => n.endsWith(".cql"))) {
      for (const [file, content] of oracleFiles(path.join(dir, name))) expected.set(file, content);
    }
    for (const name of names) {
      if (OUTPUT_SUFFIXES.some((suffix) => name.endsWith(suffix)) && !expected.has(name)) {
        fs.rmSync(path.join(dir, name));
      }
    }
    for (const [file, content] of expected) {
      fs.writeFileSync(path.join(dir, file), content);
      if (file.endsWith(".status.json")) counts[JSON.parse(content).status as keyof typeof counts] += 1;
    }
  }
  const total = counts.accepted + counts.rejected + counts.crashed;
  process.stdout.write(
    `Regenerated ${total} Oracles with @cqframework/cql@${TRANSLATOR_VERSION} (signatureLevel=${PROFILE.signatureLevel}): ` +
      `${counts.accepted} accepted, ${counts.rejected} rejected, ${counts.crashed} crashed\n`,
  );
}

main();
