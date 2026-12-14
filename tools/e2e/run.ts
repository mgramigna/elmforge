/**
 * Runs Elmforge's ELM on the translator's own engine, against the relative bar (ADR 0006).
 *
 *   node tools/e2e/run.ts             # build the CLI, compile, run, and compare
 *   node tools/e2e/run.ts --verbose   # also list engine gaps and Elmforge-only passes
 *   node tools/e2e/run.ts --cql-2     # separately report execution of cases introduced in 2.0
 *   node tools/e2e/run.ts --cli target/debug/elmforge Abs   # an existing binary; only cases whose name has "Abs"
 *
 * It needs Node 24 and Cargo. It installs the pinned translator (`npm ci --prefix tools/oracle`) when it is missing
 * and fetches the pinned Conformance Suite on first use.
 *
 * The default cases are the Conformance Suite cases marked `pass` in `tests/ratchet.txt`. The CLI compiles all of them
 * in one run. Each case then runs twice on `@cqframework/cql`'s engine: once with the translator's committed
 * Oracle and once with Elmforge's ELM. A run passes when
 *
 *   - the test is `invalid`, and its Library was rejected or its evaluation raised an error; or
 *   - its define equals the suite's `<output>`: `Equal` is true, or `Equal` is null and `Equivalent` is true.
 *
 * The output is a CQL expression. The translator compiles it into a Library of its own, and a hand-built `Check`
 * Library compares the two on the engine, so values are compared by CQL's rules, not JavaScript's. Tests without
 * an `<output>` are skipped. A test that fails with the translator's ELM is an engine gap, not Elmforge's. The run
 * fails when any test passes with the translator's ELM but not with Elmforge's.
 */
import { execFileSync, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { loadSuite, type Test } from "../conformance/suite.ts";
import type { Elm } from "../oracle/engine.ts";
import { checkInstalledPin, TRANSLATOR_VERSION } from "../oracle/pin.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const CORPUS = path.join(ROOT, "tests/corpus");
const SYSTEM = "urn:hl7-org:elm-types:r1";
const EXPECTED_LIBRARY = "ExpectedOutput";

/** Installs the pinned translator when it is missing or at another version. */
function ensureInstalled(): void {
  try {
    checkInstalledPin();
  } catch {
    execFileSync("npm", ["ci", "--prefix", path.join(ROOT, "tools/oracle"), "--no-audit", "--no-fund"], {
      stdio: ["ignore", "inherit", "inherit"],
    });
    checkInstalledPin();
  }
}

ensureInstalled();
// Loaded only once the translator is installed.
const { display, evaluate, truth } = await import("../oracle/engine.ts");
const { translate } = await import("../oracle/translate.ts");

interface Case {
  /** The ratchet name, `conformance/<File>/<Test>`. */
  name: string;
  dir: string;
  test: Test;
}

type Run = { pass: boolean; detail: string };

function parseArgs(argv: string[]) {
  const args = { verbose: false, cql2: false, cli: null as string | null, filters: [] as string[] };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--verbose") args.verbose = true;
    else if (argv[i] === "--cql-2") args.cql2 = true;
    else if (argv[i] === "--cli") args.cli = path.resolve(argv[++i] ?? "");
    else args.filters.push(argv[i]);
  }
  return args;
}

/** Builds the CLI in release mode and returns its path, as Cargo reports it. */
function buildCli(): string {
  const out = execFileSync(
    "cargo",
    ["build", "--release", "--locked", "-p", "elmforge-cli", "--message-format=json-render-diagnostics"],
    { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], maxBuffer: 64 * 1024 * 1024 },
  );
  for (const line of out.split("\n").reverse()) {
    if (!line.startsWith("{")) continue;
    const message = JSON.parse(line);
    if (message.reason === "compiler-artifact" && message.executable) return message.executable;
  }
  throw new Error("cargo build did not report the elmforge executable");
}

function passingCases(filters: string[]): Case[] {
  const suite = new Map(loadSuite().map((test) => [test.name, test]));
  const cases: Case[] = [];
  for (const line of fs.readFileSync(path.join(ROOT, "tests/ratchet.txt"), "utf8").split("\n")) {
    const [expectation, name] = line.trim().split(/\s+/);
    if (expectation !== "pass" || !name?.startsWith("conformance/")) continue;
    if (filters.length > 0 && !filters.some((filter) => name.includes(filter))) continue;
    const testName = path.basename(name);
    const test = suite.get(testName);
    if (!test) throw new Error(`${name} is in the ratchet but not in the pinned Conformance Suite`);
    cases.push({ name, dir: path.join(CORPUS, name), test });
  }
  return cases;
}

/** Compiles every case with one CLI run. A Library that fails writes no file; that is data, not a tool failure. */
function compileWithElmforge(cli: string, cases: Case[], version = "1.5"): Map<string, Elm> {
  if (!cases.length) return new Map();
  const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "elmforge-e2e-"));
  try {
    const files = cases.map((c) => path.join(c.dir, `${c.test.name}.cql`));
    const result = spawnSync(cli, ["compile", "--language-version", version, "--out-dir", outDir, "--diagnostics", "json", ...files], {
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
    });
    if (result.error) throw result.error;
    // Exit 1 means some Library had errors; anything else is the CLI failing.
    if (result.status !== 0 && result.status !== 1) {
      throw new Error(`elmforge compile exited with ${result.status}:\n${result.stderr}`);
    }
    const elm = new Map<string, Elm>();
    for (const name of fs.readdirSync(outDir).filter((n) => n.endsWith(".json"))) {
      const library = parseElm(fs.readFileSync(path.join(outDir, name), "utf8"));
      elm.set(library.library.identifier.id, library);
    }
    return elm;
  } finally {
    fs.rmSync(outDir, { recursive: true, force: true });
  }
}

// The engine receives re-serialized JSON. Preserve numeric tokens such as Quantity.value = 1.0.
function parseElm(text: string): Elm {
  return JSON.parse(text, (_key, value, context) =>
    typeof value === "number" ? JSON.rawJSON(context.source) : value,
  ) as Elm;
}

function readOracle(c: Case): Elm | null {
  const file = path.join(c.dir, `${c.test.name}.elm.json`);
  return fs.existsSync(file) ? parseElm(fs.readFileSync(file, "utf8")) : null;
}

/** The suite's `<output>`, compiled by the translator as the one define of its own Library. */
function compileExpected(output: string): Elm | string {
  const cql = `library ${EXPECTED_LIBRARY}\n\ndefine "Expected":\n  ${output.replace(/\n/g, "\n  ")}\n`;
  const result = translate(cql, () => null);
  if (result.kind === "crashed") return `the translator crashed on the expected output: ${result.message}`;
  const errors = result.exceptions.filter((e) => e.severity === "Error");
  if (errors.length > 0) {
    return `the expected output does not compile: ${errors.map((e) => e.annotation.message).join("; ")}`;
  }
  return parseElm(result.json);
}

/** Compares `Actual."<define>"` with `Expected."Expected"`, both ways, in ELM the engine runs directly. */
function checkLibrary(actual: string, define: string): Elm {
  const ref = (libraryName: string, name: string) => ({ type: "ExpressionRef", libraryName, name });
  const operands = [ref("Actual", define), ref("Expected", "Expected")];
  const statement = (name: string) => ({
    name,
    context: "Unfiltered",
    accessLevel: "Public",
    resultTypeName: `{${SYSTEM}}Boolean`,
    expression: { type: name, operand: operands },
  });
  return {
    library: {
      identifier: { id: "Check" },
      schemaIdentifier: { id: "urn:hl7-org:elm", version: "r1" },
      usings: { def: [{ localIdentifier: "System", uri: SYSTEM }] },
      includes: {
        def: [
          { localIdentifier: "Actual", path: actual },
          { localIdentifier: "Expected", path: EXPECTED_LIBRARY },
        ],
      },
      statements: { def: [statement("Equal"), statement("Equivalent")] },
    },
  };
}

function run(c: Case, elm: Elm | null, expected: Elm | string | null): Run {
  const id = c.test.name;
  const define = `${c.test.group}.${c.test.name}`;
  if (c.test.invalid !== null) {
    if (elm === null) return { pass: true, detail: "rejected at compile time" };
    const evaluation = evaluate(new Map([[id, elm]]), id);
    if (evaluation.kind === "error") return { pass: true, detail: `raised an error: ${evaluation.message}` };
    if (evaluation.kind === "unloadable") return { pass: false, detail: `the engine could not load ${evaluation.library}` };
    return { pass: false, detail: `expected an error, got ${display(evaluation.values.get(define))}` };
  }
  if (elm === null) return { pass: false, detail: "rejected at compile time" };
  if (typeof expected === "string" || expected === null) return { pass: false, detail: expected ?? "no output" };

  const libraries = new Map([
    [id, elm],
    [EXPECTED_LIBRARY, expected],
    ["Check", checkLibrary(id, define)],
  ]);
  const check = evaluate(libraries, "Check");
  if (check.kind === "unloadable") return { pass: false, detail: `the engine could not load ${check.library}` };
  if (check.kind === "error") return { pass: false, detail: `raised an error: ${check.message}` };
  const equal = truth(check.values.get("Equal"));
  const equivalent = truth(check.values.get("Equivalent"));
  if (equal === true || (equal === null && equivalent === true)) return { pass: true, detail: "matches" };
  const actual = evaluate(new Map([[id, elm]]), id);
  const got = actual.kind === "values" ? display(actual.values.get(define)) : "?";
  return { pass: false, detail: `got ${got}, expected ${c.test.output}` };
}

/** The pinned translator has no 2.0 mode. Report execution against suite outputs separately
 * from both the 1.5 relative bar and the Rust tests of 2.0 ELM structure. */
function reportCql2(cli: string, filters: string[]): void {
  const cases: Case[] = [];
  for (const test of loadSuite()) {
    if (!test.versions.some((v) => compareToTwo(v) === 0)) continue;
    if (test.versions.some((v) => compareToTwo(v) > 0) || test.versionsTo.some((v) => compareToTwo(v) < 0)) continue;
    const name = `conformance/${test.file}/${test.name}`;
    if (filters.length && !filters.some((filter) => name.includes(filter))) continue;
    cases.push({ name, dir: path.join(CORPUS, name), test });
  }
  const compiled = compileWithElmforge(cli, cases, "2.0");
  let passed = 0;
  let attempted = 0;
  for (const c of cases) {
    const elm = compiled.get(c.test.name);
    if (!elm || (c.test.invalid === null && c.test.output === null)) continue;
    const expected = c.test.invalid === null && c.test.output !== null ? compileExpected(c.test.output) : null;
    const result = run(c, elm, expected);
    attempted++;
    if (result.pass) passed++;
    else process.stdout.write(`  ${c.test.name}: ${result.detail}\n`);
  }
  process.stdout.write(
    `CQL 2.0 on @cqframework/cql@${TRANSLATOR_VERSION}'s engine: ${compiled.size}/${cases.length} compiled, ` +
      `${passed}/${attempted} matched suite outputs.\n`,
  );
}

/** Compare a dotted version tag to 2.0.0 with implicit trailing zeros. */
function compareToTwo(tag: string): number {
  if (!/^\d+(\.\d+)*$/.test(tag)) throw new Error(`invalid version tag ${tag}`);
  const [major, ...rest] = tag.split(".").map(Number);
  return major - 2 || (rest.some((part) => part !== 0) ? 1 : 0);
}

function main(): void {
  const args = parseArgs(process.argv.slice(2));
  if (args.cql2) return reportCql2(args.cli ?? buildCli(), args.filters);
  const all = passingCases(args.filters);
  const cases = all.filter((c) => c.test.invalid !== null || c.test.output !== null);
  const cli = args.cli ?? buildCli();
  const elmforge = compileWithElmforge(cli, cases);

  const regressions: string[] = [];
  const gaps: string[] = [];
  const elmforgeOnly: string[] = [];
  let both = 0;
  for (const c of cases) {
    const expected = c.test.invalid === null && c.test.output !== null ? compileExpected(c.test.output) : null;
    const translator = run(c, readOracle(c), expected);
    const ours = run(c, elmforge.get(c.test.name) ?? null, expected);
    if (translator.pass && ours.pass) both += 1;
    else if (translator.pass) regressions.push(`${c.name}: ${ours.detail}`);
    else if (ours.pass) elmforgeOnly.push(`${c.name}: translator ${translator.detail}`);
    else gaps.push(`${c.name}: ${translator.detail}`);
  }

  const out = process.stdout;
  out.write(
    `End-to-end on @cqframework/cql@${TRANSLATOR_VERSION}'s engine: ${cases.length} cases ` +
      `(${all.length - cases.length} without an output skipped)\n` +
      `  ${both} pass with both ELMs\n` +
      `  ${gaps.length} fail with the translator's ELM (engine gaps)\n` +
      `  ${elmforgeOnly.length} pass only with Elmforge's ELM\n` +
      `  ${regressions.length} pass only with the translator's ELM\n`,
  );
  if (args.verbose) {
    for (const [title, lines] of [
      ["Engine gaps", gaps],
      ["Elmforge-only passes", elmforgeOnly],
    ] as const) {
      if (lines.length > 0) out.write(`\n${title}:\n${lines.map((l) => `  ${l}\n`).join("")}`);
    }
  }
  if (regressions.length > 0) {
    out.write(`\nThese pass with the translator's ELM but not with Elmforge's:\n`);
    out.write(regressions.map((l) => `  ${l}\n`).join(""));
    process.exitCode = 1;
  }
}

main();
