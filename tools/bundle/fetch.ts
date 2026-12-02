/**
 * The sources `elmforge-cli` bundles (ADR 0013), byte-identical to the pinned Reference Translator commit.
 *
 *   node tools/bundle/fetch.ts          # refetch them into crates/elmforge-cli/bundled/, checking each checksum
 *   node tools/bundle/fetch.ts --check  # offline: fail if a committed copy does not match (run by tools/check.sh)
 *
 * The harness and the Oracle tool read the same copies, so both compilers always load one file. The commit is the one
 * `references.toml` pins; moving it is a reviewed change that regenerates every Oracle.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const BUNDLED = path.join(ROOT, "crates/elmforge-cli/bundled");
const REV = "6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8";
const BASE = `https://raw.githubusercontent.com/cqframework/clinical_quality_language/${REV}`;

/** `file` is the name in `bundled/`, `<Name>-<version>` as the CLI's directories spell it. */
const SOURCES = [
  {
    file: "FHIR-4.0.1.xml",
    upstream: "quick/src/main/resources/org/hl7/fhir/fhir-modelinfo-4.0.1.xml",
    sha256: "16fa8119e074ebfb6a301b58af72417c2360dca899e89f6e3bd1d9a0e4789722",
  },
  {
    file: "FHIRHelpers-4.0.1.cql",
    upstream: "quick/src/main/resources/org/hl7/fhir/FHIRHelpers-4.0.1.cql",
    sha256: "6748661c16fe66dd07a68f07f77f7fea44e8b933d265dcc3c575964ba8329591",
  },
];

const sha256 = (data: Buffer) => createHash("sha256").update(data).digest("hex");

const check = process.argv.includes("--check");
for (const source of SOURCES) {
  const dest = path.join(BUNDLED, source.file);
  const url = `${BASE}/${source.upstream}`;
  const data = check
    ? fs.readFileSync(dest)
    : execFileSync("curl", ["-sSfL", "--retry", "2", url], { maxBuffer: 64 * 1024 * 1024 });
  const actual = sha256(data);
  if (actual !== source.sha256) {
    throw new Error(
      `checksum mismatch for ${check ? path.relative(ROOT, dest) : url}\n` +
        `  expected ${source.sha256}\n  actual   ${actual}`,
    );
  }
  if (!check) fs.writeFileSync(dest, data);
}
if (!fs.readFileSync(path.join(ROOT, "references.toml"), "utf8").includes(`rev = "${REV}"`)) {
  throw new Error(`tools/bundle/fetch.ts pins ${REV}, which references.toml does not name`);
}
console.log(`${SOURCES.length} bundled sources match ${REV.slice(0, 7)}`);
