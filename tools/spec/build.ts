/**
 * Builds the agent-navigable CQL spec corpus under spec/ (gitignored — fetched and generated on demand).
 *
 *   node tools/spec/build.ts            # fetch if needed (pinned + checksummed), then build
 *   node tools/spec/build.ts --fetch    # force re-download
 *   node tools/spec/build.ts --verbose  # also report unmatched operators/tests and unresolved links
 *
 * The CQL spec is © HL7 International, all rights reserved, so it is NOT committed to this repo. Every
 * developer/agent downloads it from HL7 directly. Inputs are pinned in tools/spec/sources.json:
 *   - CQL 2.0.0 full IG (cql.hl7.org/R2/full-ig.zip) — ships Markdown + HTML per page
 *   - CQL 1.5.3 ELM schemas (HL7/cql git tag v1.5.3, input/images/elm/schema) — for the 1.5.3 → 2.0 ELM diff.
 *     (Not cql.hl7.org/N1A/elm-schemas.zip: that archive is stale, dated 2019 / pre-1.5.)
 *   - cqframework/cql-tests at a pinned commit — conformance tests (Apache 2.0)
 * Downloads are untrusted data: read only, never executed.
 *
 * Outputs:
 *   spec/INDEX.md                       entry point / table of contents
 *   spec/v2.0.0/sections/**.md          spec split into small, self-describing section files
 *   spec/v2.0.0/sections.tsv            one row per heading → file (grep this)
 *   spec/v2.0.0/operators.tsv           ELM node ↔ CQL reference ↔ conformance tests
 *   spec/v2.0.0/r2-changes.md           what's new in 2.0 (trial-use sections, ELM schema diff)
 *   spec/v2.0.0/{grammar,elm,examples}  machine-readable artifacts
 *   spec/tests/cql-tests/               conformance tests
 *   spec/.stamp                         hash of sources.json + build.ts the output was built from
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const CACHE = path.join(ROOT, ".cache/spec-src");
const IG_DIR = path.join(CACHE, "ig-2.0.0/site");
const ELM153_DIR = path.join(CACHE, "elm-1.5.3/schema");
const TESTS_DIR = path.join(CACHE, "cql-tests");
const OUT = path.join(ROOT, "spec");
const VOUT = path.join(OUT, "v2.0.0");
const CANONICAL = "https://cql.hl7.org";
const VERSION = "2.0.0";

/** Max words a section file may hold before it is split at its child headings (~1.4 tokens/word). */
const MAX_WORDS = 1800;

/** Pages to include, and the heading depth they are always split to (regardless of size). */
const PAGES: Array<{ file: string; splitDepth?: number }> = [
  { file: "00-executivesummary" },
  { file: "01-introduction" },
  { file: "02-authorsguide" },
  { file: "03-developersguide" },
  { file: "04-logicalspecification", splitDepth: 4 },
  { file: "05-languagesemantics" },
  { file: "06-translationsemantics" },
  { file: "07-physicalrepresentation" },
  { file: "08-a-cqlsyntax" },
  { file: "09-b-cqlreference", splitDepth: 4 },
  { file: "10-c-referenceimplementations" },
  { file: "11-d-references" },
  { file: "12-e-acronyms" },
  { file: "13-f-glossary" },
  { file: "14-g-formattingconventions" },
  { file: "15-h-timeintervalcalculations" },
  { file: "16-i-fhirpathtranslation" },
  { file: "20-m-messages" },
  { file: "v2.0-changelog", splitDepth: 3 },
  { file: "v1.5-changelog" },
];

const PAGE_SET = new Set(PAGES.map((p) => p.file));

// ---------------------------------------------------------------------------------------------
// fetch

interface Sources {
  ig: { version: string; url: string; sha256: string };
  elm153: { version: string; baseUrl: string; files: Record<string, string> };
  cqlTests: { repo: string; commit: string };
}

const SOURCES_FILE = path.join(import.meta.dirname, "sources.json");
const SOURCES: Sources = JSON.parse(fs.readFileSync(SOURCES_FILE, "utf8"));
const sha256 = (data: Buffer | string) => createHash("sha256").update(data).digest("hex");

/** Identity of the inputs (cache validity) and of inputs + builder (output validity). */
export const SOURCES_HASH = sha256(fs.readFileSync(SOURCES_FILE));
export const BUILD_HASH = sha256(SOURCES_HASH + fs.readFileSync(import.meta.filename, "utf8"));
const CACHE_STAMP = path.join(CACHE, ".stamp");
const OUT_STAMP = path.join(OUT, ".stamp");

function download(url: string, dest: string, expected: string) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  execFileSync("curl", ["-sSfL", "--retry", "2", "-o", dest, url], { stdio: "inherit" });
  const actual = sha256(fs.readFileSync(dest));

  if (actual !== expected) {
    fs.rmSync(dest, { force: true });
    throw new Error(
      `checksum mismatch for ${url}\n  expected ${expected}\n  actual   ${actual}\nUpstream changed; review it and update tools/spec/sources.json.`,
    );
  }
}

function fetchSources() {
  console.error("fetching pinned CQL spec sources into .cache/spec-src …");
  fs.rmSync(CACHE, { recursive: true, force: true });
  fs.mkdirSync(CACHE, { recursive: true });

  const zip = path.join(CACHE, `full-ig-${SOURCES.ig.version}.zip`);
  download(SOURCES.ig.url, zip, SOURCES.ig.sha256);
  execFileSync("unzip", ["-q", "-o", zip, "-d", path.join(CACHE, "ig-2.0.0")]);

  for (const [f, hash] of Object.entries(SOURCES.elm153.files)) {
    download(`${SOURCES.elm153.baseUrl}/${f}`, path.join(ELM153_DIR, f), hash);
  }

  // shallow fetch of exactly the pinned commit
  const git = (...args: string[]) =>
    execFileSync("git", ["-C", TESTS_DIR, ...args], { stdio: ["ignore", "ignore", "inherit"] });

  fs.mkdirSync(TESTS_DIR, { recursive: true });
  git("init", "-q");
  git("fetch", "-q", "--depth", "1", SOURCES.cqlTests.repo, SOURCES.cqlTests.commit);
  git("-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD");

  fs.writeFileSync(CACHE_STAMP, SOURCES_HASH);
}

const cacheFresh = () =>
  fs.existsSync(CACHE_STAMP) && fs.readFileSync(CACHE_STAMP, "utf8") === SOURCES_HASH;

// ---------------------------------------------------------------------------------------------
// helpers

const words = (s: string) => (s.match(/\S+/g) ?? []).length;
const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9~]/g, "");

const stripMd = (s: string) =>
  s
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_`]/g, "")
    .replace(/\s+/g, " ")
    .trim();

const slugify = (s: string) =>
  stripMd(s)
    .toLowerCase()
    .replace(/~/g, "equivalent-")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "") || "section";

const decodeEntities = (s: string) =>
  s
    .replace(/<[^>]*>/g, "")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&nbsp;/g, " ")
    .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)));

const posix = (p: string) => p.split(path.sep).join("/");

const writeFile = (file: string, content: string) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
};

const tsvCell = (s: string) => s.replace(/[\t\n]/g, " ");

/** Capture group `i` of a match whose pattern guarantees the group participated. */
function cap(m: RegExpMatchArray, i: number): string {
  const v = m[i];

  if (v === undefined) throw new Error(`regex group ${i} missing in ${JSON.stringify(m[0])}`);

  return v;
}

/** Last element of a non-empty array. */
function last<T>(xs: readonly T[]): T {
  const v = xs.at(-1);

  if (v === undefined) throw new Error("last() of empty array");

  return v;
}

// ---------------------------------------------------------------------------------------------
// parse pages into heading trees

interface Node {
  page: string;
  level: number; // 2..6 (h1 is the page title line, dropped)
  title: string; // plain text
  anchor: string; // HTML id on the published page (canonical URL fragment)
  body: string[]; // lines between this heading and the first child heading
  children: Node[];
  parent?: Node;
  // assigned during layout
  file?: string; // repo-relative path of the file that contains this node
  ownsFile?: boolean; // true if this node is the root of `file`
  status?: string; // e.g. "trial-use (2.0)"
}

interface HtmlHeading {
  level: number;
  id: string;
  text: string;
}

function htmlHeadings(page: string): HtmlHeading[] {
  const html = fs.readFileSync(path.join(IG_DIR, `${page}.html`), "utf8");
  const out: HtmlHeading[] = [];
  const re = /<h([2-6])\b([^>]*)>([\s\S]*?)<\/h\1>/g;

  for (let m; (m = re.exec(html));) {
    const id = /\bid="([^"]+)"/.exec(cap(m, 2))?.[1];

    if (id) out.push({ level: Number(cap(m, 1)), id, text: decodeEntities(cap(m, 3)).trim() });
  }

  return out;
}

const fenceRe = /^\s*(```|~~~)/;

function parsePage(page: string): Node {
  const lines = fs.readFileSync(path.join(IG_DIR, `${page}.md`), "utf8").split("\n");
  const html = htmlHeadings(page);
  let hi = 0;

  const findAnchor = (level: number, title: string): string | undefined => {
    const t = norm(title);

    for (const [j, h] of html.entries()) {
      if (j >= hi && h.level === level && norm(h.text) === t) {
        hi = j + 1;

        return h.id;
      }
    }

    return undefined;
  };

  let root: Node | undefined;
  const stack: Node[] = [];
  let inFence = false;
  let skippingStatus = false;

  for (const line of lines) {
    if (fenceRe.test(line)) inFence = !inFence;
    const m = !inFence && /^(#{2,6})\s+(.*?)\s*#*\s*$/.exec(line);

    if (m) {
      const level = cap(m, 1).length;
      const title = stripMd(cap(m, 2));

      const node: Node = {
        page,
        level,
        title,
        anchor:
          findAnchor(level, title) ?? (unanchoredList.push(`${page}: ${title}`), slugify(title)),
        body: [],
        children: [],
      };

      if (!root) {
        root = node;
        stack.push(node);
        skippingStatus = true;
        continue;
      }

      while (stack.length > 1 && last(stack).level >= level) stack.pop();
      const parent = last(stack);

      node.parent = parent;
      parent.children.push(node);
      stack.push(node);
      skippingStatus = false;
      continue;
    }

    if (!root) continue; // breadcrumb / title preamble before the first h2

    // drop the "Page standards status | Maturity Level" table that follows the page h2
    if (skippingStatus) {
      if (line.startsWith("|") || line.trim() === "") continue;
      skippingStatus = false;
    }

    last(stack).body.push(line);
  }

  if (!root) throw new Error(`no h2 in ${page}`);

  return root;
}

const unanchoredList: string[] = [];
const unresolved: string[] = [];

function* walk(n: Node): Generator<Node> {
  yield n;

  for (const c of n.children) yield* walk(c);
}

const subtreeWords = (n: Node): number =>
  words(n.body.join("\n")) + n.children.reduce((a, c) => a + subtreeWords(c), 0);

const breadcrumb = (n: Node): string[] =>
  n.parent ? [...breadcrumb(n.parent), n.title] : [n.title];

// ---------------------------------------------------------------------------------------------
// trial-use tagging: the spec marks new content with "> X was introduced in CQL 2.0, and is trial-use"

function tagStatus(n: Node) {
  const text = n.body.join("\n");
  const m = /introduced in CQL (\d\.\d)[^.\n]*trial[- ]use/i.exec(text);

  if (m) n.status = `trial-use (${m[1]})`;

  // children inherit a section-level marker
  for (const c of n.children) {
    tagStatus(c);

    if (!c.status && n.status && n.level >= 3) c.status = n.status;
  }
}

// ---------------------------------------------------------------------------------------------
// layout: decide which nodes get their own file

function layout(n: Node, dir: string, splitDepth: number) {
  const mustSplit = n.level < splitDepth && n.children.length > 0;
  const split = mustSplit || (n.children.length > 0 && subtreeWords(n) > MAX_WORDS);
  const isRoot = !n.parent;

  if (!split) {
    // whole subtree in one file
    const file = isRoot ? `${dir}/index.md` : `${dir}.md`;

    for (const d of walk(n)) d.file = file;
    n.ownsFile = true;

    return;
  }

  n.file = `${dir}/index.md`;
  n.ownsFile = true;
  const used = new Set<string>(["index"]);

  for (const c of n.children) {
    let s = slugify(c.title);

    for (let i = 2; used.has(s); i++) s = `${slugify(c.title)}-${i}`;
    used.add(s);
    layout(c, `${dir}/${s}`, splitDepth);
  }
}

// ---------------------------------------------------------------------------------------------
// link rewriting

/** page -> anchor -> node */
const anchorIndex = new Map<string, Map<string, Node>>();

function githubSlug(title: string) {
  return title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s/g, "-");
}

function resolveLink(fromFile: string, fromPage: string, target: string): string {
  if (/^[a-z]+:/i.test(target) || target.startsWith("//")) return target;
  const hash = target.indexOf("#");
  const p = hash === -1 ? target : target.slice(0, hash);
  const frag = hash === -1 ? undefined : target.slice(hash + 1);
  const page = p === "" ? fromPage : p.replace(/\.(md|html)$/, "");
  const n = anchorIndex.get(page)?.get(frag ?? "");

  if (PAGE_SET.has(page) && n) {
    const rel = posix(path.relative(path.dirname(fromFile), n.file!)) || path.basename(n.file!);

    return n.ownsFile ? rel : `${rel}#${githubSlug(n.title)}`;
  }

  if (PAGE_SET.has(page)) unresolved.push(`${page}#${frag}`);
  // not in the corpus (other IG pages, images, table anchors): point at the published spec
  const ext = /\.(md|html)$/.test(p) || p === "" ? ".html" : "";
  const base = p === "" ? `${fromPage}.html` : p.replace(/\.md$/, ".html");

  return `${CANONICAL}/${ext ? base : p}${frag !== undefined ? `#${frag}` : ""}`;
}

function rewriteLinks(text: string, fromFile: string, page: string): string {
  // ![alt](src) and [text](href) — but not inside fenced code
  const out: string[] = [];
  let inFence = false;

  for (const line of text.split("\n")) {
    if (fenceRe.test(line)) inFence = !inFence;
    out.push(
      inFence
        ? line
        : line.replace(/(!?)\[([^\]]*)\]\(([^)\s]+)([^)]*)\)/g, (_all, bang, label, href, rest) =>
            bang
              ? `![${label}](${CANONICAL}/${href.replace(/^\.?\//, "")}${rest})`
              : `[${label}](${resolveLink(fromFile, page, href)}${rest})`,
          ),
    );
  }

  return out.join("\n");
}

// ---------------------------------------------------------------------------------------------
// ELM schema diff (1.5.3 → 2.0.0)

interface XsdType {
  name: string;
  base?: string;
  members: Set<string>;
}

function parseXsd(dir: string): Map<string, XsdType> {
  const out = new Map<string, XsdType>();

  for (const f of ["expression.xsd", "clinicalexpression.xsd", "library.xsd", "types.xsd"]) {
    const p = path.join(dir, f);

    if (!fs.existsSync(p)) continue;
    const xsd = fs.readFileSync(p, "utf8");
    const re = /<xs:complexType\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/xs:complexType>/g;

    for (let m; (m = re.exec(xsd));) {
      const name = cap(m, 1);
      const body = cap(m, 2);
      const members = new Set<string>();

      for (const mm of body.matchAll(/<xs:(?:element|attribute)\s+name="([^"]+)"/g))
        members.add(cap(mm, 1));
      const base = /<xs:extension\s+base="(?:\w+:)?([^"]+)"/.exec(body)?.[1];

      out.set(name, base === undefined ? { name, members } : { name, base, members });
    }
  }

  return out;
}

// ---------------------------------------------------------------------------------------------
// conformance tests

interface TestGroup {
  file: string; // e.g. CqlIntervalOperatorsTest.xml
  group: string;
  count: number;
}

function parseTests(): TestGroup[] {
  const dir = path.join(TESTS_DIR, "tests/cql");
  const out: TestGroup[] = [];

  for (const f of fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".xml"))
    .sort()) {
    const xml = fs.readFileSync(path.join(dir, f), "utf8");

    for (const m of xml.matchAll(/<group\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/group>/g)) {
      out.push({
        file: f,
        group: decodeEntities(cap(m, 1)),
        count: (cap(m, 2).match(/<test\b/g) ?? []).length,
      });
    }
  }

  return out;
}

// ---------------------------------------------------------------------------------------------
// main

function main() {
  if (process.argv.includes("--fetch") || !cacheFresh()) fetchSources();

  fs.rmSync(VOUT, { recursive: true, force: true });
  fs.rmSync(path.join(OUT, "INDEX.md"), { force: true });
  fs.rmSync(OUT_STAMP, { force: true });

  // 1. parse + layout
  const roots = new Map<string, Node>();

  for (const { file, splitDepth } of PAGES) {
    const root = parsePage(file);
    tagStatus(root);
    layout(root, `spec/v${VERSION}/sections/${file}`, splitDepth ?? 0);
    roots.set(file, root);
    const idx = new Map<string, Node>();
    idx.set("", root);

    // secondary keys: title slugs (the spec sometimes links #logical-operators where the HTML id is logical-operators-3)
    for (const n of walk(root)) if (!idx.has(slugify(n.title))) idx.set(slugify(n.title), n);

    for (const n of walk(root)) idx.set(n.anchor, n);
    anchorIndex.set(file, idx);
  }

  // 2. ELM / tests cross-reference (computed before writing so section headers can link)
  const xsd20 = parseXsd(path.join(IG_DIR, "elm/schema"));
  const xsd153 = parseXsd(ELM153_DIR);
  const newTypes = [...xsd20.keys()].filter((k) => !xsd153.has(k)).sort();

  const changedTypes = [...xsd20.values()].flatMap((t) => {
    const old = xsd153.get(t.name);

    if (!old) return [];
    const added = [...t.members].filter((m) => !old.members.has(m));

    return added.length > 0 ? [{ name: t.name, added }] : [];
  });

  const removedTypes = [...xsd153.keys()].filter((k) => !xsd20.has(k)).sort();

  const ref = roots.get("09-b-cqlreference")!;
  const logical = roots.get("04-logicalspecification")!;
  const tests = parseTests();

  /** App B operator entries: h4 under each h3 category */
  const refOps = ref.children.flatMap((cat) => cat.children.map((op) => ({ cat, op })));

  // App B title → ELM node names it is implemented by, where names don't line up mechanically.
  // (Keys and values are norm()'d.) Everything else matches by normalized name.
  const REF_TO_ELM = new Map(
    Object.entries({
      overlaps: ["overlaps", "overlapsbefore", "overlapsafter"],
      meets: ["meets", "meetsbefore", "meetsafter"],
      maximum: ["maxvalue"],
      minimum: ["minvalue"],
      dateandtimecomponentfrom: ["datetimecomponentfrom"],
      difference: ["differencebetween"],
      duration: ["durationbetween"],
      onorafter: ["sameorafter"],
      onorbefore: ["sameorbefore"],
      properlyincludes: ["properincludes"],
      properlyincludedin: ["properincludedin"],
      notequivalent: ["equivalent"],
      between: ["greaterorequal", "lessorequal"],
      skip: ["slice"],
      take: ["slice"],
      tail: ["slice"],
      age: ["calculateage"],
      ageat: ["calculateageat"],
      equivalentcontainscodesystem: ["codesystemcontains", "codesystemcontainsany"],
      equivalentincodesystem: ["incodesystem", "anyincodesystem"],
      equivalentcontainsvalueset: ["valuesetcontains", "valuesetcontainsany"],
      equivalentinvalueset: ["invalueset", "anyinvalueset"],
      expandvaluesetvalueset: ["expandvalueset"],
      matchesfull: ["matches"],
    }),
  );

  // conformance test group name → ELM node names (norm()'d), for groups not named after an operator
  const TEST_TO_ELM = new Map(
    Object.entries({
      ifthenelse: ["if"],
      standardcase: ["case"],
      selectedcase: ["case"],
      descendents: ["descendants"],
      messaging: ["message"],
      tostringtests: ["tostring"],
      aggregatetests: ["aggregateclause"],
      aggregate: ["aggregateclause"],
      simplequeries: ["query"],
      where: ["query"],
      let: ["letclause"],
      return: ["returnclause"],
      sort: ["sortclause"],
    }),
  );

  interface OpRow {
    category: string;
    elm: string; // ELM node / class name
    elmNode: Node;
    refNodes: Node[];
    tests: TestGroup[];
    since: string;
  }

  const opRows: OpRow[] = [];

  for (const cat of logical.children) {
    for (const n of cat.children) {
      const elm = n.title.replace(/\s+/g, "");

      if (!xsd20.has(elm)) continue; // prose heading, not an ELM class
      const since = newTypes.includes(elm) ? "2.0" : "";

      if (since && !n.status) n.status = "trial-use (2.0)";
      opRows.push({ category: cat.title, elm, elmNode: n, refNodes: [], tests: [], since });
    }
  }

  const catKey = (title: string) =>
    norm(title)
      .replace(/operators?|functions?|values?|and|messag\w*|errors?/g, "")
      .slice(0, 5);

  const rowsByName = new Map<string, OpRow[]>();

  for (const r of opRows) rowsByName.set(norm(r.elm), [...(rowsByName.get(norm(r.elm)) ?? []), r]);

  /** rows for a set of ELM names, preferring rows whose ch4 category matches `cat` */
  const pick = (names: string[], cat: string): OpRow[] => {
    const all = names.flatMap((k) => rowsByName.get(k) ?? []);
    const same = all.filter((r) => catKey(r.category) === catKey(cat));

    // when several same-named nodes exist (Equal per type category) only fall back to all if no category match
    if (same.length) return same;
    const distinct = new Map(all.map((r) => [r.elm, r] as const)); // one row per ELM name

    return [...distinct.values()];
  };

  const refOnly: Array<{ cat: Node; op: Node; tests: TestGroup[] }> = [];

  for (const { cat, op } of refOps) {
    const k = norm(op.title);
    const rows = cat.title === "Types" ? [] : pick(REF_TO_ELM.get(k) ?? [k], cat.title);

    for (const r of rows) r.refNodes.push(op);

    if (!rows.length) refOnly.push({ cat, op, tests: [] });
  }

  const matchedTests = new Set<TestGroup>();
  const refOnlyByName = new Map(refOnly.map((e) => [norm(e.op.title), e] as const));

  for (const t of tests) {
    const k = norm(t.group);
    const testCat = t.file.replace(/^Cql|Tests?\.xml$/g, "");

    let rows = pick(
      TEST_TO_ELM.get(k) ?? (rowsByName.has(k) ? [k] : (REF_TO_ELM.get(k) ?? [k])),
      testCat,
    );

    // a group named after a CQL-only entry (e.g. "Skip") also attaches to that entry
    const ro = refOnlyByName.get(k);

    if (ro) ro.tests.push(t);

    if (!rows.length && ro) rows = [];

    for (const r of rows) r.tests.push(t);

    if (rows.length || ro) matchedTests.add(t);
  }

  const unmatchedTests = tests.filter((t) => !matchedTests.has(t));

  // per-node "related" links for section headers
  const related = new Map<Node, string[]>();

  const addRel = (n: Node, line: string) => {
    const cur = related.get(n) ?? [];

    if (!cur.includes(line)) related.set(n, [...cur, line]);
  };

  const testRef = (t: TestGroup) =>
    `tests: spec/tests/cql-tests/tests/cql/${t.file} > group "${t.group}" (${t.count})`;

  for (const r of opRows) {
    for (const rn of r.refNodes) {
      addRel(r.elmNode, `cql-reference: ${rn.file}`);
      addRel(rn, `elm: ${r.elmNode.file}`);
    }

    for (const t of r.tests) {
      addRel(r.elmNode, testRef(t));

      for (const rn of r.refNodes) addRel(rn, testRef(t));
    }
  }

  for (const { op, tests: tg } of refOnly) for (const t of tg) addRel(op, testRef(t));

  // 3. write section files
  const sectionRows: string[] = [];
  let fileCount = 0;

  for (const [page, root] of roots) {
    for (const n of walk(root)) {
      sectionRows.push(
        [
          `${page}#${n.anchor}`,
          String(n.level),
          tsvCell(n.title),
          tsvCell(breadcrumb(n).slice(1).join(" > ")),
          n.ownsFile ? n.file! : `${n.file}#${githubSlug(n.title)}`,
          String(subtreeWords(n)),
          n.status ?? "",
        ].join("\t"),
      );

      if (!n.ownsFile) continue;
      fileCount++;
      const fileAbs = path.join(ROOT, n.file!);
      const isSplit = n.file!.endsWith("/index.md") && n.children.some((c) => c.file !== n.file);

      const fm = [
        "---",
        `title: ${JSON.stringify(n.title)}`,
        `breadcrumb: ${JSON.stringify(breadcrumb(n).join(" > "))}`,
        `canonical: ${CANONICAL}/${page}.html${n.parent ? `#${n.anchor}` : ""}`,
        `spec: CQL ${VERSION}`,
        ...(n.status ? [`status: ${n.status}`] : []),
        ...(related.get(n)?.length
          ? ["related:", ...related.get(n)!.map((r) => `  - ${JSON.stringify(r)}`)]
          : []),
        "---",
        "",
      ];

      const body: string[] = [];

      const emit = (d: Node, depth: number) => {
        body.push(`${"#".repeat(Math.min(depth, 6))} ${d.title}`, "");
        body.push(...trimBlank(d.body), "");

        for (const c of d.children) {
          if (c.file === n.file) emit(c, depth + 1);
        }
      };

      emit(n, 1);
      const subs: string[] = [];

      if (isSplit) {
        subs.push("", "## Subsections", "");

        for (const c of n.children) {
          if (c.file === n.file) continue;
          const rel = posix(path.relative(path.dirname(n.file!), c.file!));
          subs.push(
            `- [${c.title}](${rel}) — ~${subtreeWords(c)} words${c.status ? ` · ${c.status}` : ""}`,
          );
        }
      }

      const content =
        fm.join("\n") +
        rewriteLinks(body.join("\n").replace(/\n{3,}/g, "\n\n"), n.file!, page).trimEnd() +
        "\n" +
        (subs.length ? subs.join("\n").trimStart() + "\n" : "");

      writeFile(fileAbs, content);
    }
  }

  writeFile(
    path.join(VOUT, "sections.tsv"),
    ["id\tlevel\ttitle\tbreadcrumb\tfile\twords\tstatus", ...sectionRows].join("\n") + "\n",
  );

  // 4. operators.tsv
  const opLines = [
    "category\telm_node\tsince\telm_section\tcql_reference\ttests",
    ...opRows.map((r) =>
      [
        r.category,
        r.elm,
        r.since,
        r.elmNode.file!,
        r.refNodes.map((n) => n.file).join(" "),
        r.tests.map((t) => `${t.file}#${t.group}(${t.count})`).join(" "),
      ].join("\t"),
    ),
    ...refOnly.map(({ cat, op, tests: tg }) =>
      [
        cat.title === "Types" ? "Types (CQL)" : cat.title,
        "",
        op.status?.includes("2.0") ? "2.0" : "",
        "",
        op.file!,
        tg.map((t) => `${t.file}#${t.group}(${t.count})`).join(" "),
      ].join("\t"),
    ),
  ];

  writeFile(path.join(VOUT, "operators.tsv"), opLines.join("\n") + "\n");

  // 5. r2-changes.md
  const trial = [...roots.values()]
    .flatMap((r) => [...walk(r)])
    .filter((n) => n.status && n.ownsFile && n.page !== "v2.0-changelog");

  const linkTo = (n: Node) =>
    `[${breadcrumb(n).slice(1).join(" › ") || n.title}](${posix(path.relative("spec/v2.0.0", n.file!))})`;

  const r2 = [
    "# CQL 2.0 vs 1.5.3 — what changed",
    "",
    "Generated by `tools/spec/build.ts`. CQL 2.0 (R2 STU1) is a strict superset of 1.5.3 (Normative): **no breaking changes**.",
    "New 2.0 content is trial-use; 1.5.3 content remains normative. Many 2.0 changes are *clarifications* of existing 1.5 operator",
    "semantics — treat those as the correct behavior for both versions.",
    "",
    `- Change summary + Jira log: [v2.0 changelog](${posix(path.relative("spec/v2.0.0", roots.get("v2.0-changelog")!.file!))})`,
    "",
    "## ELM schema diff (1.5.3 → 2.0.0)",
    "",
    "Computed from the published XSDs (`expression.xsd`, `clinicalexpression.xsd`, `library.xsd`, `types.xsd`).",
    "",
    "### New ELM types",
    "",
    ...newTypes.map((t) => {
      const row = opRows.find((r) => r.elm === t);

      return `- \`${t}\`${xsd20.get(t)?.base ? ` (extends ${xsd20.get(t)!.base})` : ""}${row ? ` — ${linkTo(row.elmNode)}` : ""}`;
    }),
    "",
    "### Existing ELM types with new elements/attributes",
    "",
    ...changedTypes.map((t) => `- \`${t.name}\`: ${t.added.map((a) => `\`${a}\``).join(", ")}`),
    "",
    ...(removedTypes.length
      ? [
          "### Types present in 1.5.3 schema but not 2.0.0",
          "",
          ...removedTypes.map((t) => `- \`${t}\``),
          "",
        ]
      : []),
    "## Sections marked trial-use in the spec text",
    "",
    'The spec marks these with *"introduced in CQL x.y, and is trial-use"*. Trial-use (1.5) items were already trial-use in 1.5.3.',
    "",
    "### Introduced in 2.0",
    "",
    ...trial.flatMap((n) => (n.status?.includes("2.0") ? [`- ${n.page}: ${linkTo(n)}`] : [])),
    "",
    "### Introduced in 1.5 (still trial-use)",
    "",
    ...trial.flatMap((n) => (n.status?.includes("1.5") ? [`- ${n.page}: ${linkTo(n)}`] : [])),
    "",
  ];

  writeFile(path.join(VOUT, "r2-changes.md"), r2.join("\n"));

  // 6. artifacts
  const copy = (from: string, to: string, filter?: (f: string) => boolean) => {
    fs.mkdirSync(to, { recursive: true });

    for (const f of fs.readdirSync(from))
      if (!filter || filter(f)) fs.copyFileSync(path.join(from, f), path.join(to, f));
  };

  copy(path.join(IG_DIR, "cql"), path.join(VOUT, "grammar"), (f) => f.endsWith(".g4"));
  copy(path.join(IG_DIR, "elm/schema"), path.join(VOUT, "elm/schema"), (f) => f.endsWith(".xsd"));
  copy(path.join(IG_DIR, "examples"), path.join(VOUT, "examples"), (f) => /\.(cql|json)$/.test(f));
  const testsOut = path.join(OUT, "tests/cql-tests");
  fs.rmSync(testsOut, { recursive: true, force: true });
  copy(path.join(TESTS_DIR, "tests/cql"), path.join(testsOut, "tests/cql"));
  copy(path.join(TESTS_DIR, "tests"), path.join(testsOut, "tests"), (f) => f.endsWith(".xsd"));
  copy(TESTS_DIR, testsOut, (f) => ["LICENSE", "README.md"].includes(f));

  const commit = execFileSync("git", ["-C", TESTS_DIR, "rev-parse", "HEAD"], {
    encoding: "utf8",
  }).trim();

  writeFile(
    path.join(testsOut, "PINNED.md"),
    `Copy of https://github.com/cqframework/cql-tests at \`${commit}\` (Apache 2.0, see LICENSE). Pinned in tools/spec/sources.json.\n`,
  );

  // 7. INDEX.md
  writeFile(
    path.join(OUT, "INDEX.md"),
    renderIndex(roots, opRows.length, refOnly.length, tests.length, unmatchedTests),
  );

  fs.writeFileSync(OUT_STAMP, BUILD_HASH);

  // report
  const tokens = (w: number) => Math.round(w * 1.4);

  const sizes = [...roots.values()]
    .flatMap((r) => [...walk(r)])
    .flatMap((n) => {
      if (!n.ownsFile || n.file === undefined) return [];

      const own = [...walk(n)]
        .filter((d) => d.file === n.file)
        .reduce((a, d) => a + words(d.body.join("\n")), 0);

      return [{ file: n.file, w: own }];
    });

  sizes.sort((a, b) => b.w - a.w);
  console.log(
    `section files: ${fileCount}, sections: ${sectionRows.length}, unanchored headings: ${unanchoredList.length}`,
  );
  console.log(
    `operators: ${opRows.length} ELM rows, ${refOnly.length} CQL-only rows; tests: ${tests.length} groups, ${unmatchedTests.length} unmatched`,
  );
  console.log(
    `ELM diff: ${newTypes.length} new types, ${changedTypes.length} changed, ${removedTypes.length} removed`,
  );
  console.log(
    "largest files (~tokens):",
    sizes
      .slice(0, 8)
      .map((s) => `${s.file.replace("spec/v2.0.0/sections/", "")}=${tokens(s.w)}`)
      .join(", "),
  );
  console.log(
    `in-corpus links left pointing at cql.hl7.org (anchor not a heading): ${unresolved.length}`,
  );

  if (process.argv.includes("--verbose")) {
    console.log("unanchored:", unanchoredList.join(" | "));
    console.log("unresolved:", [...new Set(unresolved)].join(", "));
    console.log(
      "CQL-only ref entries:",
      refOnly.map(({ cat, op }) => `${cat.title}/${op.title}`).join(", "),
    );
    console.log(
      "unmatched test groups:",
      unmatchedTests.map((t) => `${t.file}#${t.group}`).join(", "),
    );
  }
}

function trimBlank(lines: string[]) {
  const a = lines.findIndex((l) => l.trim() !== "");

  if (a === -1) return [];

  return lines.slice(a, lines.findLastIndex((l) => l.trim() !== "") + 1);
}

function renderIndex(
  roots: Map<string, Node>,
  nOps: number,
  nRefOnly: number,
  nTestGroups: number,
  unmatched: TestGroup[],
) {
  const rel = (f: string) => posix(path.relative("spec", f));

  const lines = [
    "# CQL Specification Index (v2.0.0)",
    "",
    "Generated by `tools/spec/build.ts` — do not edit by hand. Read the `cql-spec` skill for how to use this corpus.",
    "Spec text © HL7 International, all rights reserved; downloaded locally from cql.hl7.org — do not commit `spec/` output.",
    "",
    "**Rules of thumb:** never read a whole chapter; find the section via this index, `operators.tsv`, or",
    "`sections.tsv`, then read only that file. Every file has frontmatter with its canonical URL, status, and related links.",
    "",
    "## Lookup tables",
    "",
    `- [\`v2.0.0/operators.tsv\`](v2.0.0/operators.tsv) — ${nOps} ELM nodes (+${nRefOnly} CQL-only reference entries) → ELM section, CQL reference section(s), conformance test groups`,
    "- [`v2.0.0/sections.tsv`](v2.0.0/sections.tsv) — every heading → file, word count, trial-use status (grep it; don't read it)",
    "- [`v2.0.0/r2-changes.md`](v2.0.0/r2-changes.md) — 1.5.3 → 2.0 delta: new/changed ELM types, trial-use sections",
    "- `node tools/spec/lookup.ts <name>` — fuzzy lookup over both tables",
    "",
    "## Machine-readable artifacts",
    "",
    "- [`v2.0.0/grammar/`](v2.0.0/grammar/) — `cql.g4`, `fhirpath.g4` (ANTLR4; CQL grammar imports FHIRPath)",
    "- [`v2.0.0/elm/schema/`](v2.0.0/elm/schema/) — ELM XSDs (`expression.xsd`, `clinicalexpression.xsd`, `library.xsd`, `modelinfo.xsd`, …)",
    "- [`v2.0.0/examples/`](v2.0.0/examples/) — example libraries as `.cql` + translator-produced ELM `.json`",
    `- [\`tests/cql-tests/\`](tests/cql-tests/) — official conformance tests (${nTestGroups} groups; see PINNED.md)`,
    "",
    "## Where to look",
    "",
    "| Question | Start here |",
    "| --- | --- |",
    "| What does operator X return / null behavior / examples? | `09-b-cqlreference` (Appendix B) |",
    "| What ELM node + attributes does X compile to? | `04-logicalspecification` (+ `elm/schema/expression.xsd`) |",
    "| How does CQL syntax map to ELM? | `06-translationsemantics`, `03-developersguide` |",
    "| Type system, conversions, promotion/demotion, overload resolution | `03-developersguide`, `05-languagesemantics` |",
    "| Query evaluation, retrieve, contexts | `05-languagesemantics`, `02-authorsguide`, `04-…/queries`, `04-…/external-data` |",
    "| Date/time & duration arithmetic edge cases | `15-h-timeintervalcalculations`, App B Date and Time Operators |",
    "| Lexing/parsing | `grammar/cql.g4`, `08-a-cqlsyntax`, `14-g-formattingconventions` |",
    "| Runtime messages / error codes | `20-m-messages` |",
    "",
    "## Table of contents",
    "",
    "Word counts are for the whole subtree (~1.4 tokens/word). Files marked 📁 are split further — open the `index.md` for its children.",
    "",
  ];

  for (const [page, root] of roots) {
    lines.push(`### [${root.title}](${rel(root.file!)}) — ~${subtreeWords(root)} words`);
    lines.push("");
    const kids = root.children;

    // App B and Ch 4: list categories only (operators.tsv covers the leaves)
    const deep = ![
      "04-logicalspecification",
      "09-b-cqlreference",
      "16-i-fhirpathtranslation",
    ].includes(page);

    for (const c of kids) {
      const split = c.file!.endsWith("/index.md") && c.children.some((g) => g.file !== c.file);
      const link = c.ownsFile ? rel(c.file!) : `${rel(c.file!)}#${githubSlug(c.title)}`;
      lines.push(
        `- [${c.title}](${link})${split ? " 📁" : ""} ~${subtreeWords(c)}w${c.status ? ` · ${c.status}` : ""}`,
      );

      if (deep && split) {
        for (const g of c.children) {
          if (!g.ownsFile) continue;
          lines.push(
            `  - [${g.title}](${rel(g.file!)}) ~${subtreeWords(g)}w${g.status ? ` · ${g.status}` : ""}`,
          );
        }
      }
    }

    if (page === "16-i-fhirpathtranslation" && kids.length) lines.length -= kids.length; // 100+ tiny entries; one file
    lines.push("");
  }

  if (unmatched.length) {
    lines.push("## Conformance test groups not linked to an ELM node", "");
    lines.push(
      unmatched.map((t) => `\`${t.file.replace(/\.xml$/, "")}#${t.group}\``).join(", "),
      "",
    );
  }

  return lines.join("\n");
}

if (import.meta.main) {
  main();
}
