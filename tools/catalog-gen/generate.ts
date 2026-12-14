/**
 * Generates the System Catalog tables in `crates/elmforge/src/catalog/generated.rs` (ADR 0008).
 *
 *   node tools/catalog-gen/generate.ts          # rewrite the checked-in output
 *   node tools/catalog-gen/generate.ts --check  # fail if the checked-in output is stale (run by tools/check.sh)
 *
 * Input is the declarative `crates/elmforge/catalog/system.catalog`; its header documents the format. The output
 * is static data plus an `OperatorName` enum, so lowering matches every operator exhaustively. It is formatted with
 * the workspace's pinned `rustfmt`, so it is byte-for-byte reproducible.
 */
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "../..");
const IN = path.join(ROOT, "crates/elmforge/catalog/system.catalog");
const OUT = path.join(ROOT, "crates/elmforge/src/catalog/generated.rs");

const TYPE_PARAMETER = "T";

interface NamedType {
  name: string;
  kind: "simple" | "class";
  base: string | null;
}

interface Operator {
  name: string;
  /** How `T` binds: `null` for a non-generic overload. */
  generic: "symmetric" | "first" | "tuple" | "class" | "choice" | null;
  params: string[];
  result: string;
  /** The Language Version that introduced the overload (ADR 0010). */
  since: Version;
  line: number;
}

type Version = "1.5" | "2.0";

interface Conversion {
  operator: string;
  /** Whether resolution applies it, or only `convert … to <type>`. */
  implicit: boolean;
  from: string;
  to: string;
  line: number;
}

function fail(line: number, message: string): never {
  throw new Error(`${path.relative(ROOT, IN)}:${line}: ${message}`);
}

function parse(text: string): { types: NamedType[]; operators: Operator[]; conversions: Conversion[] } {
  const types: NamedType[] = [];
  const operators: Operator[] = [];
  const conversions: Conversion[] = [];
  text.split("\n").forEach((raw, index) => {
    const line = index + 1;
    const content = raw.replace(/#.*/, "").trim();
    if (content === "") return;
    let match: RegExpMatchArray | null;
    if ((match = content.match(/^type (\w+) (simple|class)(?: : (\w+))?$/))) {
      types.push({ name: match[1], kind: match[2] as NamedType["kind"], base: match[3] ?? null });
    } else if (
      (match = content.match(/^operator (\w+)(<T( first| tuple| class| choice)?>)?\(([\w<>, ]*)\) ([\w<>]+)(?: since (1\.5|2\.0))?$/))
    ) {
      const params = match[4].trim() === "" ? [] : match[4].split(",").map((p) => p.trim());
      const generic =
        match[2] === undefined ? null : match[3] === undefined ? "symmetric" : (match[3].trim() as "first" | "tuple" | "class" | "choice");
      const since = (match[6] ?? "1.5") as Version;
      operators.push({ name: match[1], generic, params, result: match[5], since, line });
    } else if ((match = content.match(/^(conversion|explicit) (\w+)\((\w+)\) (\w+)$/))) {
      conversions.push({ operator: match[2], implicit: match[1] === "conversion", from: match[3], to: match[4], line });
    } else {
      fail(line, `cannot read \`${content}\``);
    }
  });
  return { types, operators, conversions };
}

function validate(types: NamedType[], operators: Operator[], conversions: Conversion[]): void {
  const names = new Set<string>();
  types.forEach((type, index) => {
    if (names.has(type.name)) throw new Error(`type ${type.name} is declared twice`);
    if (type.name === TYPE_PARAMETER) throw new Error(`\`${TYPE_PARAMETER}\` is reserved for the type parameter`);
    if (index === 0 && (type.name !== "Any" || type.base !== null)) throw new Error("the first type must be `Any`");
    if (index > 0 && (type.base === null || !names.has(type.base))) {
      throw new Error(`type ${type.name} needs a base declared before it`);
    }
    names.add(type.name);
  });
  for (const op of operators) {
    for (const ref of [...op.params, op.result]) {
      const inner = innermost(ref);
      if (inner === TYPE_PARAMETER ? !op.generic : !names.has(inner)) fail(op.line, `unknown type \`${ref}\``);
    }
    if (op.generic && !op.params.some((p) => innermost(p) === TYPE_PARAMETER)) {
      fail(op.line, "a generic operator must take `T`");
    }
    const twin = operators.find((o) => o !== op && o.name === op.name && o.generic === op.generic && o.params.join() === op.params.join());
    if (twin) fail(op.line, `${op.name}(${op.params.join(", ")}) is declared twice`);
  }
  for (const conversion of conversions) {
    if (conversions.some((c) => c !== conversion && c.from === conversion.from && c.to === conversion.to)) {
      fail(conversion.line, `a conversion from ${conversion.from} to ${conversion.to} is declared twice`);
    }
    const operator = operators.find(
      (o) => o.name === conversion.operator && !o.generic && o.params.join() === conversion.from,
    );
    if (!operator || operator.result !== conversion.to) {
      fail(conversion.line, `no operator ${conversion.operator}(${conversion.from}) ${conversion.to} to convert with`);
    }
    // Conversions carry no version, so they apply under every Language Version.
    if (operator.since !== "1.5") fail(conversion.line, `${conversion.operator} is not in every Language Version`);
  }
}

/** `X` for `List<X>`, otherwise `null`. `X` may itself be a list or an interval. */
function listElement(ref: string): string | null {
  return ref.match(/^List<([\w<>]+)>$/)?.[1] ?? null;
}

/** `X` for `Interval<X>`, otherwise `null`. */
function intervalPoint(ref: string): string | null {
  return ref.match(/^Interval<([\w<>]+)>$/)?.[1] ?? null;
}

/** The named type or `T` inside any number of `List<…>` and `Interval<…>`. */
function innermost(ref: string): string {
  const inner = listElement(ref) ?? intervalPoint(ref);
  return inner === null ? ref : innermost(inner);
}

function constName(name: string): string {
  return name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toUpperCase();
}

function generate(): string {
  const { types, operators, conversions } = parse(fs.readFileSync(IN, "utf8"));
  validate(types, operators, conversions);
  const typeRef = (name: string) => `TypeId::${constName(name)}`;
  const param = (name: string): string => {
    const element = listElement(name);
    if (element !== null) return `Param::List(&${param(element)})`;
    const point = intervalPoint(name);
    if (point !== null) return `Param::Interval(&${param(point)})`;
    return name === TYPE_PARAMETER ? "Param::T" : `Param::Type(${typeRef(name)})`;
  };
  const generic = (op: Operator) =>
    ({ symmetric: "Generic::Symmetric", first: "Generic::FirstOperand", tuple: "Generic::Tuple", class: "Generic::Class", choice: "Generic::Choice" })[
      op.generic ?? "none"
    ] ?? "Generic::No";
  // Overloads are grouped by name, in first-declaration order, so each name's overloads are one slice.
  const opNames = [...new Set(operators.map((o) => o.name))];
  const grouped = opNames.flatMap((name) => operators.filter((o) => o.name === name));
  const out: string[] = [
    "// @generated by tools/catalog-gen/generate.ts from crates/elmforge/catalog/system.catalog. Do not edit.",
    "",
    "use super::{Conversion, Generic, Kind, NamedType, Operator, Param};",
    "use crate::LanguageVersion;",
    "use crate::types::TypeId;",
    "",
    "impl TypeId {",
    ...types.map((type, index) => `    pub(crate) const ${constName(type.name)}: Self = Self::named(${index});`),
    "}",
    "",
    `pub(super) static NAMED_TYPES: [NamedType; ${types.length}] = [`,
    ...types.map(
      (type) =>
        `    NamedType { name: ${JSON.stringify(type.name)}, kind: Kind::${type.kind === "simple" ? "Simple" : "Class"}, ` +
        `base: ${type.base === null ? "None" : `Some(${typeRef(type.base)})`} },`,
    ),
    "];",
    "",
    "/// Every System operator, by the ELM node it lowers to.",
    "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
    "pub(crate) enum OperatorName {",
    ...opNames.map((name) => `    ${name},`),
    "}",
    "",
    "impl OperatorName {",
    "    #[expect(clippy::too_many_lines, reason = \"one arm per System operator\")]",
    "    pub(crate) fn as_str(self) -> &'static str {",
    "        match self {",
    ...opNames.map((name) => `            Self::${name} => ${JSON.stringify(name)},`),
    "        }",
    "    }",
    "}",
    "",
    "/// Every overload, grouped by name.",
    `pub(super) static OPERATORS: [Operator; ${grouped.length}] = [`,
    ...grouped.map(
      (op) =>
        `    Operator { name: OperatorName::${op.name}, generic: ${generic(op)}, ` +
        `params: &[${op.params.map(param).join(", ")}], result: ${param(op.result)}, ` +
        `since: LanguageVersion::${op.since === "1.5" ? "V1_5" : "V2_0"} },`,
    ),
    "];",
    "",
    `pub(super) static CONVERSIONS: [Conversion; ${conversions.length}] = [`,
    ...conversions.map(
      (c) =>
        `    Conversion { operator: OperatorName::${c.operator}, implicit: ${c.implicit}, ` +
        `from: ${typeRef(c.from)}, to: ${typeRef(c.to)} },`,
    ),
    "];",
    "",
  ];
  return rustfmt(out.join("\n"));
}

function rustfmt(src: string): string {
  return execFileSync("rustfmt", ["--edition", "2024", "--config-path", path.join(ROOT, "rustfmt.toml")], {
    cwd: ROOT,
    input: src,
    encoding: "utf8",
  });
}

const check = process.argv.includes("--check");
const generated = generate();
if (check) {
  const current = fs.existsSync(OUT) ? fs.readFileSync(OUT, "utf8") : "";
  if (current !== generated) {
    console.error(
      `${path.relative(ROOT, OUT)} is stale; run \`node tools/catalog-gen/generate.ts\` and commit the result.`,
    );
    process.exit(1);
  }
} else {
  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, generated);
  console.log(`wrote ${path.relative(ROOT, OUT)}`);
}
