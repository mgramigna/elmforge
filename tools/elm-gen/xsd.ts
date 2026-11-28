/**
 * Reads the subset of XML Schema the ELM XSDs use into a flat schema model: named complex types
 * with single `complexContent/extension` inheritance, sequences of elements, attributes,
 * enumerated simple types, and anonymous complex types nested in elements. Anything else is an
 * error, so a schema change that needs new generator support fails loudly.
 */
import * as fs from "node:fs";
import * as path from "node:path";
import { parseXml, type XmlElement } from "./xml.ts";

export const XS = "http://www.w3.org/2001/XMLSchema";
export const ELM_NS = "urn:hl7-org:elm:r1";
export const ANNOTATIONS_NS = "urn:hl7-org:cql-annotations:r1";

/** Language Version a type or field first appears in. */
export type Since = "1.5" | "2.0";

export type TypeRef =
  | { kind: "primitive"; name: string }
  /** A named simple or complex type in an ELM namespace. */
  | { kind: "named"; name: string }
  /** An anonymous complex type declared inline on an element. */
  | { kind: "anonymous"; type: ComplexType };

export interface Attribute {
  name: string;
  type: TypeRef;
  required: boolean;
  /** XSD default; recorded for docs only, since the translator writes defaults only when set. */
  default?: string;
  doc?: string;
  since: Since;
}

export interface Element {
  name: string;
  type: TypeRef;
  min: number;
  /** `Infinity` for `unbounded`. */
  max: number;
  doc?: string;
  since: Since;
}

export interface ComplexType {
  name: string;
  namespace: string;
  abstract: boolean;
  mixed: boolean;
  base?: string;
  attributes: Attribute[];
  elements: Element[];
  doc?: string;
  since: Since;
}

export interface SimpleType {
  name: string;
  namespace: string;
  values: { value: string; doc?: string }[];
  doc?: string;
  since: Since;
}

export interface Schema {
  complexTypes: ComplexType[];
  simpleTypes: SimpleType[];
  /** Top-level element declarations: the document roots. */
  roots: { name: string; type: string }[];
}

/** Reads `files` (relative to `dir`) as one schema. Include/import references are not followed. */
export function readSchema(dir: string, files: string[]): Schema {
  const schema: Schema = { complexTypes: [], simpleTypes: [], roots: [] };
  for (const file of files) {
    const full = path.join(dir, file);
    const root = parseXml(fs.readFileSync(full, "utf8"), full);
    new SchemaReader(root, file, schema).read();
  }
  return schema;
}

class SchemaReader {
  private readonly prefixes = new Map<string, string>();
  private readonly targetNamespace: string;
  private readonly root: XmlElement;
  private readonly file: string;
  private readonly schema: Schema;

  constructor(root: XmlElement, file: string, schema: Schema) {
    this.root = root;
    this.file = file;
    this.schema = schema;
    for (const [k, v] of Object.entries(root.attrs)) {
      if (k === "xmlns") this.prefixes.set("", v);
      else if (k.startsWith("xmlns:")) this.prefixes.set(k.slice(6), v);
    }
    this.targetNamespace = root.attrs.targetNamespace ?? this.fail(root, "no targetNamespace");
    if (this.xsName(root) !== "schema") this.fail(root, "root is not xs:schema");
  }

  read(): void {
    for (const child of this.root.children) {
      switch (this.xsName(child)) {
        case "annotation":
        case "include":
        case "import":
          break;
        case "complexType":
          this.schema.complexTypes.push(this.complexType(child, child.attrs.name));
          break;
        case "simpleType":
          this.schema.simpleTypes.push(this.simpleType(child));
          break;
        case "element": {
          const ref = this.resolve(child, child.attrs.type ?? this.fail(child, "root without type"));
          if (ref.kind !== "named") this.fail(child, "root of a non-ELM type");
          this.schema.roots.push({ name: child.attrs.name, type: ref.name });
          break;
        }
        default:
          this.fail(child, `unsupported top-level <${child.name}>`);
      }
    }
  }

  private fail(el: XmlElement, msg: string): never {
    throw new Error(`${this.file}: <${el.name} ${JSON.stringify(el.attrs)}>: ${msg}`);
  }

  /** The local name of an `xs:` element, or a failure if it is in another namespace. */
  private xsName(el: XmlElement): string {
    const [prefix, local] = el.name.includes(":") ? el.name.split(":") : ["", el.name];
    if (this.prefixes.get(prefix) !== XS) this.fail(el, "not an XML Schema element");
    return local;
  }

  private resolve(el: XmlElement, qname: string): TypeRef {
    const [prefix, local] = qname.includes(":") ? qname.split(":") : ["", qname];
    const ns = this.prefixes.get(prefix) ?? this.fail(el, `unknown prefix in ${qname}`);
    if (ns === XS) return { kind: "primitive", name: local };
    if (ns !== ELM_NS && ns !== ANNOTATIONS_NS) this.fail(el, `unsupported namespace ${ns}`);
    return { kind: "named", name: local };
  }

  private doc(el: XmlElement): string | undefined {
    const ann = el.children.find((c) => this.xsName(c) === "annotation");
    if (!ann) return undefined;
    const parts = ann.children
      .filter((c) => this.xsName(c) === "documentation")
      .map((c) => c.text.trim())
      .filter((t) => t.length > 0);
    return parts.length ? parts.join("\n\n") : undefined;
  }

  private complexType(el: XmlElement, name: string): ComplexType {
    const type: ComplexType = {
      name,
      namespace: this.targetNamespace,
      abstract: el.attrs.abstract === "true",
      mixed: el.attrs.mixed === "true",
      attributes: [],
      elements: [],
      doc: this.doc(el),
      since: "1.5",
    };
    for (const child of el.children) {
      switch (this.xsName(child)) {
        case "annotation":
          break;
        case "complexContent":
          this.complexContent(child, type);
          break;
        case "sequence":
          this.sequence(child, type);
          break;
        case "attribute":
          type.attributes.push(this.attribute(child));
          break;
        default:
          this.fail(child, "unsupported complexType content");
      }
    }
    return type;
  }

  private complexContent(el: XmlElement, type: ComplexType): void {
    for (const child of el.children) {
      const kind = this.xsName(child);
      if (kind === "annotation") continue;
      if (kind === "extension") {
        const base = child.attrs.base ?? this.fail(child, "extension without base");
        const ref = this.resolve(child, base);
        if (ref.kind !== "named") this.fail(child, "extension of a non-ELM type");
        type.base = ref.name;
      } else if (kind === "restriction") {
        // Only `Narrative` restricts `xs:anyType`; it has no ELM base type.
        if (child.attrs.base !== "xs:anyType") this.fail(child, "unsupported restriction");
      } else {
        this.fail(child, "unsupported complexContent");
      }
      for (const part of child.children) {
        switch (this.xsName(part)) {
          case "annotation":
            break;
          case "sequence":
            this.sequence(part, type);
            break;
          case "attribute":
            type.attributes.push(this.attribute(part));
            break;
          default:
            this.fail(part, "unsupported extension content");
        }
      }
    }
  }

  private sequence(el: XmlElement, type: ComplexType): void {
    if (el.attrs.minOccurs || el.attrs.maxOccurs) this.fail(el, "sequence occurrence is unsupported");
    for (const child of el.children) {
      const kind = this.xsName(child);
      if (kind === "annotation") continue;
      if (kind !== "element") this.fail(child, "unsupported sequence content");
      type.elements.push(this.element(child, type.name));
    }
  }

  private element(el: XmlElement, owner: string): Element {
    const name = el.attrs.name ?? this.fail(el, "element without name");
    const min = el.attrs.minOccurs === undefined ? 1 : Number(el.attrs.minOccurs);
    const maxAttr = el.attrs.maxOccurs ?? "1";
    const max = maxAttr === "unbounded" ? Infinity : Number(maxAttr);
    let type: TypeRef;
    if (el.attrs.type) {
      type = this.resolve(el, el.attrs.type);
    } else {
      const inline = el.children.find((c) => this.xsName(c) === "complexType");
      if (!inline) this.fail(el, "element without type");
      type = { kind: "anonymous", type: this.complexType(inline!, owner + upperFirst(name)) };
    }
    return { name, type, min, max, doc: this.doc(el), since: "1.5" };
  }

  private attribute(el: XmlElement): Attribute {
    const name = el.attrs.name ?? this.fail(el, "attribute without name");
    const typeName = el.attrs.type ?? this.fail(el, "attribute without type");
    return {
      name,
      type: this.resolve(el, typeName),
      required: el.attrs.use === "required",
      default: el.attrs.default,
      doc: this.doc(el),
      since: "1.5",
    };
  }

  private simpleType(el: XmlElement): SimpleType {
    const restriction = el.children.find((c) => this.xsName(c) === "restriction");
    if (!restriction) this.fail(el, "simpleType without restriction");
    const values = restriction!.children
      .filter((c) => this.xsName(c) === "enumeration")
      .map((c) => ({ value: c.attrs.value, doc: this.doc(c) }));
    if (values.length === 0) this.fail(el, "simpleType is not an enumeration");
    return {
      name: el.attrs.name ?? this.fail(el, "simpleType without name"),
      namespace: this.targetNamespace,
      values,
      doc: this.doc(el),
      since: "1.5",
    };
  }
}

export function upperFirst(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}
