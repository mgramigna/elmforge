/**
 * ELM additions in CQL 2.0 that the Reference Translator's v5.7.0 XSDs don't have, kept by hand.
 *
 * HL7's XSDs are never generator input (ADR 0005), so this file restates only structure: names, bases,
 * cardinalities, and field order, from the logical specification (`spec/v2.0.0/sections/04-logicalspecification/`)
 * checked against `spec/v2.0.0/elm/schema/`. Where the two disagree, the logical specification wins unless it is
 * itself inconsistent; each such case is noted at the entry. The published 2.0 `library.xsd` is also malformed in
 * places (an extension with no base, an element outside any sequence, a reference to a type that doesn't exist).
 *
 * Additions the translator already emits (`Search`, the retrieve filters, `includedIn`, `includeFrom`) come from the
 * vendored XSDs instead, and are not 2.0-gated: the translator writes them for 1.5 Libraries too.
 */
import type { Attribute, ComplexType, Element, TypeRef } from "./xsd.ts";
import { ELM_NS } from "./xsd.ts";

export interface Addition {
  /** The existing type that gains the field. */
  type: string;
  /** Insert after this attribute or element; append when absent. */
  after?: string;
  field: { attribute: Attribute } | { element: Element };
}

const prim = (name: string): TypeRef => ({ kind: "primitive", name });
const named = (name: string): TypeRef => ({ kind: "named", name });

function attr(name: string, type: TypeRef, opts: { required?: boolean; default?: string; doc?: string } = {}): Attribute {
  return { name, type, required: opts.required ?? false, default: opts.default, doc: opts.doc, since: "2.0" };
}

function elem(name: string, type: TypeRef, min: number, max: number, doc?: string): Element {
  return { name, type, min, max, doc, since: "2.0" };
}

function type(
  name: string,
  base: string | undefined,
  doc: string,
  fields: { attributes?: Attribute[]; elements?: Element[]; abstract?: boolean } = {},
): ComplexType {
  return {
    name,
    namespace: ELM_NS,
    abstract: fields.abstract ?? false,
    mixed: false,
    base,
    attributes: fields.attributes ?? [],
    elements: fields.elements ?? [],
    doc,
    since: "2.0",
  };
}

const typeSpecifier = named("TypeSpecifier");
const expression = named("Expression");

function membership(name: string, setKind: "codesystem" | "valueset", item: "code" | "codes", doc: string) {
  const ref = setKind === "codesystem" ? "CodeSystemRef" : "ValueSetRef";
  return type(name, "OperatorExpression", doc, {
    elements: [
      elem(setKind, named(ref), 0, 1),
      elem(`${setKind}Expression`, expression, 0, 1),
      elem(item, expression, 1, 1),
    ],
  });
}

function typeInfoElement(name: string, doc: string) {
  return type(name, "InfoDef", doc, {
    attributes: [attr("name", prim("string"), { required: true }), attr("prohibited", prim("boolean")), attr("oneBased", prim("boolean"))],
    elements: [elem("elementTypeSpecifier", typeSpecifier, 1, 1)],
  });
}

export const types: ComplexType[] = [
  type("Comparable", "BinaryExpression", "Returns true if both operands are comparable. (`04-logicalspecification#comparable`)"),
  type(
    "EquivalentContains",
    "BinaryExpression",
    "Returns true if the list or interval contains an element equivalent to the point. (`04-logicalspecification#equivalentcontains`)",
  ),
  type(
    "EquivalentIn",
    "BinaryExpression",
    "Returns true if the point is equivalent to an element of the list or interval. (`04-logicalspecification#equivalentin`)",
  ),
  membership("CodeSystemContains", "codesystem", "code", "Tests code system membership of one code. (`04-logicalspecification#codesystemcontains`)"),
  membership("CodeSystemContainsAny", "codesystem", "codes", "Tests code system membership of any of several codes. (`04-logicalspecification#codesystemcontainsany`)"),
  membership("ValueSetContains", "valueset", "code", "Tests value set membership of one code. (`04-logicalspecification#valuesetcontains`)"),
  // The 2.0 XSD lists `codes` first; the logical specification and the three sibling operators put it last.
  membership("ValueSetContainsAny", "valueset", "codes", "Tests value set membership of any of several codes. (`04-logicalspecification#valuesetcontainsany`)"),

  // The logical specification gives `DirectiveDef : Element` with `name`/`version`; the developer's guide (a
  // directive is "an identifier, followed by an optional string value") and the XSD give `identifier`/`value`.
  // Keep the Element base from the former and the fields from the latter two.
  type("DirectiveDef", "Element", "A library directive: an identifier and an optional value. (`04-logicalspecification#directivedef`)", {
    attributes: [attr("identifier", prim("string"), { required: true }), attr("value", prim("string"))],
  }),

  type("InfoDef", "Element", "The base of all model information definitions. (`04-logicalspecification#infodef`)"),
  // The logical specification makes `name` optional; the XSD requires it.
  type("ContextInfoDef", "InfoDef", "An available context type for the model. (`04-logicalspecification#contextinfodef`)", {
    attributes: [attr("name", prim("string"))],
    elements: [elem("contextType", named("NamedTypeSpecifier"), 1, 1), elem("keyElement", prim("string"), 0, Infinity)],
  }),
  type("RelationshipInfoDef", "InfoDef", "The relationship of a class to a context. (`04-logicalspecification#relationshipinfodef`)", {
    attributes: [attr("context", prim("string"), { required: true })],
    elements: [elem("relatedKeyElement", prim("string"), 0, Infinity)],
  }),
  typeInfoElement("ClassInfoDefElement", "One element of a class type. (`04-logicalspecification#classinfodefelement`)"),
  // The published XSD has `<xs:extension>` with no base here; the logical specification says `InfoDef`.
  type("TypeInfoDef", "InfoDef", "The base of all type information definitions. (`04-logicalspecification#typeinfodef`)", {
    abstract: true,
    elements: [elem("baseTypeSpecifier", typeSpecifier, 1, 1)],
  }),
  type("SimpleTypeInfoDef", "TypeInfoDef", "A simple (non-structured) type. (`04-logicalspecification#simpletypeinfodef`)", {
    attributes: [attr("namespace", prim("string")), attr("name", prim("string"), { required: true })],
  }),
  type("IntervalTypeInfoDef", "TypeInfoDef", "An interval type. (`04-logicalspecification#intervaltypeinfodef`)", {
    elements: [elem("pointTypeSpecifier", typeSpecifier, 1, 1)],
  }),
  type("ListTypeInfoDef", "TypeInfoDef", "A list type. (`04-logicalspecification#listtypeinfodef`)", {
    elements: [elem("elementTypeSpecifier", typeSpecifier, 1, 1)],
  }),
  typeInfoElement("TupleTypeInfoDefElement", "One element of a tuple type. (`04-logicalspecification#tupletypeinfodefelement`)"),
  type("TupleTypeInfoDef", "TypeInfoDef", "A tuple type. (`04-logicalspecification#tupletypeinfodef`)", {
    elements: [elem("element", named("TupleTypeInfoDefElement"), 0, Infinity)],
  }),
  // Both the logical specification and the XSD type `element` as `ClassInfoElementDef`, which is defined nowhere;
  // `ClassInfoDefElement` is the type they define for it.
  type("ClassInfoDef", "TypeInfoDef", "A class type in the data model. (`04-logicalspecification#classinfodef`)", {
    attributes: [
      attr("namespace", prim("string")),
      attr("name", prim("string"), { required: true }),
      attr("identifier", prim("string")),
      attr("label", prim("string")),
      attr("retrievable", prim("boolean"), { default: "false" }),
      attr("primaryCodePath", prim("string")),
      attr("primaryValueSetPath", prim("string")),
    ],
    elements: [
      elem("element", named("ClassInfoDefElement"), 0, Infinity),
      elem("contextRelationship", named("RelationshipInfoDef"), 0, Infinity),
      elem("targetContextRelationship", named("RelationshipInfoDef"), 0, Infinity),
    ],
  }),
  type("ProfileInfoDef", "ClassInfoDef", "A profile of a class type. (`04-logicalspecification#profileinfodef`)"),
  // The logical specification makes `functionName` optional; the XSD requires it.
  type("ConversionInfoDef", "InfoDef", "A conversion between two types. (`04-logicalspecification#conversioninfodef`)", {
    attributes: [attr("functionName", prim("string"))],
    elements: [elem("fromTypeSpecifier", typeSpecifier, 1, 1), elem("toTypeSpecifier", typeSpecifier, 1, 1)],
  }),
  type("ChoiceTypeInfoDef", "TypeInfoDef", "A choice type. (`04-logicalspecification#choicetypeinfodef`)", {
    elements: [elem("choice", typeSpecifier, 0, Infinity)],
  }),
];

function section(owner: string, name: string, def: TypeRef, min: number, doc: string): Element {
  const anon = type(owner + name.charAt(0).toUpperCase() + name.slice(1), undefined, doc, {
    elements: [elem("def", def, min, Infinity)],
  });
  return elem(name, { kind: "anonymous", type: anon }, 0, 1, doc);
}

const setOperatorFlags = (op: string): Addition[] => [
  { type: op, field: { attribute: attr("all", prim("boolean"), { doc: "Keep duplicates." }) } },
  { type: op, field: { attribute: attr("ordered", prim("boolean"), { doc: "Preserve operand order." }) } },
];

export const additions: Addition[] = [
  ...setOperatorFlags("Union"),
  ...setOperatorFlags("Intersect"),
  ...setOperatorFlags("Except"),
  { type: "Repeat", field: { attribute: attr("all", prim("boolean"), { doc: "Keep duplicates." }) } },
  {
    type: "UsingDef",
    after: "uri",
    field: { attribute: attr("name", prim("string"), { doc: "The fully qualified model name; defaults to `localIdentifier`." }) },
  },
  // The 2.0 XSD requires `bind`, which would make every 1.5 include invalid; the logical specification says 0..1.
  {
    type: "IncludeDef",
    field: { element: elem("bind", named("Tuple"), 0, 1, "Values for the included library's parameters.") },
  },
  {
    type: "Library",
    after: "schemaIdentifier",
    field: { element: section("Library", "directives", named("DirectiveDef"), 1, "The library's directives.") },
  },
  // The logical specification types `infoDefs.def` as `ExpressionDef`, an evident copy error; the XSD says `InfoDef`.
  {
    type: "Library",
    after: "statements",
    field: { element: section("Library", "infoDefs", named("InfoDef"), 0, "The model information the library defines.") },
  },
];
