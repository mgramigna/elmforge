/**
 * Writes the Conformance Suite into the corpus: one Library per test (ADR 0006).
 *
 *   node tools/conformance/generate.ts           # rewrite tests/corpus/conformance/
 *   node tools/conformance/generate.ts --check   # fail if the committed cases are stale
 *
 * The suite is read by `suite.ts` from the pinned cql-tests commit. Every `<test>` becomes a case directory
 *
 *   tests/corpus/conformance/<File>/<Test>/<Test>.cql   library <Test>, with one define "<Group>.<Test>"
 *   tests/corpus/conformance/<File>/<Test>/case.toml    where it came from, its version tags, and `invalid`
 *
 * Test names are unique across the suite, so each one names its Library and directory. The define is named as
 * cql-tests-runner names it. Unlike that runner, `invalid="semantic"` tests are kept: they must compile, and only
 * fail at run time. `tools/oracle/generate.ts` then writes each case's Oracle.
 *
 * `case.toml` is generated from its `[conformance]` table down; lines above that table are kept, so a hand-written
 * field such as a Deviation citation survives regeneration. Directories for tests that no longer exist are deleted.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { loadSuite, SUITE_COMMIT, type Test } from "./suite.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const OUT = path.join(ROOT, "tests/corpus/conformance");
const TABLE = "[conformance]";

const quoted = (name: string) => `"${name.replace(/[\\"]/g, (c) => `\\${c}`)}"`;
const libraryName = (name: string) => (/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ? name : quoted(name));
const tomlString = (value: string) => JSON.stringify(value);

function library(test: Test): string {
  return `library ${libraryName(test.name)}\n\ndefine ${quoted(`${test.group}.${test.name}`)}:\n  ${test.expression.replace(/\n/g, "\n  ")}\n`;
}

function caseToml(test: Test, existing: string | null): string {
  const start = existing?.search(/^\[conformance\]$/m) ?? -1;
  const kept = existing && start >= 0 ? existing.slice(0, start) : "";
  const header =
    kept ||
    "# Generated from the Conformance Suite by tools/conformance/generate.ts. The [conformance] table is\n" +
      "# rewritten on regeneration; fields above it are kept.\n\n";
  const lines = [
    TABLE,
    `file = ${tomlString(test.file)}`,
    `group = ${tomlString(test.group)}`,
    `test = ${tomlString(test.name)}`,
    `versions = [${test.versions.map(tomlString).join(", ")}]`,
  ];
  if (test.versionsTo.length > 0) lines.push(`versions_to = [${test.versionsTo.map(tomlString).join(", ")}]`);
  if (test.invalid !== null) lines.push(`invalid = ${tomlString(test.invalid)}`);
  return `${header}${lines.join("\n")}\n`;
}

function main(): void {
  const check = process.argv.includes("--check");
  const all = loadSuite();

  // Every file the cases should have, keyed by path relative to OUT.
  const expected = new Map<string, string>();
  for (const test of all) {
    const caseDir = path.join(test.file, test.name);
    const tomlPath = path.join(OUT, caseDir, "case.toml");
    const existing = fs.existsSync(tomlPath) ? fs.readFileSync(tomlPath, "utf8") : null;
    expected.set(path.join(caseDir, `${test.name}.cql`), library(test));
    expected.set(path.join(caseDir, "case.toml"), caseToml(test, existing));
  }
  const caseDirs = new Set([...expected.keys()].map((file) => path.dirname(file)));
  const fileDirs = new Set([...caseDirs].map((caseDir) => path.dirname(caseDir)));

  const stale: string[] = [];
  for (const fileDir of fs.existsSync(OUT) ? fs.readdirSync(OUT) : []) {
    for (const caseDir of fileDirs.has(fileDir) ? fs.readdirSync(path.join(OUT, fileDir)) : [""]) {
      const relative = path.join(fileDir, caseDir);
      if (!caseDirs.has(relative)) stale.push(relative);
    }
  }
  const changed = [...expected].filter(([file, content]) => {
    const target = path.join(OUT, file);
    return !fs.existsSync(target) || fs.readFileSync(target, "utf8") !== content;
  });

  if (check) {
    const problems = [...stale.map((d) => `stale ${d}`), ...changed.map(([file]) => `out of date ${file}`)];
    if (problems.length > 0) {
      throw new Error(
        `Conformance cases are stale (run \`node tools/conformance/generate.ts\`):\n  ${problems.slice(0, 20).join("\n  ")}`,
      );
    }
    return;
  }
  for (const relative of stale) fs.rmSync(path.join(OUT, relative), { recursive: true, force: true });
  for (const [file, content] of changed) {
    fs.mkdirSync(path.dirname(path.join(OUT, file)), { recursive: true });
    fs.writeFileSync(path.join(OUT, file), content);
  }
  process.stdout.write(
    `Wrote ${all.length} Conformance cases from cql-tests@${SUITE_COMMIT.slice(0, 12)} ` +
      `(${changed.length} changed, ${stale.length} removed)\n`,
  );
}

main();
