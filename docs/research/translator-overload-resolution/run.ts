import { createUcumService, CqlTranslator, LibraryManager, ModelManager, CqlCompilerOptions, LibraryBuilder, createModelInfoProvider, stringAsSource } from "/tmp/elm-exp/node_modules/@cqframework/cql/cql-to-elm.mjs";
import { readFileSync } from "node:fs";
const [file, profile = "npm", ...rest] = process.argv.slice(2);
const systemXml = readFileSync("/tmp/elmforge-overload-exp/system-modelinfo.xml", "utf8");
const mm = new ModelManager();
mm.modelInfoLoader.registerModelInfoProvider(createModelInfoProvider((id: string) => id === "System" ? stringAsSource(systemXml) : null));
let opts: any;
const O = (CqlCompilerOptions as any).Options;
const SL = (LibraryBuilder as any).SignatureLevel;
let set: Set<string>;
let sig = "None";
if (profile === "npm") { set = new Set(["EnableAnnotations","EnableLocators","DisableListDemotion","DisableListPromotion"]); sig = "Overloads"; }
else set = new Set(); // "cli": no signatures, promo/demo on
for (const r of rest) {
  if (r.startsWith("sig=")) sig = r.slice(4);
  else if (r === "promo") { set.delete("DisableListPromotion"); set.delete("DisableListDemotion"); }
  else if (r === "nopromo") { set.add("DisableListPromotion"); set.add("DisableListDemotion"); }
  else if (r === "rt") set.add("EnableResultTypes");
  else if (r === "ivl") { set.add("EnableIntervalPromotion"); set.add("EnableIntervalDemotion"); }
}
opts = new CqlCompilerOptions();
opts.setOptions([...set].map((n) => O[n]));
opts.signatureLevel = SL[sig];
opts.validateUnits = false;
const nope = () => { throw new Error("unsupported"); };
const lm = new LibraryManager(mm, opts, null, createUcumService(nope, () => null, nope, nope));
const tr = CqlTranslator.fromText(readFileSync(file, "utf8"), lm);
for (const e of tr.errors.asJsReadonlyArrayView()) console.log("ERROR:", e.message);
for (const e of tr.warnings.asJsReadonlyArrayView()) console.log("WARN:", e.message);
const json = JSON.parse(tr.toJson());
const strip = (o: any): any => Array.isArray(o) ? o.map(strip) : o && typeof o === "object" ? Object.fromEntries(Object.entries(o).filter(([k]) => !["localId","locator","annotation"].includes(k)).map(([k,v]) => [k, strip(v)])) : o;
console.log("signatureLevel:", opts.signatureLevel.name, "opts:", opts.options.toString());
for (const d of json.library.statements?.def ?? []) {
  if (d.name === "Patient") continue;
  console.log(`--- ${d.name}`);
  console.log(JSON.stringify(strip(d.expression ?? d)));
}
