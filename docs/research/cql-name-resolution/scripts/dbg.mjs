import { createRequire } from "node:module";
global.require = createRequire(import.meta.url);
const m = await import("/tmp/cqlx/node_modules/@cqframework/cql/cql-to-elm.mjs");
const mm = new m.ModelManager();
const lm = new m.LibraryManager(mm);
const tr = m.CqlTranslator.fromText("library A2\ndefine A: B\ndefine B: A\n", lm);
const e = tr.messages;
console.log(Object.getOwnPropertyNames(Object.getPrototypeOf(e)).slice(0,40), typeof e.asJsReadonlyArrayView);
