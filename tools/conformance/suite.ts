/**
 * Reads the Conformance Suite: cqframework/cql-tests at the commit pinned in `tools/spec/sources.json`, fetched
 * shallowly into `.cache/conformance/cql-tests` on first use. `generate.ts` writes the corpus cases from it, and
 * `tools/e2e/run.ts` reads each test's expected output from it.
 */
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { parseXml, type XmlElement } from "../elm-gen/xml.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const SOURCES = JSON.parse(fs.readFileSync(path.join(ROOT, "tools/spec/sources.json"), "utf8")) as {
  cqlTests: { repo: string; commit: string };
};
const SUITE_CHECKOUT = path.join(ROOT, ".cache/conformance/cql-tests");

export const SUITE_COMMIT = SOURCES.cqlTests.commit;

export interface Test {
  file: string;
  group: string;
  name: string;
  /** Every version tag on the file, group, and test, outermost first. */
  versions: string[];
  versionsTo: string[];
  invalid: string | null;
  expression: string;
  /** The `<output>` text: a CQL expression for the expected value. `null` when the test has none. */
  output: string | null;
}

/** A checkout of exactly the pinned commit, fetched shallowly when missing or at another commit. */
function suiteDir(): string {
  const git = (...args: string[]) =>
    execFileSync("git", ["-C", SUITE_CHECKOUT, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  const head = fs.existsSync(path.join(SUITE_CHECKOUT, ".git")) ? git("rev-parse", "HEAD").trim() : null;
  if (head !== SUITE_COMMIT) {
    fs.mkdirSync(SUITE_CHECKOUT, { recursive: true });
    git("init", "-q");
    git("fetch", "-q", "--depth", "1", SOURCES.cqlTests.repo, SUITE_COMMIT);
    git("-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD");
  }
  return path.join(SUITE_CHECKOUT, "tests/cql");
}

function children(element: XmlElement, name: string): XmlElement[] {
  return element.children.filter((c) => c.name === name);
}

function tests(file: string, xml: XmlElement): Test[] {
  const tagged = (element: XmlElement, attr: string) => (element.attrs[attr] ? [element.attrs[attr]] : []);
  return children(xml, "group").flatMap((group) =>
    children(group, "test").map((test) => {
      const [expression] = children(test, "expression");
      if (!expression) throw new Error(`${file}: test ${test.attrs.name} has no <expression>`);
      const outputs = children(test, "output");
      if (outputs.length > 1) throw new Error(`${file}: test ${test.attrs.name} has more than one <output>`);
      return {
        file,
        group: group.attrs.name,
        name: test.attrs.name,
        versions: [xml, group, test].flatMap((e) => tagged(e, "version")),
        versionsTo: [xml, group, test].flatMap((e) => tagged(e, "versionTo")),
        invalid: expression.attrs.invalid ?? null,
        expression: expression.text.trim(),
        output: outputs[0] ? outputs[0].text.trim() : null,
      };
    }),
  );
}

/** Every test in the suite, in file then document order. Test names are checked to be unique across the suite. */
export function loadSuite(): Test[] {
  const dir = suiteDir();
  const all = fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".xml"))
    .sort()
    .flatMap((name) => tests(path.basename(name, ".xml"), parseXml(fs.readFileSync(path.join(dir, name), "utf8"), name)));
  const seen = new Set<string>();
  for (const test of all) {
    if (seen.has(test.name)) throw new Error(`test name ${test.name} is not unique across the suite`);
    seen.add(test.name);
  }
  return all;
}
