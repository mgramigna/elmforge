/**
 * Every CQL-to-ELM translator Elmforge is compared with, over the same workloads as Elmforge's benches, on this
 * machine. `tools/bench/run.sh` runs it after Elmforge's own benches; see tools/bench/README.md for setup.
 *
 *   node tools/bench/compare.ts [--only js,jvm,dotnet,dart] [--measures A,B] [--samples 5] [--warm-ups 5]
 *
 * `--measures` limits (e) and (f) to the named measures, for a quick check; leave it out for numbers to publish.
 *
 * | Key      | Translator                                    | Harness                       | Needs           |
 * | -------- | --------------------------------------------- | ----------------------------- | --------------- |
 * | `js`     | Reference Translator, JS build (`@cqframework/cql`) | `translator.ts`         | Node 24         |
 * | `jvm`    | Reference Translator, JVM build (`org.cqframework:cql-to-elm-jvm`) | `jvm/`   | JDK 17+, Maven  |
 * | `dotnet` | Firely CQL SDK (`Hl7.Cql.CqlToElm`)           | `dotnet/`                     | .NET 10 SDK     |
 * | `dart`   | fhir-fli `cql` (Dart)                         | `dart/`                       | Dart 3.9+       |
 *
 * Every harness takes the same child modes (see jvm/src/main/java/Bench.java) and is run from the repository root,
 * one fresh process per measurement:
 *
 *   (a) every Conformance Suite Library, translated one at a time in-process
 *   (b) one Library of 1,000 defines, each referring to the one before
 *   (c) a cold start: one fresh process translating the whole Conformance corpus and writing its ELM
 *   (d) a Library that only declares FHIR 4.0.1, so nearly all of it is loading the model
 *   (e) each measure in tests/corpus/measures/, in-process, with its includes and its own FHIR model load
 *   (f) a cold start per measure: one fresh process translating the measure and writing its ELM
 *
 * In-process timings, (a), (b), (d), and (e), follow warm-up translations in the same process, so JIT-compiled
 * runtimes are measured warm, as Elmforge's divan benches are. Cold starts, (c) and (f), are wall time from spawn to
 * exit. A translator that crashes or reports an error on a workload is shown as failing it rather than timed. The
 * measurements of all translators are interleaved within each sample, so drift on the machine affects them alike.
 * Dev-only, like the Oracle tool: never part of `cargo build`.
 */
import { execFileSync, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { performance } from "node:perf_hooks";
import { checkInstalledPin, TRANSLATOR_VERSION } from "../oracle/pin.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const BENCH = path.join(ROOT, "tools/bench");
const CONFORMANCE = path.join(ROOT, "tests/corpus/conformance");
const MEASURES = path.join(ROOT, "tests/corpus/measures");
const CHILD_TIMEOUT_MS = 15 * 60_000;

type Runner = {
  key: string;
  /** The translator and its version, for the report. */
  label: string;
  /** Why it cannot run here, or `null` when it can. */
  missing: () => string | null;
  /** The runtime's version line, for the report. */
  runtime: () => string;
  /** Builds the harness. Runs once, before any measurement. */
  build: () => void;
  /** The command that runs one child. */
  command: (args: string[]) => [string, string[]];
};

/** The first line `command args` prints on stdout or stderr, or `null` when it cannot run. */
function versionLine(command: string, args: string[]): string | null {
  const result = spawnSync(command, args, { encoding: "utf8" });
  if (result.error || result.status !== 0) return null;
  return `${result.stdout}${result.stderr}`.trim().split("\n")[0] ?? null;
}

/** Runs a build step. Its output goes to stderr, so that stdout holds only the report. */
function run(command: string, args: string[], cwd = ROOT): void {
  execFileSync(command, args, { cwd, stdio: ["ignore", 2, 2] });
}

/** A version pinned in a harness's build file, checked so the report cannot name the wrong one. */
function pinned(file: string, pattern: RegExp): string {
  const match = fs.readFileSync(path.join(BENCH, file), "utf8").match(pattern);
  if (!match) throw new Error(`no pinned version in tools/bench/${file}`);
  return match[1];
}

const RUNNERS: Runner[] = [
  {
    key: "js",
    label: `Reference Translator ${TRANSLATOR_VERSION}, JS build`,
    missing: () => null,
    runtime: () => `Node ${process.version}`,
    build: () => {
      try {
        checkInstalledPin();
      } catch {
        run("npm", ["ci", "--prefix", path.join(ROOT, "tools/oracle"), "--no-audit", "--no-fund"]);
        checkInstalledPin();
      }
    },
    command: (args) => [process.execPath, [path.join(BENCH, "translator.ts"), ...args]],
  },
  {
    key: "jvm",
    label: `Reference Translator ${pinned("jvm/pom.xml", /<translator\.version>([^<]+)</)}, JVM build`,
    missing: () =>
      versionLine("java", ["-version"]) == null
        ? "needs a JDK (17 or later) on PATH"
        : versionLine("mvn", ["-v"]) == null
          ? "needs Maven on PATH"
          : null,
    runtime: () => versionLine("java", ["-version"]) ?? "",
    build: () => {
      const version = pinned("jvm/pom.xml", /<translator\.version>([^<]+)</);
      if (version !== TRANSLATOR_VERSION) {
        throw new Error(`tools/bench/jvm/pom.xml pins ${version}, tools/oracle/pin.ts ${TRANSLATOR_VERSION}`);
      }
      run("mvn", ["-q", "-f", path.join(BENCH, "jvm/pom.xml"), "package"]);
    },
    command: (args) => [
      "java",
      [
        "-cp",
        [path.join(BENCH, "jvm/target/translator-jvm-bench-0.jar"), path.join(BENCH, "jvm/target/lib/*")].join(
          path.delimiter,
        ),
        "Bench",
        ...args,
      ],
    ],
  },
  {
    key: "dotnet",
    label: `Firely Hl7.Cql.CqlToElm ${pinned("dotnet/Bench.csproj", /Include="Hl7\.Cql\.CqlToElm" Version="([^"]+)"/)}`,
    missing: () => (versionLine("dotnet", ["--version"]) == null ? "needs the .NET 10 SDK on PATH" : null),
    runtime: () => `.NET SDK ${versionLine("dotnet", ["--version"]) ?? ""}`,
    build: () =>
      run("dotnet", ["build", path.join(BENCH, "dotnet"), "-c", "Release", "-o", path.join(BENCH, "dotnet/out"), "-v", "q"]),
    command: (args) => ["dotnet", [path.join(BENCH, "dotnet/out/Bench.dll"), ...args]],
  },
  {
    key: "dart",
    label: `fhir-fli cql ${pinned("dart/pubspec.yaml", /^\s+cql: (\S+)$/m)} (Dart)`,
    missing: () => (versionLine("dart", ["--version"]) == null ? "needs the Dart SDK on PATH" : null),
    runtime: () => versionLine("dart", ["--version"]) ?? "",
    build: () => {
      run("dart", ["pub", "get"], path.join(BENCH, "dart"));
      fs.mkdirSync(path.join(BENCH, "dart/build"), { recursive: true });
      run("dart", ["compile", "exe", "bin/bench.dart", "-o", "build/bench"], path.join(BENCH, "dart"));
    },
    command: (args) => [path.join(BENCH, "dart/build/bench"), args],
  },
];

/** Every `.cql` file under `dir`, sorted by path. */
function cqlFiles(dir: string): string[] {
  return fs
    .readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith(".cql"))
    .map((entry) => path.join(entry.parentPath, entry.name))
    .sort();
}

/** The measures, as in Elmforge's benches: the Libraries that define an Initial Population. */
function measureNames(): string[] {
  return cqlFiles(MEASURES)
    .filter((file) => fs.readFileSync(file, "utf8").includes('define "Initial Population'))
    .map((file) => path.basename(file, ".cql"));
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** One child's measurement: its own timing, or the wall time from spawn to exit; `null` when it failed. */
function measure(runner: Runner, args: string[], warmUps: number): { ms: number; wallMs: number } | null {
  const [command, argv] = runner.command(args);
  const start = performance.now();
  const result = spawnSync(command, argv, {
    cwd: ROOT,
    encoding: "utf8",
    env: { ...process.env, BENCH_WARM_UPS: String(warmUps) },
    stdio: ["ignore", "pipe", "ignore"],
    timeout: CHILD_TIMEOUT_MS,
    maxBuffer: 64 * 1024 * 1024,
  });
  const wallMs = performance.now() - start;
  if (result.status !== 0) return null;
  const last = result.stdout.trim().split("\n").at(-1) ?? "";
  let report: { ms?: number; failed?: boolean };
  try {
    report = JSON.parse(last);
  } catch {
    return null;
  }
  return report.failed || typeof report.ms !== "number" ? null : { ms: report.ms, wallMs };
}

/** A workload's samples for one translator; any failed sample fails the workload. */
class Samples {
  values: number[] = [];
  failed = false;
  add(value: number | null): void {
    if (value == null) this.failed = true;
    else this.values.push(value);
  }
  get median(): number | null {
    return this.failed || this.values.length === 0 ? null : median(this.values);
  }
}

function parseArgs(argv: string[]): {
  only: string[] | null;
  measures: string[] | null;
  samples: number;
  warmUps: number;
} {
  let only: string[] | null = null;
  let measures: string[] | null = null;
  let samples = 5;
  let warmUps = 5;
  for (let i = 0; i < argv.length; i++) {
    const value = argv[i + 1];
    if (argv[i] === "--only" && value) only = value.split(",");
    else if (argv[i] === "--measures" && value) measures = value.split(",");
    else if (argv[i] === "--samples" && value) samples = Number(value);
    else if (argv[i] === "--warm-ups" && value) warmUps = Number(value);
    else {
      throw new Error(
        "usage: node tools/bench/compare.ts [--only js,jvm,dotnet,dart] [--measures A,B] [--samples N] [--warm-ups N]",
      );
    }
    i++;
  }
  const keys = RUNNERS.map((runner) => runner.key);
  const unknown = only?.filter((key) => !keys.includes(key)) ?? [];
  if (unknown.length > 0) throw new Error(`unknown translator ${unknown.join(", ")}: expected ${keys.join(", ")}`);
  if (!(samples >= 1) || !(warmUps >= 0)) throw new Error("--samples must be at least 1 and --warm-ups at least 0");
  return { only, measures, samples, warmUps };
}

function main(): void {
  const { only, measures, samples, warmUps } = parseArgs(process.argv.slice(2));
  const libraries = cqlFiles(CONFORMANCE).length;
  const all = measureNames();
  const unknownMeasures = measures?.filter((name) => !all.includes(name)) ?? [];
  if (unknownMeasures.length > 0) throw new Error(`no measure ${unknownMeasures.join(", ")} in ${MEASURES}`);
  const names = measures ?? all;
  if (libraries === 0 || names.length === 0) throw new Error("the Conformance and Measure corpora must not be empty");

  const runners: Runner[] = [];
  for (const runner of RUNNERS.filter((r) => only == null || only.includes(r.key))) {
    const missing = runner.missing();
    if (missing != null) {
      console.error(`skipping ${runner.key} (${runner.label}): ${missing}`);
      continue;
    }
    console.error(`building ${runner.key}…`);
    runner.build();
    runners.push(runner);
  }
  if (runners.length === 0) throw new Error("no translator can run here; see tools/bench/README.md");

  const workloads = ["a", "b", "c", "d"] as const;
  const results = new Map(
    runners.map((runner) => [
      runner.key,
      {
        ...Object.fromEntries(workloads.map((w) => [w, new Samples()])),
        e: new Map(names.map((name) => [name, new Samples()])),
        f: new Map(names.map((name) => [name, new Samples()])),
      } as Record<(typeof workloads)[number], Samples> & { e: Map<string, Samples>; f: Map<string, Samples> },
    ]),
  );

  for (let sample = 0; sample < samples; sample++) {
    for (const runner of runners) {
      console.error(`sample ${sample + 1}/${samples}: ${runner.key}`);
      const result = results.get(runner.key)!;
      const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "elmforge-compare-"));
      try {
        result.a.add(measure(runner, ["--corpus"], warmUps)?.ms ?? null);
        result.b.add(measure(runner, ["--chain"], warmUps)?.ms ?? null);
        result.c.add(measure(runner, ["--cold", outDir], warmUps)?.wallMs ?? null);
        result.d.add(measure(runner, ["--model"], warmUps)?.ms ?? null);
        for (const name of names) {
          result.e.get(name)!.add(measure(runner, ["--measure", name], warmUps)?.ms ?? null);
          result.f.get(name)!.add(measure(runner, ["--measure-cold", name, outDir], warmUps)?.wallMs ?? null);
        }
      } finally {
        fs.rmSync(outDir, { recursive: true, force: true });
      }
    }
  }

  const ms = (value: number | null) =>
    value == null ? "fails" : `${value.toLocaleString("en-US", { maximumFractionDigits: value < 10 ? 2 : 0 })} ms`;
  /** The mean over the measures a translator compiled, with how many it compiled. */
  const perMeasure = (byMeasure: Map<string, Samples>) => {
    const medians = [...byMeasure.values()].map((s) => s.median).filter((m): m is number => m != null);
    return medians.length === 0 ? null : medians.reduce((sum, m) => sum + m, 0) / medians.length;
  };
  const compiled = (key: string) =>
    [...results.get(key)!.e.entries()].filter(([name, s]) => s.median != null && results.get(key)!.f.get(name)!.median != null)
      .length;

  console.log("## Other translators\n");
  for (const runner of runners) console.log(`- \`${runner.key}\`: ${runner.label}, on ${runner.runtime()}`);
  console.log(
    `\nMedians of ${plural(samples, "sample")}, each in a fresh process. In-process timings follow ` +
      `${plural(warmUps, "warm-up translation")} in the same process. (e) and (f) are the mean over the measures ` +
      "each translator compiled.\n",
  );
  const header = `| Workload | Size | ${runners.map((r) => `\`${r.key}\``).join(" | ")} |`;
  console.log(header);
  console.log(`| --- | --- | ${runners.map(() => "---").join(" | ")} |`);
  const row = (label: string, size: string, cell: (key: string) => string) =>
    console.log(`| ${label} | ${size} | ${runners.map((r) => cell(r.key)).join(" | ")} |`);
  const count = libraries.toLocaleString("en-US");
  row("(a) Conformance corpus, in-process", `${count} Libraries`, (k) => ms(results.get(k)!.a.median));
  row("(b) Define chain", "1,000 defines", (k) => ms(results.get(k)!.b.median));
  row("(c) Cold start over the corpus", `${count} Libraries`, (k) => ms(results.get(k)!.c.median));
  row("(d) FHIR Model Info load", "1 model", (k) => ms(results.get(k)!.d.median));
  row("(e) Measure in-process, mean", "per measure", (k) => ms(perMeasure(results.get(k)!.e)));
  row("(f) Measure cold start, mean", "per measure", (k) => ms(perMeasure(results.get(k)!.f)));
  row("Measures compiled", `${names.length} measures`, (k) => `${compiled(k)}/${names.length}`);

  for (const [workload, title] of [
    ["e", "(e) In-process"],
    ["f", "(f) Cold start"],
  ] as const) {
    console.log(`\n| Measure ${title} | ${runners.map((r) => `\`${r.key}\``).join(" | ")} |`);
    console.log(`| --- | ${runners.map(() => "---").join(" | ")} |`);
    for (const name of names) {
      console.log(`| ${name} | ${runners.map((r) => ms(results.get(r.key)![workload].get(name)!.median)).join(" | ")} |`);
    }
  }
}

main();
