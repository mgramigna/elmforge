/**
 * The one place the Reference Translator pin lives: its version and its full option profile.
 *
 * Changing anything here changes every Oracle, so it is a reviewed change of its own. It regenerates every
 * Oracle (`node tools/oracle/generate.ts`) and updates the Deviation registry in the same commit (ADR 0006).
 * `package.json` must name the same exact version; `checkInstalledPin` makes every tool refuse to run if the
 * declared or installed translator differs from `TRANSLATOR_VERSION`.
 */
import * as fs from "node:fs";
import * as path from "node:path";

/** `@cqframework/cql` version. v5.7.0 is built from `references.toml`'s pinned commit (`gitHead` 6ce7dfc). */
export const TRANSLATOR_VERSION = "5.7.0";

/**
 * Every `CqlCompilerOptions` field, written out so nothing is inherited from the npm or CLI defaults, which differ.
 * This is the Oracle profile from issue #12: `defaultOptions()` semantics plus result types and `SignatureLevel.All`
 * (ADR 0004). List traversal and method invocation stay on because their `Disable*` options are absent.
 */
export const PROFILE = {
  options: [
    "EnableAnnotations",
    "EnableLocators",
    "EnableResultTypes",
    "DisableListDemotion",
    "DisableListPromotion",
  ],
  signatureLevel: "All",
  compatibilityLevel: "1.5",
  errorLevel: "Info",
  validateUnits: true,
  enableCqlOnly: true,
} as const;

/** Throws unless `package.json` and the installed `@cqframework/cql` both name `TRANSLATOR_VERSION`. */
export function checkInstalledPin(): void {
  const dir = import.meta.dirname;
  const declared = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8")).dependencies?.["@cqframework/cql"];
  const installedPath = path.join(dir, "node_modules/@cqframework/cql/package.json");
  const installed = fs.existsSync(installedPath) ? JSON.parse(fs.readFileSync(installedPath, "utf8")).version : null;
  if (declared !== TRANSLATOR_VERSION || installed !== TRANSLATOR_VERSION) {
    throw new Error(
      `translator pin mismatch: pin.ts ${TRANSLATOR_VERSION}, package.json ${declared}, installed ${installed}` +
        " (run `npm ci --prefix tools/oracle`)",
    );
  }
}
