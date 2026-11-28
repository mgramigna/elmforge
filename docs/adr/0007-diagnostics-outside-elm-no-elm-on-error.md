# Diagnostics stay outside ELM; a Library with errors yields no ELM

The Reference Translator always produces an ELM Library. When compilation fails, it puts `{"type":"Null"}` where each failing node was and writes `CqlToElmError` annotations, warnings included, into `library.annotation`. That hands consumers ELM that will run but carries wrong clinical logic, unless they know to inspect the annotations first. Elmforge returns **diagnostics** beside its output and never embeds them in ELM, and the public compile result contains an ELM Library only when there are no errors. Warnings never block output. The spec defines none of the translator's error recovery, so this is not a [Deviation](0001-divergence-from-reference-translator.md).

## Rules

- **Shape:** each diagnostic has a stable code, a severity (`error` or `warning`, no `info`), a one-line message, and a primary span (source identity plus byte range). It may also carry labelled secondary spans, which can point into another source such as an included Library or a Model Info, notes and help text, and structured suggestions (span plus replacement text). Line and column are computed when a diagnostic is rendered.
- **Codes are the contract:** codes are prefixed by category and never reused. Regression tests assert the code and primary span. Message text is covered only by a few rendering snapshot tests, so its wording can improve freely.
- **No cascades:** every definition is checked. A failed expression, or a syntax-failed definition, gets the error type, and diagnostics that arise only from an error-typed operand are suppressed. The translator's "definition contains errors" messages never appear. Inside a definition, the parser suppresses errors that start inside an `Error` node it has already reported, and a `Missing` node that comes right after one. A nesting-depth error ends that definition's syntax diagnostics.
- **Included Libraries and Model Infos:** an included Library's diagnostics are reported in full under its own source identity and grouped by Library. They are cached with the Library and reported again on every compile that uses it. Any error in an included Library fails the root. A Resolver miss or malformed Model Info XML is an error at the `using`/`include` span, with the XML location as a secondary span when one is available.
- **The host sets the policy:** the core always produces every diagnostic and has no `errorLevel`-style threshold. Promoting warnings to errors, allowing particular codes, and capping the count are host options (the CLI's `--deny warnings`, `--allow <code>`, `--max-errors`). CQL has no syntax for in-source suppression, so there is none.
- **Rendering is outside the core:** the core has no rendering dependency. The CLI renders with `annotate-snippets` and also offers `--format json`. Columns shown to humans count Unicode scalar values. The ELM locator column unit is a separate matter, pinned by a Differential Test.
- **Internal errors:** a broken invariant inside Elmforge becomes an `internal` error diagnostic at the nearest span, asking the user to report it, never a panic. A Differential Test treats it as a failure, never as a rejection.

## Consequences

- Differential Test normalization strips the translator's `CqlToElmError` annotations. Acceptance status comes from errors alone.
- A future editor integration can still use Elmforge's internal tree for a Library with errors. Only the public compile result withholds ELM.
- The decisions are recorded on [Diagnostics model](https://github.com/mgramigna/elmforge/issues/18).
