/**
 * The Reference Translator's side of the M1 performance baseline (#64). `tools/bench/run.sh` runs it next to
 * Elmforge's divan benchmarks, on the same machine and over the same Libraries:
 *
 *   node tools/bench/translator.ts            # (a), (b), and (c), printed as a table
 *
 * It installs the pinned translator (`npm ci --prefix tools/oracle`) when it is missing.
 *
 * Each translation goes through the Oracle tool's `translate`, with the pinned profile and a fresh `LibraryManager`
 * per Library, exactly as the Oracles are made.
 *
 * - (a) Every Conformance Suite Library under `tests/corpus/conformance/`, translated one at a time in-process.
 * - (b) One Library of 1,000 defines, each referring to the one before (the text Elmforge's `define_chain` builds).
 * - (c) A cold start: a fresh `node` process that imports the translator, translates every Conformance Library, and
 *   writes its ELM JSON. The child reports its own import time.
 *
 * Every sample runs in a fresh `node` process: the translator keeps memory across translations, and repeated passes
 * over the whole corpus in one process exhaust the default heap. An in-process sample warms up first (on the first
 * `WARM_UP` Libraries for (a), on one translation for (b)) and then times one pass. The median of the samples is
 * reported. Dev-only, like the Oracle tool: never part of `cargo build`.
 */
import { execFileSync, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { performance } from "node:perf_hooks";
import { checkInstalledPin, TRANSLATOR_VERSION } from "../oracle/pin.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const CONFORMANCE = path.join(ROOT, "tests/corpus/conformance");
const SAMPLES = 5;
const WARM_UP = 200;
const CHAIN_DEFINES = 1_000;

/** Every `.cql` file under `dir`, sorted by path. */
function cqlFiles(dir: string): string[] {
  return fs
    .readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(".cql"))
    .map((entry) => path.join(entry.parentPath, entry.name))
    .sort();
}

/** The same Library as Elmforge's `define_chain` bench. */
function defineChain(defines: number): string {
  let text = "library DefineChain version '1.0.0'\n\ndefine D0: 1\n";
  for (let n = 1; n < defines; n++) text += `define D${n}: D${n - 1} + 1\n`;
  return text;
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** Imports the translator, timing it. */
async function importTranslator() {
  const start = performance.now();
  const { translate } = await import("../oracle/translate.ts");
  return { translate, importMs: performance.now() - start };
}

/** The child processes. Each prints one JSON object on stdout. */
async function child(mode: string, args: string[]): Promise<void> {
  const { translate, importMs } = await importTranslator();
  const files = cqlFiles(CONFORMANCE);
  const texts = files.map((file) => fs.readFileSync(file, "utf8"));
  let ms: number;
  if (mode === "--corpus") {
    for (const text of texts.slice(0, WARM_UP)) translate(text, () => null);
    const start = performance.now();
    for (const text of texts) translate(text, () => null);
    ms = performance.now() - start;
  } else if (mode === "--chain") {
    const text = defineChain(CHAIN_DEFINES);
    const once = () => {
      const result = translate(text, () => null);
      if (result.kind !== "translated" || result.exceptions.length > 0) {
        throw new Error("the define chain must translate without errors");
      }
    };
    once();
    const start = performance.now();
    once();
    ms = performance.now() - start;
  } else {
    // --cold <out-dir>: timed by the parent, from spawn to exit.
    const outDir = args[0];
    for (const [i, text] of texts.entries()) {
      const result = translate(text, () => null);
      if (result.kind === "translated") fs.writeFileSync(path.join(outDir, `${i}.json`), result.json);
    }
    ms = 0;
  }
  process.stdout.write(`${JSON.stringify({ ms, importMs })}\n`);
}

/** Runs one child; returns its report and its wall time from spawn to exit. */
function spawnChild(args: string[]): { ms: number; importMs: number; wallMs: number } {
  const start = performance.now();
  const result = spawnSync(process.execPath, [import.meta.filename, ...args], {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  });
  const wallMs = performance.now() - start;
  if (result.status !== 0) throw new Error(`the ${args[0]} child exited with ${result.status ?? result.signal}`);
  return { ...JSON.parse(result.stdout.trim().split("\n").at(-1) ?? "{}"), wallMs };
}

/** Installs the pinned translator when it is missing or at another version, as `tools/e2e/run.ts` does. */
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

async function main(): Promise<void> {
  ensureInstalled();
  const libraries = cqlFiles(CONFORMANCE).length;
  if (libraries === 0) throw new Error(`no Conformance Suite Libraries under ${CONFORMANCE}`);

  const corpus: number[] = [];
  const chain: number[] = [];
  const cold: number[] = [];
  const imports: number[] = [];
  for (let sample = 0; sample < SAMPLES; sample++) {
    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "elmforge-bench-"));
    try {
      const run = spawnChild(["--cold", outDir]);
      cold.push(run.wallMs);
      imports.push(run.importMs);
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true });
    }
    corpus.push(spawnChild(["--corpus"]).ms);
    chain.push(spawnChild(["--chain"]).ms);
  }

  const ms = (value: number) => `${value.toFixed(value < 10 ? 2 : 0)} ms`;
  const rows = [
    ["(a) Conformance corpus", `${libraries} Libraries`, ms(median(corpus)), ms(median(corpus) / libraries)],
    ["(b) Define chain", `${CHAIN_DEFINES} defines`, ms(median(chain)), ms(median(chain) / CHAIN_DEFINES)],
    ["(c) Cold start", `${libraries} Libraries`, ms(median(cold)), ms(median(cold) / libraries)],
  ];
  console.log(`Reference Translator (@cqframework/cql@${TRANSLATOR_VERSION} via tools/oracle), node ${process.version}`);
  console.log(`median of ${SAMPLES} samples, each in a fresh process\n`);
  console.log("| Workload | Size | Median | Per item |");
  console.log("| --- | --- | --- | --- |");
  for (const row of rows) console.log(`| ${row.join(" | ")} |`);
  console.log(`\nCold-start import of the translator: median ${ms(median(imports))}`);
}

if (["--corpus", "--chain", "--cold"].includes(process.argv[2])) {
  await child(process.argv[2], process.argv.slice(3));
} else {
  await main();
}
