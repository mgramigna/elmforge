// Usage: node run.mjs <main.cql> [lib1.cql ...]  -- prints errors/warnings and statement ELM (trimmed)
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
global.require = createRequire(import.meta.url);
const m = await import( "/tmp/cqlx/node_modules/@cqframework/cql/cql-to-elm.mjs");
const { CqlTranslator, LibraryManager, ModelManager, CqlCompilerOptions, createLibrarySourceProvider, stringAsSource } = m;
const [main, ...libs] = process.argv.slice(2);
const libSrc = {};
for (const f of libs) { const t = fs.readFileSync(f, "utf8"); const name = /library\s+(\w+)/.exec(t)[1]; libSrc[name] = t; }
const mm = new ModelManager();
mm.modelInfoLoader.registerModelInfoProvider(m.createModelInfoProvider((id, sys, ver) => { const f = id === "System" ? "/tmp/cqlx-models/system-modelinfo.xml" : id === "FHIR" ? "/tmp/cqlx-models/fhir-modelinfo-4.0.1.xml" : null; return f ? stringAsSource(fs.readFileSync(f, "utf8")) : null; }));
const opts = new CqlCompilerOptions();
if (process.env.COMPAT) opts.compatibilityLevel = process.env.COMPAT;
const lm = new LibraryManager(mm, opts);
lm.librarySourceLoader.registerProvider(createLibrarySourceProvider((id, sys, ver) => libSrc[id] ? stringAsSource(libSrc[id]) : null));
const tr = CqlTranslator.fromText(fs.readFileSync(main, "utf8"), lm);
const arr = (k) => (k.asJsReadonlyArrayView ? Array.from(k.asJsReadonlyArrayView()) : Array.from(k));
const elm = JSON.parse(tr.toJson());
console.log(`(messages: ${arr(tr.messages).length})`);
for (const a of elm.library.annotation ?? []) if (a.type === "CqlToElmError") console.log(`[${a.errorSeverity}] ${a.libraryId ?? ""} ${a.startLine}:${a.startChar} ${a.message}`);
const strip = (o) => {
  if (Array.isArray(o)) return o.map(strip);
  if (o && typeof o === "object") {
    const r = {};
    for (const [k, v] of Object.entries(o)) {
      if (["localId", "locator", "annotation", "resultTypeName", "resultTypeSpecifier", "signature", "trackbacks"].includes(k)) continue;
      r[k] = strip(v);
    }
    return r;
  }
  return o;
};
const defs = elm.library?.statements?.def ?? [];
const want = process.env.DEFS ? process.env.DEFS.split(",") : null;
for (const d of defs) {
  if (d.name === "Patient") continue;
  if (want && !want.includes(d.name)) continue;
  console.log(`--- ${d.type ?? "ExpressionDef"} ${d.name}`);
  console.log(JSON.stringify(strip(d.type === "FunctionDef" ? { operand: d.operand, expression: d.expression } : d.expression)));
}
