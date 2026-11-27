/**
 * Fuzzy lookup over the generated CQL spec index.
 *
 *   node tools/spec/lookup.ts overlaps              # operator + section matches, with file paths
 *   node tools/spec/lookup.ts "point from"          # spaces/case/punctuation don't matter
 *   node tools/spec/lookup.ts --tests Overlaps      # print the conformance test cases for a group
 *   node tools/spec/lookup.ts --tests CqlIntervalOperatorsTest#Overlaps
 *
 * Output is deliberately compact so agents can call it without bloating context.
 * If spec/ is missing or stale (sources.json or build.ts changed), it is fetched and rebuilt first.
 */
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { BUILD_HASH } from "./build.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const V = path.join(ROOT, "spec/v2.0.0");
const TESTS = path.join(ROOT, "spec/tests/cql-tests/tests/cql");
const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9~]/g, "");

/** Reads a generated TSV, returning one `get(column)` accessor per row (missing cells read as ""). */
function readTsv(f: string): Array<(column: string) => string> {
  const [head = "", ...rows] = fs.readFileSync(f, "utf8").trimEnd().split("\n");
  const cols = head.split("\t");

  return rows.map((r) => {
    const cells = r.split("\t");

    return (column: string) => cells[cols.indexOf(column)] ?? "";
  });
}

interface OperatorRow {
  category: string;
  elmNode: string;
  since: string;
  elmSection: string;
  cqlReference: string[];
  tests: string;
}

interface SectionRow {
  title: string;
  breadcrumb: string;
  file: string;
  words: number;
  status: string;
}

const readOperators = (): OperatorRow[] =>
  readTsv(path.join(V, "operators.tsv")).map((get) => ({
    category: get("category"),
    elmNode: get("elm_node"),
    since: get("since"),
    elmSection: get("elm_section"),
    cqlReference: get("cql_reference").split(" ").filter(Boolean),
    tests: get("tests"),
  }));

const readSections = (): SectionRow[] =>
  readTsv(path.join(V, "sections.tsv")).map((get) => ({
    title: get("title"),
    breadcrumb: get("breadcrumb"),
    file: get("file"),
    words: Number(get("words")),
    status: get("status"),
  }));

/** Capture group `i` of a match whose pattern guarantees the group participated. */
function cap(m: RegExpMatchArray, i: number): string {
  const v = m[i];

  if (v === undefined) throw new Error(`regex group ${i} missing in ${JSON.stringify(m[0])}`);

  return v;
}

const decode = (s: string) =>
  s
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&amp;/g, "&");

function score(q: string, name: string): number {
  const n = norm(name);

  if (!n) return 0;

  if (n === q) return 100;

  if (n.startsWith(q)) return 60 - Math.min(20, n.length - q.length);

  if (n.includes(q)) return 40 - Math.min(20, n.length - q.length);

  return 0;
}

function lookup(query: string) {
  const q = norm(query);
  const ops = readOperators();
  const sections = readSections();

  const opHits = ops
    .flatMap((r) => {
      const refNames = r.cqlReference.map((f) => path.basename(f, ".md"));
      const s = Math.max(score(q, r.elmNode), ...refNames.map((n) => score(q, n) - 5));

      return s > 0 ? [{ r, s }] : [];
    })
    .sort((a, b) => b.s - a.s)
    .slice(0, 8);

  if (opHits.length) {
    console.log("## operators (operators.tsv)");

    for (const { r } of opHits) {
      console.log(
        `- ${r.elmNode || "(CQL-only)"} [${r.category}]${r.since ? ` since ${r.since}` : ""}`,
      );

      if (r.elmSection) console.log(`    elm:   ${r.elmSection}`);

      for (const f of r.cqlReference) console.log(`    cql:   ${f}`);

      if (r.tests) console.log(`    tests: ${r.tests}`);
    }
  }

  const secHits = sections
    .flatMap((r) => {
      const s = score(q, r.title);

      return s > 0 ? [{ r, s }] : [];
    })
    .sort((a, b) => b.s - a.s || a.r.words - b.r.words)
    .slice(0, 12);

  if (secHits.length) {
    console.log("## sections (sections.tsv)");

    for (const { r } of secHits) {
      const tok = Math.round(r.words * 1.4);
      console.log(
        `- ${r.breadcrumb || r.title}  (~${tok} tok${r.status ? `, ${r.status}` : ""})\n    ${r.file}`,
      );
    }
  }

  if (!opHits.length && !secHits.length) {
    console.log(
      `no title matches for "${query}". Try full-text: rg -il '${query}' spec/v2.0.0/sections`,
    );
  }
}

function tests(spec: string) {
  const hash = spec.indexOf("#");
  const fileQ = hash === -1 ? "" : spec.slice(0, hash);
  const groupQ = hash === -1 ? spec : spec.slice(hash + 1);

  const files = fs
    .readdirSync(TESTS)
    .filter((f) => f.endsWith(".xml") && (!fileQ || norm(f).includes(norm(fileQ))));

  let found = 0;

  for (const f of files) {
    const xml = fs.readFileSync(path.join(TESTS, f), "utf8");

    for (const g of xml.matchAll(/<group\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/group>/g)) {
      const groupName = decode(cap(g, 1));

      if (norm(groupName) !== norm(groupQ)) continue;
      found++;
      console.log(`## ${f} › ${groupName}`);

      for (const t of cap(g, 2).matchAll(/<test\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/test>/g)) {
        const body = cap(t, 2);
        const expr = /<expression([^>]*)>([\s\S]*?)<\/expression>/.exec(body);
        const invalid = expr ? /invalid="([^"]+)"/.exec(cap(expr, 1))?.[1] : undefined;

        const outs = [...body.matchAll(/<output[^>]*>([\s\S]*?)<\/output>/g)].map((o) =>
          decode(cap(o, 1)).trim(),
        );

        const result = invalid
          ? invalid === "semantic"
            ? "COMPILE ERROR"
            : "RUNTIME ERROR"
          : outs.length
            ? outs.join(" | ")
            : "(no output)";

        console.log(
          `- ${cap(t, 1)}: ${decode(expr ? cap(expr, 2) : "")
            .trim()
            .replace(/\s+/g, " ")}  =>  ${result}`,
        );
      }
    }
  }

  if (!found)
    console.log(`no test group named "${groupQ}"${fileQ ? ` in files matching "${fileQ}"` : ""}`);
}

function ensureBuilt() {
  const stamp = path.join(ROOT, "spec/.stamp");

  if (fs.existsSync(stamp) && fs.readFileSync(stamp, "utf8") === BUILD_HASH) return;
  console.error(
    "spec/ is missing or stale; building it (first run downloads ~28 MB from cql.hl7.org) …",
  );
  execFileSync(process.execPath, [path.join(import.meta.dirname, "build.ts")], {
    stdio: ["ignore", "ignore", "inherit"],
  });
}

const args = process.argv.slice(2);

if (!args.length) {
  console.log("usage: node tools/spec/lookup.ts <name> | --tests [File#]Group");
  process.exit(1);
}

ensureBuilt();

if (args[0] === "--tests") tests(args.slice(1).join(" "));
else lookup(args.join(" "));
