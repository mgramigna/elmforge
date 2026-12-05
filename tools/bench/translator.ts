/**
 * The Reference Translator's side of the performance baseline (#64, #97). `tools/bench/run.sh` runs it next to
 * Elmforge's divan benchmarks, on the same machine and over the same Libraries:
 *
 *   node tools/bench/translator.ts            # (a) to (f), printed as tables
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
 * - (d) A Library that only declares FHIR 4.0.1 and names one type, so nearly all of it is building the model.
 * - (e) Each measure in `tests/corpus/measures/`, translated in-process with its includes and its own model build.
 * - (f) A cold start per measure: a fresh `node` process that imports the translator, translates the measure, and
 *   writes its ELM JSON.
 *
 * (d) to (f) never share a built model between translations, as Elmforge's benches use a fresh cache for each.
 *
 * Every sample runs in a fresh `node` process: the translator keeps memory across translations, and repeated passes
 * over the whole corpus in one process exhaust the default heap. An in-process sample warms up first (on the first
 * `WARM_UP` Libraries for (a), on `BENCH_WARM_UPS` translations, 1 by default, for (b), (d), and (e)) and then times
 * one pass. The median of the samples is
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
const MEASURES = path.join(ROOT, "tests/corpus/measures");
const SAMPLES = 5;
const WARM_UP = 200;
const CHAIN_DEFINES = 1_000;
/** Translations before the timed one, in (b), (d), and (e). `tools/bench/compare.ts` sets it for every translator. */
const WARM_UPS = Number(process.env.BENCH_WARM_UPS ?? 1);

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

/** The same Library as Elmforge's `fhir_model_info_load` bench. */
const USING_FHIR = "library UsingFhir\nusing FHIR version '4.0.1'\nparameter P FHIR.Patient\n";

/** The Measure Corpus, by Library name. */
function measureLibraries(): Map<string, string> {
  return new Map(cqlFiles(MEASURES).map((file) => [path.basename(file, ".cql"), fs.readFileSync(file, "utf8")]));
}

/** The measures, as in Elmforge's benches: the Libraries that define an Initial Population. */
function measureNames(): string[] {
  const names = [...measureLibraries()]
    .filter(([, text]) => text.includes('define "Initial Population'))
    .map(([name]) => name);
  if (names.length === 0) throw new Error(`no measures under ${MEASURES}`);
  return names;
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
  const conformance = () => cqlFiles(CONFORMANCE).map((file) => fs.readFileSync(file, "utf8"));
  /** Translates with no model shared: a caller's own Model Info source, even an empty one, builds every model. */
  const translateFresh = (text: string, libraries = new Map<string, string>()): string => {
    const result = translate(text, (id) => libraries.get(id) ?? null, () => null);
    if (result.kind !== "translated" || result.exceptions.some((exception) => exception.severity === "Error")) {
      throw new Error("the Library must translate without errors");
    }
    return result.json;
  };
  let ms: number;
  if (mode === "--corpus") {
    const texts = conformance();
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
    for (let i = 0; i < WARM_UPS; i++) once();
    const start = performance.now();
    once();
    ms = performance.now() - start;
  } else if (mode === "--model" || mode === "--measure") {
    // --measure <name>
    const libraries = mode === "--measure" ? measureLibraries() : new Map<string, string>();
    const text = mode === "--measure" ? libraries.get(args[0]) : USING_FHIR;
    if (text === undefined) throw new Error(`no measure ${args[0]}`);
    for (let i = 0; i < WARM_UPS; i++) translateFresh(text, libraries);
    const start = performance.now();
    translateFresh(text, libraries);
    ms = performance.now() - start;
  } else if (mode === "--measure-cold") {
    // --measure-cold <name> <out-dir>: timed by the parent, from spawn to exit.
    const [name, outDir] = args;
    const libraries = measureLibraries();
    const text = libraries.get(name);
    if (text === undefined) throw new Error(`no measure ${name}`);
    fs.writeFileSync(path.join(outDir, `${name}.json`), translateFresh(text, libraries));
    ms = 0;
  } else {
    // --cold <out-dir>: timed by the parent, from spawn to exit.
    const outDir = args[0];
    for (const [i, text] of conformance().entries()) {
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
  const model: number[] = [];
  const measures = measureNames().map((name) => ({ name, inProcess: [] as number[], cold: [] as number[] }));
  const measureTotals: number[] = [];
  const measureColdTotals: number[] = [];
  for (let sample = 0; sample < SAMPLES; sample++) {
    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "elmforge-bench-"));
    try {
      const run = spawnChild(["--cold", outDir]);
      cold.push(run.wallMs);
      imports.push(run.importMs);
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true });
    }
    let total = 0;
    let coldTotal = 0;
    const measureOut = fs.mkdtempSync(path.join(os.tmpdir(), "elmforge-bench-"));
    try {
      for (const measure of measures) {
        const run = spawnChild(["--measure", measure.name]);
        const coldRun = spawnChild(["--measure-cold", measure.name, measureOut]);
        measure.inProcess.push(run.ms);
        measure.cold.push(coldRun.wallMs);
        total += run.ms;
        coldTotal += coldRun.wallMs;
      }
    } finally {
      fs.rmSync(measureOut, { recursive: true, force: true });
    }
    measureTotals.push(total);
    measureColdTotals.push(coldTotal);
    model.push(spawnChild(["--model"]).ms);
    corpus.push(spawnChild(["--corpus"]).ms);
    chain.push(spawnChild(["--chain"]).ms);
  }

  const ms = (value: number) => `${value.toFixed(value < 10 ? 2 : 0)} ms`;
  const rows = [
    ["(a) Conformance corpus", `${libraries} Libraries`, ms(median(corpus)), ms(median(corpus) / libraries)],
    ["(b) Define chain", `${CHAIN_DEFINES} defines`, ms(median(chain)), ms(median(chain) / CHAIN_DEFINES)],
    ["(c) Cold start", `${libraries} Libraries`, ms(median(cold)), ms(median(cold) / libraries)],
    ["(d) FHIR Model Info", "1 model", ms(median(model)), ms(median(model))],
    ["(e) Measures", `${measures.length} measures`, ms(median(measureTotals)), ms(median(measureTotals) / measures.length)],
    [
      "(f) Measure cold starts",
      `${measures.length} measures`,
      ms(median(measureColdTotals)),
      ms(median(measureColdTotals) / measures.length),
    ],
  ];
  console.log(`Reference Translator (@cqframework/cql@${TRANSLATOR_VERSION} via tools/oracle), node ${process.version}`);
  console.log(`median of ${SAMPLES} samples, each in a fresh process\n`);
  console.log("| Workload | Size | Median | Per item |");
  console.log("| --- | --- | --- | --- |");
  for (const row of rows) console.log(`| ${row.join(" | ")} |`);
  console.log("\n| Measure | (e) In-process | (f) Cold start |");
  console.log("| --- | --- | --- |");
  for (const { name, inProcess, cold: starts } of measures) {
    console.log(`| ${name} | ${ms(median(inProcess))} | ${ms(median(starts))} |`);
  }
  console.log(`\nCold-start import of the translator: median ${ms(median(imports))}`);
}

if (["--corpus", "--chain", "--cold", "--model", "--measure", "--measure-cold"].includes(process.argv[2])) {
  await child(process.argv[2], process.argv.slice(3));
} else {
  await main();
}
