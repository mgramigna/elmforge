/**
 * Generates the ELM wire types in `crates/elmforge-elm/src/generated.rs` (ADR 0005).
 *
 *   node tools/elm-gen/generate.ts          # rewrite the checked-in output
 *   node tools/elm-gen/generate.ts --check  # fail if the checked-in output is stale (run by tools/check.sh)
 *
 * Input is the Reference Translator's vendored XSDs (`tools/elm-gen/xsd/`, Apache-2.0) plus the hand-kept 2.0
 * overlay (`overlay-2.0.ts`). The output mirrors the translator's JSON writer (its `XsdKotlinGenTask.kt`):
 *
 * - every concrete type is a struct holding all inherited fields: attributes root→leaf, then elements root→leaf,
 *   which is the translator's key order;
 * - an abstract type used as a field type becomes a `#[serde(tag = "type")]` enum over all its concrete transitive
 *   subtypes, because the translator tags every node whose class is a subtype of the declared one;
 * - a concrete type with subtypes used as a field type becomes an `Any…` enum: the type itself is written untagged
 *   and its subtypes tagged;
 * - optional or XSD-defaulted fields are `Option`s skipped when `None`; repeated fields are `Vec`s, always written;
 *   fixed-size repeats (binary and ternary operands) are arrays; `Box` sits only on recursive edges.
 *
 * The output is formatted with the workspace's pinned `rustfmt`, so it is byte-for-byte reproducible.
 */
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { additions, types as overlayTypes } from "./overlay-2.0.ts";
import { readSchema, upperFirst, type Attribute, type ComplexType, type Element, type Since, type TypeRef } from "./xsd.ts";

const ROOT = path.resolve(import.meta.dirname, "../..");
const XSD_DIR = path.join(import.meta.dirname, "xsd");
const XSD_FILES = ["expression.xsd", "clinicalexpression.xsd", "library.xsd", "cqlannotations.xsd"];
const OUT = path.join(ROOT, "crates/elmforge-elm/src/generated.rs");

/** Schema types with hand-written Rust: `Narrative` is the one mixed-content type. */
const HAND_WRITTEN: Record<string, string> = { Narrative: "Narrative" };

const PRIMITIVES: Record<string, string> = {
  string: "String",
  anyURI: "String",
  anySimpleType: "String",
  boolean: "bool",
  int: "i32",
  decimal: "Decimal",
  QName: "QName",
};

const RUST_KEYWORDS = new Set(
  "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while abstract become box do final gen macro override priv try typeof unsized virtual yield".split(
    " ",
  ),
);
/** Names the generated module uses unqualified; an ELM type with one of these names would shadow it. */
const RESERVED = new Set(
  "Option Some None Result Ok Err Box String Vec Self Serialize Deserialize Debug Clone PartialEq Eq Decimal QName LanguageVersion MinVersion".split(
    " ",
  ),
);

// ---------------------------------------------------------------------------------------------------------------
// Schema model

interface Model {
  types: Map<string, ComplexType>;
  /** Declaration order, anonymous types right after their owner. */
  order: string[];
  simpleTypes: ReturnType<typeof readSchema>["simpleTypes"];
  subtypes: Map<string, string[]>;
}

function loadModel(): Model {
  const schema = readSchema(XSD_DIR, XSD_FILES);
  const types = new Map<string, ComplexType>();
  const order: string[] = [];
  const add = (ct: ComplexType) => {
    if (types.has(ct.name)) throw new Error(`duplicate type ${ct.name}`);
    types.set(ct.name, ct);
    order.push(ct.name);
    for (const e of ct.elements) if (e.type.kind === "anonymous") add(e.type.type);
  };
  schema.complexTypes.forEach(add);
  overlayTypes.forEach(add);

  for (const a of additions) {
    const ct = types.get(a.type) ?? fail(`overlay adds to unknown type ${a.type}`);
    if ("attribute" in a.field) insert(ct.attributes, a.field.attribute, a.after, ct.name);
    else {
      insert(ct.elements, a.field.element, a.after, ct.name);
      if (a.field.element.type.kind === "anonymous") {
        const anon = a.field.element.type.type;
        if (types.has(anon.name)) fail(`duplicate type ${anon.name}`);
        types.set(anon.name, anon);
        order.splice(order.indexOf(ct.name) + 1, 0, anon.name);
      }
    }
  }

  const subtypes = new Map<string, string[]>();
  for (const name of order) {
    const base = types.get(name)!.base;
    if (base === undefined) continue;
    if (!types.has(base)) fail(`${name} extends unknown type ${base}`);
    subtypes.set(base, [...(subtypes.get(base) ?? []), name]);
  }
  for (const name of [...order, ...schema.simpleTypes.map((s) => s.name)]) {
    if (RESERVED.has(name)) fail(`ELM type ${name} collides with a name the generated code uses`);
  }
  return { types, order, simpleTypes: schema.simpleTypes, subtypes };
}

function insert<T extends { name: string }>(list: T[], item: T, after: string | undefined, owner: string): void {
  if (list.some((x) => x.name === item.name)) fail(`overlay re-adds ${owner}.${item.name}`);
  if (after === undefined) {
    list.push(item);
    return;
  }
  const i = list.findIndex((x) => x.name === after);
  if (i < 0) fail(`overlay inserts after unknown ${owner}.${after}`);
  list.splice(i + 1, 0, item);
}

function fail(msg: string): never {
  throw new Error(msg);
}

function ancestry(m: Model, name: string): ComplexType[] {
  const chain: ComplexType[] = [];
  for (let t: ComplexType | undefined = m.types.get(name); t; t = t.base ? m.types.get(t.base) : undefined) chain.unshift(t);
  return chain;
}

function concreteDescendants(m: Model, name: string): string[] {
  const out: string[] = [];
  const walk = (n: string) => {
    for (const s of m.subtypes.get(n) ?? []) {
      if (!m.types.get(s)!.abstract) out.push(s);
      walk(s);
    }
  };
  walk(name);
  return out;
}

interface Field {
  kind: "attribute" | "element";
  name: string;
  type: TypeRef;
  /** `T`, `Option<T>`, `Vec<T>`, or `[T; n]`. */
  shape: "one" | "option" | "vec" | { array: number };
  doc?: string;
  default?: string;
  since: Since;
}

function fields(m: Model, name: string): Field[] {
  const chain = ancestry(m, name);
  const attrs = chain.flatMap((t) => t.attributes.map((a) => attributeField(a)));
  const elems = chain.flatMap((t) => t.elements.map((e) => elementField(e)));
  return [...attrs, ...elems];
}

function attributeField(a: Attribute): Field {
  const shape = a.required && a.default === undefined ? "one" : "option";
  return { kind: "attribute", name: a.name, type: a.type, shape, doc: a.doc, default: a.default, since: a.since };
}

function elementField(e: Element): Field {
  let shape: Field["shape"];
  if (e.max === 1) shape = e.min === 1 ? "one" : "option";
  else if (e.min === e.max) shape = { array: e.max };
  else shape = "vec";
  return { kind: "element", name: e.name, type: e.type, shape, doc: e.doc, since: e.since };
}

// ---------------------------------------------------------------------------------------------------------------
// Rust shapes

/** What a schema type name becomes when it is a field's type. */
type Slot = { kind: "struct"; rust: string } | { kind: "tagged"; rust: string } | { kind: "any"; rust: string };

function slotFor(m: Model, name: string): Slot {
  if (HAND_WRITTEN[name]) return { kind: "struct", rust: HAND_WRITTEN[name] };
  const t = m.types.get(name);
  if (!t) return { kind: "struct", rust: name }; // a simple type (enum)
  if (t.abstract) return { kind: "tagged", rust: name };
  if (concreteDescendants(m, name).length > 0) return { kind: "any", rust: `Any${name}` };
  return { kind: "struct", rust: name };
}

interface Plan {
  structs: string[];
  /** Enums by Rust name, mapping to the schema type they cover. */
  enums: Map<string, { base: string; kind: "tagged" | "any" }>;
  /** `owner.field` keys of struct fields that need a `Box`. */
  boxed: Set<string>;
}

function plan(m: Model): Plan {
  const structs = m.order.filter((n) => !m.types.get(n)!.abstract && !HAND_WRITTEN[n]);
  const enums = new Map<string, { base: string; kind: "tagged" | "any" }>();
  for (const s of structs) {
    for (const f of fields(m, s)) {
      if (f.type.kind !== "named") continue;
      const slot = slotFor(m, f.type.name);
      if (slot.kind !== "struct") enums.set(slot.rust, { base: f.type.name, kind: slot.kind });
    }
  }

  // A field is a recursive edge when its type can reach back to the struct holding it. `Vec` is already
  // indirection, so only the other recursive fields get a `Box`. Every cycle crosses a struct field, since enums
  // only point at their variants, so this leaves no infinitely sized type.
  const edges = new Map<string, { to: string; field?: string; vec?: boolean }[]>();
  for (const s of structs) {
    const out: { to: string; field: string; vec: boolean }[] = [];
    for (const f of fields(m, s)) {
      const to = fieldTypeNode(m, f.type);
      if (to !== undefined) out.push({ to, field: f.name, vec: f.shape === "vec" });
    }
    edges.set(s, out);
  }
  for (const [rust, e] of enums) edges.set(rust, variants(m, e.base, e.kind).map((v) => ({ to: v })));
  const scc = stronglyConnected(edges);
  const boxed = new Set<string>();
  for (const s of structs) {
    for (const e of edges.get(s)!) if (!e.vec && scc.get(e.to) === scc.get(s)) boxed.add(`${s}.${e.field}`);
  }
  return { structs, enums, boxed };
}

function fieldTypeNode(m: Model, t: TypeRef): string | undefined {
  if (t.kind === "anonymous") return t.type.name;
  if (t.kind === "primitive" || !m.types.has(t.name) || HAND_WRITTEN[t.name]) return undefined;
  return slotFor(m, t.name).rust;
}

function variants(m: Model, base: string, kind: "tagged" | "any"): string[] {
  return kind === "any" ? [base, ...concreteDescendants(m, base)] : concreteDescendants(m, base);
}

function stronglyConnected(edges: Map<string, { to: string }[]>): Map<string, number> {
  // Tarjan's algorithm, iterative to keep deep schemas off the JS stack.
  const index = new Map<string, number>();
  const low = new Map<string, number>();
  const comp = new Map<string, number>();
  const stack: string[] = [];
  const onStack = new Set<string>();
  let next = 0;
  let compCount = 0;
  for (const start of edges.keys()) {
    if (index.has(start)) continue;
    const work: { node: string; i: number }[] = [{ node: start, i: 0 }];
    index.set(start, next);
    low.set(start, next++);
    stack.push(start);
    onStack.add(start);
    while (work.length) {
      const top = work[work.length - 1];
      const out = edges.get(top.node) ?? [];
      if (top.i < out.length) {
        const to = out[top.i++].to;
        if (!index.has(to)) {
          index.set(to, next);
          low.set(to, next++);
          stack.push(to);
          onStack.add(to);
          work.push({ node: to, i: 0 });
        } else if (onStack.has(to)) {
          low.set(top.node, Math.min(low.get(top.node)!, index.get(to)!));
        }
        continue;
      }
      work.pop();
      if (work.length) {
        const parent = work[work.length - 1].node;
        low.set(parent, Math.min(low.get(parent)!, low.get(top.node)!));
      }
      if (low.get(top.node) === index.get(top.node)) {
        for (;;) {
          const n = stack.pop()!;
          onStack.delete(n);
          comp.set(n, compCount);
          if (n === top.node) break;
        }
        compCount++;
      }
    }
  }
  return comp;
}

// ---------------------------------------------------------------------------------------------------------------
// Rust emission

function snake(name: string): string {
  return name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/([A-Z])([A-Z][a-z])/g, "$1_$2").toLowerCase();
}

/** serde's `rename_all = "camelCase"` applied to a snake_case field name. */
function serdeCamel(snakeName: string): string {
  return snakeName.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase());
}

function fieldIdent(name: string): string {
  const s = snake(name);
  return RUST_KEYWORDS.has(s) ? `r#${s}` : s;
}

function variantIdent(value: string): string {
  return value
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean)
    .map(upperFirst)
    .join("");
}

/** Schema prose as rustdoc: whitespace collapsed, identifiers in backticks, Markdown/HTML escaped, URLs linked. */
function docLines(doc: string | undefined, indent: string): string[] {
  if (!doc) return [];
  const paragraphs = doc
    .split(/\n\s*\n/)
    .map((p) => p.replace(/\s+/g, " ").trim().split(" ").map(docWord).join(" "))
    .filter(Boolean);
  const out: string[] = [];
  paragraphs.forEach((p, i) => {
    if (i > 0) out.push(`${indent}///`);
    out.push(`${indent}/// ${p}`);
  });
  return out;
}

function docWord(word: string): string {
  if (word.includes("`")) return word; // already code
  if (/^\[[^\]]+\]\(https?:[^)]+\)[.,;]*$/.test(word)) return word; // already a Markdown link
  const call = /^([("']*)(\w+\(\))(.*)$/.exec(word);
  if (call) return `${call[1]}\`${call[2]}\`${call[3]}`;
  if (/^https?:\/\//.test(word)) {
    const [, url, tail] = /^(.*?)([).,;]*)$/.exec(word)!;
    return `<${url}>${tail}`;
  }
  const [, lead, core, tail] = /^([("']*)(.*?)([)"'.,;:!?]*)$/.exec(word)!;
  // camelCase, PascalCase with an inner capital, snake_case, generics, and calls read as code.
  if (/[a-z][A-Z]|[A-Z]{2}[a-z]|\w_\w|[<>]|\(\)|::/.test(core)) return `${lead}\`${core}\`${tail}`;
  return word.replace(/[\\[\]*_<>]/g, (c) => ({ "<": "&lt;", ">": "&gt;" })[c] ?? `\\${c}`);
}

function sinceDoc(since: Since, indent: string, docBefore: boolean): string[] {
  if (since !== "2.0") return [];
  return [...(docBefore ? [`${indent}///`] : []), `${indent}/// Since CQL 2.0 (trial use).`];
}

function rustType(m: Model, p: Plan, owner: string, f: Field): string {
  let inner: string;
  if (f.type.kind === "primitive") inner = PRIMITIVES[f.type.name] ?? fail(`unsupported primitive xs:${f.type.name}`);
  else if (f.type.kind === "anonymous") inner = f.type.type.name;
  else inner = slotFor(m, f.type.name).rust;
  const boxed = p.boxed.has(`${owner}.${f.name}`);
  const shape = f.shape;
  if (shape === "vec") return `Vec<${inner}>`;
  if (typeof shape === "object") return boxed ? `Box<[${inner}; ${shape.array}]>` : `[${inner}; ${shape.array}]`;
  const one = boxed ? `Box<${inner}>` : inner;
  return shape === "option" ? `Option<${one}>` : one;
}

function emitStruct(m: Model, p: Plan, name: string, out: string[]): void {
  const t = m.types.get(name)!;
  const fs = fields(m, name);
  out.push(...docLines(t.doc, ""), ...sinceDoc(t.since, "", !!t.doc));
  out.push("#[derive(Debug, Clone, PartialEq, Eq, Serialize)]");
  out.push('#[cfg_attr(feature = "deserialize", derive(serde::Deserialize))]');
  if (fs.length) out.push('#[serde(rename_all = "camelCase")]');
  out.push(`pub struct ${name} {`);
  for (const f of fs) {
    const doc = docLines(f.doc, "    ");
    if (f.default !== undefined) {
      if (doc.length) doc.push("    ///");
      doc.push(
        `    /// Schema default \`${f.default}\`. \`None\` leaves the attribute out, as the translator does unless it set the value explicitly.`,
      );
    }
    // A 2.0 type's marker covers its fields; only fields added to 1.5 types get their own.
    out.push(...doc, ...(t.since === "2.0" ? [] : sinceDoc(f.since, "    ", doc.length > 0)));
    const ident = fieldIdent(f.name);
    const attrs: string[] = [];
    if (serdeCamel(ident.replace(/^r#/, "")) !== f.name) attrs.push(`rename = "${f.name}"`);
    if (f.shape === "option") attrs.push('skip_serializing_if = "Option::is_none"');
    if (f.shape === "vec") attrs.push("default");
    if (attrs.length) out.push(`    #[serde(${attrs.join(", ")})]`);
    out.push(`    pub ${ident}: ${rustType(m, p, name, f)},`);
  }
  out.push("}", "");
}

function emitMinVersion(m: Model, name: string, out: string[], plain: string[]): void {
  const t = m.types.get(name)!;
  if (t.since === "2.0") {
    out.push(`impl MinVersion for ${name} {`, "    fn min_version(&self) -> LanguageVersion {", "        LanguageVersion::V2_0", "    }", "}", "");
    return;
  }
  const gated = fields(m, name).filter((f) => f.since === "2.0");
  if (!gated.length) {
    plain.push(name);
    return;
  }
  const tests = gated.map((f) => {
    const id = `self.${fieldIdent(f.name)}`;
    if (f.shape === "option") return `${id}.is_some()`;
    if (f.shape === "vec") return `!${id}.is_empty()`;
    return fail(`2.0 field ${name}.${f.name} on a 1.5 type must be optional`);
  });
  out.push(
    `impl MinVersion for ${name} {`,
    "    fn min_version(&self) -> LanguageVersion {",
    `        if ${tests.join(" || ")} {`,
    "            LanguageVersion::V2_0",
    "        } else {",
    "            LanguageVersion::V1_5",
    "        }",
    "    }",
    "}",
    "",
  );
}

function emitEnum(m: Model, rust: string, base: string, kind: "tagged" | "any", out: string[]): void {
  const t = m.types.get(base)!;
  const vs = variants(m, base, kind);
  const lead =
    kind === "tagged"
      ? `Any concrete \`${base}\`. Serialized with a \`type\` key naming the variant.`
      : `\`${base}\` itself or any of its subtypes. \`${base}\` itself is serialized without a \`type\` key, subtypes with one.`;
  out.push(`/// ${lead}`);
  if (t.doc) out.push("///", ...docLines(t.doc, ""));
  out.push(...sinceDoc(t.since, "", true));
  if (kind === "tagged") {
    out.push("#[derive(Debug, Clone, PartialEq, Eq, Serialize)]", '#[serde(tag = "type")]');
  } else {
    out.push("#[derive(Debug, Clone, PartialEq, Eq)]");
  }
  out.push(`pub enum ${rust} {`);
  for (const v of vs) out.push(`    ${v}(${v}),`);
  out.push("}", "");

  if (kind === "any") {
    const subs = vs.slice(1);
    out.push(
      `impl Serialize for ${rust} {`,
      "    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {",
      "        #[derive(Serialize)]",
      '        #[serde(tag = "type")]',
      "        enum Tagged<'a> {",
      ...subs.map((v) => `            ${v}(&'a ${v}),`),
      "        }",
      "        match self {",
      `            Self::${base}(v) => v.serialize(serializer),`,
      ...subs.map((v) => `            Self::${v}(v) => Tagged::${v}(v).serialize(serializer),`),
      "        }",
      "    }",
      "}",
      "",
    );
  }

  // One match arm per variant; only `Expression` has enough to pass clippy's 100-line limit.
  const long = vs.length > 85 ? ['    #[expect(clippy::too_many_lines, reason = "one match arm per variant")]'] : [];
  out.push(
    '#[cfg(feature = "deserialize")]',
    `impl<'de> serde::Deserialize<'de> for ${rust} {`,
    ...long,
    "    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {",
    `        const VARIANTS: &[&str] = &[${vs.map((v) => `"${v}"`).join(", ")}];`,
    "        let node = crate::de::Tagged::read(deserializer)?;",
    "        match node.tag() {",
    ...(kind === "any" ? [`            None => node.parse().map(Self::${base}),`] : []),
    ...vs.slice(kind === "any" ? 1 : 0).map((v) => `            Some("${v}") => node.parse().map(Self::${v}),`),
    "            tag => Err(crate::de::unknown(tag, VARIANTS)),",
    "        }",
    "    }",
    "}",
    "",
    `impl MinVersion for ${rust} {`,
    ...long,
    "    fn min_version(&self) -> LanguageVersion {",
    "        match self {",
    ...vs.map((v) => `            Self::${v}(v) => v.min_version(),`),
    "        }",
    "    }",
    "}",
    "",
  );
}

function emitSimpleType(st: Model["simpleTypes"][number], out: string[]): void {
  out.push(...docLines(st.doc, ""));
  out.push("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]");
  out.push('#[cfg_attr(feature = "deserialize", derive(serde::Deserialize))]');
  out.push(`pub enum ${st.name} {`);
  for (const v of st.values) {
    out.push(...docLines(v.doc, "    "));
    const ident = variantIdent(v.value);
    if (ident !== v.value) out.push(`    #[serde(rename = "${v.value}")]`);
    out.push(`    ${ident},`);
  }
  out.push("}", "");
}

/** Visit the whole wire tree without recursion. Skip branches that can never carry a version marker,
 * e.g. annotations and type specifiers. Compute that set from the overlay, not a second allowlist. */
function emitVersionCheck(m: Model, p: Plan, out: string[]): void {
  const gated = (s: string) => m.types.get(s)!.since === "2.0" || fields(m, s).some((f) => f.since === "2.0");
  const marked = new Set(p.structs.filter(gated));
  const children = (s: string) => fields(m, s).filter((f) => marked.has(fieldTypeNode(m, f.type) ?? ""));
  const slots = new Set<string>(["Library"]);
  let previous: number;
  do {
    previous = marked.size;
    for (const [name, e] of p.enums) {
      if (variants(m, e.base, e.kind).some((v) => marked.has(v))) marked.add(name);
    }
    for (const s of p.structs) {
      if (children(s).length) marked.add(s);
    }
  } while (marked.size !== previous);
  for (const s of p.structs) {
    for (const f of children(s)) slots.add(fieldTypeNode(m, f.type)!);
  }

  function visit(s: string): void {
    if (gated(s)) {
      out.push(`if node.min_version() > version { return Err("${s}"); }`);
    }
    for (const f of children(s)) {
      const slot = `Self::${fieldTypeNode(m, f.type)}`;
      const field = `node.${fieldIdent(f.name)}`;
      if (f.shape === "one") out.push(`pending.push(${slot}(&${field}));`);
      else if (f.shape === "option") out.push(`if let Some(child) = &${field} { pending.push(${slot}(child)); }`);
      else out.push(`pending.extend(${field}.iter().map(${slot}));`);
    }
  }

  out.push(
    "pub(crate) enum VersionNode<'a> {",
    ...[...slots].map((name) => `${name}(&'a ${name}),`),
    "}",
    "",
    "impl VersionNode<'_> {",
    '#[expect(clippy::too_many_lines, reason = "one arm per ELM slot and variant with versioned descendants")]',
    "pub(crate) fn check(self, version: LanguageVersion, pending: &mut Vec<Self>) -> Result<(), &'static str> {",
    "match self {",
  );
  const patterns = new Map<string, string[]>();
  for (const name of slots) {
    const e = p.enums.get(name);
    for (const v of e ? variants(m, e.base, e.kind) : [name]) {
      if (!marked.has(v)) continue;
      const pattern = e ? `Self::${name}(${name}::${v}(node))` : `Self::${name}(node)`;
      patterns.set(v, [...(patterns.get(v) ?? []), pattern]);
    }
  }
  for (const [name, pats] of patterns) {
    out.push(`${pats.join(" | ")} => {`);
    visit(name);
    out.push("}");
  }
  out.push("_ => {}", "}", "Ok(())", "}", "}", "");
}

function generate(): string {
  const m = loadModel();
  const p = plan(m);
  const out: string[] = [
    "// @generated by tools/elm-gen/generate.ts from the vendored translator XSDs in tools/elm-gen/xsd/ and the",
    "// 2.0 overlay in tools/elm-gen/overlay-2.0.ts. Do not edit; rerun `node tools/elm-gen/generate.ts`.",
    "",
    "use serde::Serialize;",
    "",
    "use crate::{Decimal, LanguageVersion, MinVersion, Narrative, QName};",
    "",
  ];
  const plain: string[] = [];
  for (const name of m.order) {
    const t = m.types.get(name)!;
    if (HAND_WRITTEN[name]) continue;
    if (t.abstract) {
      if (p.enums.has(name)) emitEnum(m, name, name, "tagged", out);
      continue;
    }
    emitStruct(m, p, name, out);
    emitMinVersion(m, name, out, plain);
    const any = `Any${name}`;
    if (p.enums.has(any)) emitEnum(m, any, name, "any", out);
  }
  for (const st of m.simpleTypes) emitSimpleType(st, out);
  out.push(
    "macro_rules! since_1_5 {",
    "    ($($name:ident),* $(,)?) => {",
    "        $(impl MinVersion for $name {",
    "            fn min_version(&self) -> LanguageVersion {",
    "                LanguageVersion::V1_5",
    "            }",
    "        })*",
    "    };",
    "}",
    "",
    `since_1_5!(${plain.join(", ")});`,
    "",
  );
  emitVersionCheck(m, p, out);
  return rustfmt(out.join("\n"));
}

function rustfmt(src: string): string {
  return execFileSync("rustfmt", ["--edition", "2024", "--config-path", path.join(ROOT, "rustfmt.toml")], {
    cwd: ROOT,
    input: src,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
}

const check = process.argv.includes("--check");
const generated = generate();
if (check) {
  const current = fs.existsSync(OUT) ? fs.readFileSync(OUT, "utf8") : "";
  if (current !== generated) {
    console.error(`${path.relative(ROOT, OUT)} is stale; run \`node tools/elm-gen/generate.ts\` and commit the result.`);
    process.exit(1);
  }
} else {
  fs.writeFileSync(OUT, generated);
  console.log(`wrote ${path.relative(ROOT, OUT)}`);
}
