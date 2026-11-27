# Rust parsing and syntax-tree toolkits for Elmforge

A hand-written recursive-descent parser with Pratt expression parsing is the proposed baseline for #13. It gives Elmforge direct control over contextual words, timing phrases, and recovery. Pair it with either a spanned typed AST for batch compilation or a Rowan lossless tree with typed views if full source fidelity earns its cost. Logos is an optional lexer. Chumsky is the strongest full-parser comparison for diagnostic recovery. A generated ANTLR Rust parser is worth comparing for grammar fidelity, conditional on a JVM-free Cargo build, a verified Wasm runtime, and acceptable recovery. [CQL 1.5.3 grammar][cql153] · [rust-analyzer syntax design][rasyn] · [Ruff parser][ruffreadme] · [Chumsky recovery][chrecover] · [ANTLR Rust generator][anreadme]

## Parsing approaches

Portability below refers to the compiler and a statically available grammar on `wasm32-unknown-unknown`, a working interpretation of the map's `wasm32` requirement. Source inspection distinguishes explicit support from plausible builds. No target was built and no upstream code was run. Cost assessments describe work implied by the design, without benchmark rankings. [Wayfinder Notes][map] · [Rust target documentation][wasmtarget]

| Approach | CQL fit, contextual words and lookahead | Diagnostics and spans | Build, runtime and Wasm |
| --- | --- | --- | --- |
| Hand-written lexer + recursive descent/Pratt | Keep word spelling or keyword hints with the token and check the allowed identifier set in each production. Use a Pratt binding-power loop for expressions and a dedicated timing-phrase recognizer for shared prefixes. Factor or probe only as far as needed before committing to an interpretation. The team owns the grammar translation, precedence table, and drift tests. | Direct control of expected-token labels, UTF-8 byte slices, zero-width insertions and grammar-specific synchronization. Multiple errors require explicit recovery and progress checks. | Ordinary Rust build without a generator or parser runtime dependency. A forward cursor can avoid repeated work, but speculation, allocation and recursion are design costs. Wasm viability follows from using portable Rust APIs and bounding parser depth. This is an established approach in production Rust front ends. [Grammar][cql153] · [rust-analyzer Pratt parser][rapratt] · [Ruff parser][ruffreadme] · [Rust target][wasmtarget] |
| Logos lexer + another parser | Derive rules for tokens and use priorities or callbacks where required. Lex a whole word and let the parser interpret it, or retain distinct keyword kinds accepted in permitted identifier productions. Keep timing words visible to the parser unless the official grammar defines a literal with special whitespace behavior. Dedicated callbacks can scan escapes and malformed literal extents. | `spanned()` yields a token result with a byte range and can yield subsequent tokens after a lexical error. The parser owns phrase errors, recovery and missing syntax. Test that malformed quotes and dates produce one useful span and leave the following declaration visible. | Host derive generates a deterministic state machine without regex backtracking within token rules. Generated code and derive compilation are the build cost. The target runtime has a no-std configuration. Bare-Wasm integration remains to be verified. [Logos API][logosapi] · [Lexer source][logoslexer] · [Manifest][logosmanifest] · [Grammar][cql153] |
| LALRPOP | LR(1) by default, with an optional LALR mode. Grammar rules can accept keyword token kinds in identifier positions. An external lexer supplies those kinds and locations. Timing alternatives can share prefixes through shifts and factoring. If a distinction requires more information than the current state and one lookahead token provide, factor productions or change the token interface. Check that conflict fixes preserve the chosen CQL interpretation. | Mark recovery productions with `!` and collect `ErrorRecovery` values with the parse error and dropped tokens. An external lexer can yield an invalid-token kind to permit grammar recovery from lexical mistakes. Location triples let Elmforge set the span convention. Better diagnostic labels and checkpoints still need grammar work. | Host parser generation plus compilation of generated Rust. The runtime is `lalrpop-util`, with regex lexing optional when supplying tokens. Runtime shifts/reduces and builds the chosen AST. Inspect generated size for this grammar. Source supports a small pure-Rust target configuration with the external lexer, pending target verification. [Project README][lrreadme] · [Recovery][lrrecover] · [External lexer recovery][lrlexrecover] · [Runtime manifest][lrmanifest] |
| Chumsky | Token-based combinators, recursion and optional Pratt support. Use custom token predicates for contextual words, factor shared prefixes and use lookahead/rewind selectively. Rewrite ANTLR's left-recursive expression productions as binding-power or precedence rules. Test where timing alternatives commit so a recoverable failure in an early alternative does not hide a valid later one. | Generic spans over token input, labelled errors and recovery strategies. `recover_with` can emit an error and supply a placeholder so later errors are collected. Elmforge still chooses synchronization, error precedence and which partial nodes to keep. | Generic Rust combinators without a separate generator. Large composed types can raise build time and code size. Boxing can trade static specialization for indirection. Backtracking can redo work. Source documents no-std support, but defaults include `stacker`. Test a minimal feature set with Pratt enabled as needed and an explicit nesting limit. [Chumsky API][chapi] · [Recovery][chrecover] · [Parser API][chparser] · [Feature manifest][chmanifest] |
| Pest | Scannerless PEG with ordered choice and predicates. Contextual words can be recognized by production and boundary predicates. Shared prefixes and alternative order affect which phrase wins. Pest rejects direct left recursion. Its Pratt layer expects a stream of already matched operator/operand pairs, so phrase tokenization and precedence need a rewrite. | Successful `Pair` values provide byte spans. `Parser::parse` returns a single error on failure. Multi-error Library parsing would require explicit recovery productions or a driver that locates safe restart points, with a separate diagnostic collection path. | The derive compiles a grammar into Rust. At runtime it produces pairs and can reattempt alternatives. Core has a no-std path with alloc. The default std feature adds a stack guard dependency. Verify the target feature graph and nesting behavior. [Parser API][pestapi] · [Pair source][pestpair] · [Left-recursion checks][pestvalidator] · [Features][pestmanifest] |
| ANTLR4 via `antlr4rust` | Closest candidate to the published grammar. The active community fork pairs generator and runtime. Adaptive prediction and the labelled productions preserve more of the existing grammar structure, including its identifier sets and timing alternatives. Check imported FHIRPath rules, precedence, lexer priority, hidden channels and ambiguities with the exact paired tool release. Grammar reuse alone cannot establish ELM fidelity. | Default recovery supports single-token insertion/deletion and resynchronization. Replace default reporting with a collector for lexer and parser events. Tokens have start/stop and line/column. Normalize the chosen input stream's indexing, inclusive stops and synthetic tokens to tested byte ranges. Preserve skipped/error nodes if needed. | The fork's generator runs as a Java JAR. Generate in a dedicated developer step and check in Rust output if this route is chosen. The packaged runtime excludes its generator build script. Target costs include generated code, ATN prediction/cache and parse-tree construction. The Rust runtime pulls in `uuid` and `parking_lot`; bare-Wasm build and runtime behavior are unverified. Original `antlr-rust` 0.2.2 is a historical baseline. [Fork and target][anfork] · [Released manifest][anmanifest] · [Recovery source][anrecovery] · [Input stream][aninput] · [Upstream supported targets][anupstream] · [Original release][anold] |
| ANTLR4 via `antlr-rust-runtime` + `antlr-rust-codegen` | Separate actively released community implementation. The Rust generator reads `.g4` directly without a JAR, Java or Node. Docs describe left-recursion handling and tooling for grammar imports, as well as limits on target-specific actions and predicates. Verify the actual HL7 grammar import and ambiguity behavior. Preserve recovery boundaries by leaving optional grammar rewrites off during parity checks. | Listener/error counts, recovered trees and inserted/deleted error terminals. The token interface exposes source-byte ranges alongside inclusive scalar intervals. The validated-tree entry point can reject recovered parses, while the recovery path can collect diagnostic details. | Can pre-generate as well. Adds a Rust host code generator if used during build, plus the runtime's generated support and parser state. Runtime defaults have no feature enabled, but it depends on `stacker` unconditionally. Actual Wasm build, execution and deep-input behavior need proof. Its adoption is much smaller than the older fork's. [Project design and limits][ophireadme] · [Token source][ophitoken] · [Runtime manifest][ophimanifest] · [Registry][ophicrate] |
| Tree-sitter | Re-express CQL in its grammar DSL. Context-aware lexing and the `word` token help distinguish keyword boundaries. Use explicit contextual-word productions, precedence and declared GLR conflicts where alternatives can coexist. Inspect ambiguity resolution for timing phrases. A batch compiler can parse once, traverse named CST fields and lower to a typed AST. | Nodes expose byte ranges and missing/error flags. Gather all error sites by walking the recovered tree. Parse-state lookahead can help derive expected symbols, but compiler-oriented labels, error deduplication and the policy for rejecting recovered nodes are Elmforge work. Preserve original text for trivia gaps that are not emitted as nodes. | The generator emits C. A normal Cargo build compiles the C runtime and generated grammar with a C compiler. Version 0.27.2 explicitly supplies a libc subset/allocator path for bare Wasm with language-crate headers; test the combined C grammar and any scanner with a compatible C toolchain. The optional `wasm` feature with Wasmtime and web grammar modules describe different deployment paths. GLR branching and allocating a CST are runtime costs. A c2rust fork and Rust Sitter offer pure-Rust alternatives with a separate, smaller update path. [Grammar DSL][tsgrammar] · [Rust node API][tsnode] · [0.27.2 build script][tsbuild] · [Language headers][tsheaders] · [Runtime features][tsmanifest] · [c2rust fork][tsfork] · [Rust Sitter release][rssitter] |
| Winnow | Rust combinators over text or token streams. Compose contextual-word checks and timing branches explicitly using alternatives, lookahead, checkpoints and commit points. Precedence and grammar factoring remain Elmforge work. Useful for isolated literal or phrase parsers if the main parser stays imperative. | `LocatingSlice` and span combinators give ranges. Specify byte locations when feeding a token stream. Retry/resume and multi-error collection exist under `unstable-recover`; stable usage requires a recovery loop and error sink supplied by the caller. | Generic Rust combinators need no grammar generator and work with optional dependencies and a no-std configuration. Can parse borrowed input or use imperative loops. Failed alternatives may repeat work. Verify selected features on bare Wasm. [Design][winapi] · [Parser and recovery API][winparser] · [Feature manifest][winmanifest] |
| nom | A mature composable byte/text parser library. `alt`, `peek`, `cut` and a custom input/cursor can implement contextual alternatives and phrase lookahead. Caller owns expression precedence and disambiguation. Literal-only use has a narrower integration surface. | Track offsets from slices or retain ranges on a custom input; default errors carry the remaining input/error kind. `Incomplete`, recoverable branch failure and fatal failure are control flow for combinators, and a batch recovery loop must still collect diagnostics and guarantee progress. | Generic parsers need no generator and support borrowed input, with std/alloc feature choices and memchr as the runtime dependency. Backtracking and generic instantiation costs depend on the grammar. Inspect the target configuration before adoption. [nom crate docs][nomapi] · [Error model][nomerrors] · [Manifest][nommanifest] |

### Maintenance and adoption snapshot

The registry rows show the latest stable releases visible on 2026-11-27 and the crates.io API's recent download count, rounded. Downloads include transitive installs and say little about CQL fitness or maintainer capacity. Release and adoption signals are stronger for the established lexers, parser libraries and Tree-sitter than for cstree or the newer ANTLR implementation. The table describes the versions investigated. Elmforge has no selected version for these crates. Source evidence uses the matching release, published source where upstream package metadata was marked dirty, and pinned snapshots for prior art. [Elmforge manifest][elmmanifest]

| Project | Version | Release date | Recent downloads |
| --- | --- | --- | ---: |
| [Logos][logoscrate] | 0.16.1 | 2026-01-30 | 37.5M |
| [LALRPOP][lrcrate] | 0.23.2 | 2026-10-19 | 16.4M |
| [Chumsky][chcrate] | 0.14.2 | 2026-11-17 | 5.9M |
| [Pest][pestcrate] | 2.9.7 | 2026-11-24 | 94.7M |
| [antlr4rust][ancrate] | 0.6.0 | 2026-09-27 | 5.8M |
| [antlr-rust][anold] | 0.2.2 | 2022-01-10 | 44K |
| [antlr-rust-runtime][ophicrate] | 0.34.0 | 2026-08-17 | 11K |
| [antlr-rust-codegen][ophigenerator] | 0.34.0 | 2026-08-17 | 9K |
| [Tree-sitter][tscrate] | 0.27.2 | 2026-11-07 | 25.2M |
| [Winnow][wincrate] | 1.0.5 | 2026-11-05 | 408.2M |
| [nom][nomcrate] | 8.0.0 | 2025-01-26 | 254.7M |
| [Rowan][rowancrate] | 0.17.0 | 2026-08-02 | 7.8M |
| [cstree][cstreecrate] | 0.14.0 | 2026-04-22 | 15K |

### What CQL asks of each approach

- The local 2.0 grammar (`spec/v2.0.0/grammar/cql.g4`, 1,079 lines, plus 175 lines of imported FHIRPath grammar) is a scale reference. The target is the `v1.5.3` publication tag, with 952 lines in `cql.g4` and 175 in `fhirpath.g4`. Its referential, function and type-name identifier rules accept different keyword sets. A single global keyword/identifier rule would lose those distinctions. [2.0 publication grammar][cql20] · [1.5.3 CQL][cql153] · [1.5.3 FHIRPath import][fhir153]
- A timing phrase combines optional endpoint words, quantities, qualifiers, relationships and precision, and shares prefixes with shorter operators. Exercise the handoff between the phrase and its right operand with sequences such as `starts 3 days or less before end of`. For the prototype, keep the component structure and source ranges visible until the acceptance and grouping match the selected Reference Translator behavior. Check the grammar's literal multi-word tokens, such as `or less` and `included in`, separately for spacing and comment behavior. The exact acceptance matrix belongs to #4. [Timing productions][timing153] · [Grammar hazards ticket][hazards]
- Date/time forms such as `@2020-01-01T10:00` have lexical shape separate from calendar validity. A number plus a single-quoted unit is a quantity production, while double quotes and backticks mark identifier forms. Preserve raw spelling and byte spans for escapes and malformed tokens. Test that a localized literal error can recover before a later declaration. [CQL literal and identifier rules][cql153] · [FHIRPath lexical rules and quantity][fhir153]
- Compare accepted and rejected forms, precedence and associativity, and the normalized ELM JSON of valid Libraries. A parser can accept the right text with a tree grouped differently enough to change emitted ELM. Use the fixed language version, Model Info and Reference Translator option set when doing Differential Tests. [CQL expression grammar][cql153] · [Wayfinder fidelity policy][map]

## Syntax-tree options

A typed AST can mean typed views over a lossless concrete syntax tree (CST), or separately allocated typed nodes. A CST can round-trip source if its builder receives every byte, including comments and rejected tokens. A typed AST can carry the exact spans needed for diagnostics even if it omits trivia. [rust-analyzer syntax goals][rasyn] · [Oxc parser design][oxlib] · [cstree design][csapi]

| Representation | Spans, invalid input and missing syntax | Cost and later editor use |
| --- | --- | --- |
| Rowan 0.17.0 with typed views | Position-independent green tokens store text and green nodes store lengths; cursor nodes/tokens expose positioned `TextRange` values. Replay skipped text inside a language-defined error node. Represent missing children as absent view results, or add a tagged empty token at the insertion point. Parser diagnostics stay in a separate collection. | Stores all trivia/text chosen by the sink, green allocations/cache and on-demand cursor state. Typed views reuse the same tree. Checkpoints or parser events allow a Pratt parser to wrap a left operand. Full source reconstruction and reusable green subtrees support potential formatting and incremental parsing. The crate supplies the tree machinery. Elmforge would supply a reparse policy. Its manifest is Rust-only, with target validation still needed. [Rowan API][rowanapi] · [Builder][rowanbuilder] · [Manifest][rowanmanifest] · [rust-analyzer design][rasyn] |
| cstree 0.14.0 with typed views | Green nodes are position-independent. Positioned red nodes have text ranges. A resolver provides spelling for interned tokens. The parser/sink supplies error kinds and optional or zero-width missing syntax, just as with Rowan. | Interning can save repeated text at the cost of lookups and resolver ownership. Persistent red nodes amortize repeated traversal while retaining allocated red nodes. Shareable red nodes, optional payloads and subtree replacement can help a future editor. Extra dependencies and a smaller adoption record make it harder to justify for a single batch walk without measurements. The default std configuration and optional interner features need separate target consideration. [cstree design][csapi] · [Getting started][csstart] · [Manifest][csmanifest] · [Registry][cstreecrate] |
| Direct typed AST, boxed or arena-backed with IDs | Put a half-open byte span on each node and retain spans for diagnostically meaningful fields, such as a qualifier, unit or operand. Keep raw spelling via source slices or token ranges. Use an explicit malformed node with a consumed range, and an optional field or missing placeholder with a zero-width insertion span. Recovery and diagnostic collection are parser responsibilities. | A flat `Vec` arena with typed IDs can use only std and store side tables by ID. IDs are local to a parse unless a later design adds cross-edit identity. Boxed enums simplify ownership at the cost of per-node allocation and recursive traversal/drop for deeply nested expressions. Arena builders may require care with lifetimes or checked IDs; use the simple representation first in the comparison. Spans support navigation and precise diagnostics. A formatter or incremental parser would later need trivia/token retention or a CST layer. [Oxc arena and spans][oxlib] · [Ruff typed AST][ruffast] · [rust-analyzer lossless design][rasyn] |

Whichever tree #13 chooses, the prototype can keep parsing outputs separate from ELM construction and carry original byte offsets through lowering. A small source/token boundary can preserve trivia ranges and raw literal spelling without committing to event replay or an editor cache. Define behavior for EOF insertions, multibyte text, CRLF, skipped regions and the maximum accepted source length before choosing a compact offset type. A missing construct needs an insertion point and a diagnostic even when the tree has no corresponding node. [rust-analyzer syntax design][rasyn] · [Oxc source-length constraints][oxlib] · [FHIRPath lexical rules][fhir153]

## Prior art

### rust-analyzer

The project deliberately isolates lexing, parsing, and the tree for resilient IDE use. The lexer adapter uses `rustc_lexer` and classifies tokens, including contextual spellings. Hand-written recursive descent and Pratt parsing produce events over a token interface. A sink builds a Rowan tree with typed views. Recovery sets let the parser stop at known boundaries or consume unexpected tokens into an error node, with errors accumulated separately. For Elmforge, the token/tree seam is useful even if the first sink builds a typed AST. [Architecture][raarch] · [Syntax design][rasyn] · [Lexer adapter][ralex] · [Parser recovery][raparser] · [Pratt expressions][rapratt]

### Ruff

Ruff's documented structure is hand-written recursive descent plus Pratt expressions. A custom Python lexer and token source handle checkpoints, soft-keyword remapping in the parser, and re-lexing when context changes. It builds a typed, ranged Python AST and returns tokens and merged lexer/parser errors. A concrete recovery design is re-lexing a newline when malformed nesting has hidden a logical statement boundary. The relevant lesson is that precise errors and access to source tokens can coexist with a direct AST. [Parser README][ruffreadme] · [Token source][rufftokens] · [Parser and error merge][ruffparse] · [AST][ruffast]

### Oxc

Oxc's hand-written parser drives a custom JS/TS lexer through a cursor with checkpoints and contextual re-lexing. It builds a typed AST in an arena for fast drop, uses compact byte spans, and moves scope binding and some syntax checks to semantic analysis. Its result can contain a recovered program and diagnostics. A fatal error can end the parse with an empty program. Arena-backed ASTs and source-size limits are useful precedents. Its recovery contract is a design comparison for Elmforge's multi-error requirement. [Parser design and return type][oxlib] · [Cursor][oxcursor] · [Lexer][oxlexer]

### Biome

Biome explicitly adapts the rust-analyzer design for JS. Its lexer and token source feed a hand-written parser that emits events to a lossless sink. Its own Rowan implementation stores the untyped tree, and typed views expose recoverable children. The recovery helper synchronizes at a token set and wraps consumed text in a bogus node, with checks against zero-progress loops and recovery during speculative parses. This is a concrete model for lint/format-oriented source retention and for testing progress guarantees. [JS parser design][bioparser] · [Lossless sink][biosink] · [Recovery][biorecover] · [Tree library][biotree]

### SWC

At the inspected revision, the normal parser entry point constructs the parser's in-crate lexer and passes an optional comment collector. The parser builds typed ECMAScript nodes with byte positions and can return a tree alongside accumulated errors, or a fatal error. The lexer API notes that this parser's internal token kinds are deliberately less strict for performance. The transferable ideas are separate source comments, typed nodes and a clear distinction between recoverable and fatal diagnostics. [Parser entry and recovery][swcparser] · [Lexer][swclexer] · [AST expression types][swcast] · [Byte positions][swcspan]

## Shortlist for #13

1. **Hand-written lexer + recursive descent/Pratt + spanned typed AST.** Use as the dependency-free batch baseline. It gives direct access to contextual spelling and timing-phrase structure. It requires writing and maintaining recovery and grammar parity tests. Retain original source and token spans so adding a CST later remains possible. [CQL 1.5.3][cql153] · [Ruff parser][ruffreadme] · [Oxc parser][oxlib]
2. **Hand-written or Logos lexer + recursive descent/Pratt + Rowan with typed views.** Compare when source round-tripping, malformed-tree traversal or source reconstruction is useful for the compiler itself. The lexer and sink need to account for trivia and skipped bytes, and the compiler has a larger syntax layer to maintain. Evaluate Logos independently against the same token fixtures. Keep cstree as a follow-up if repeated-text memory or shared cursor needs justify its cost. [Logos lexer][logoslexer] · [Rowan builder][rowanbuilder] · [rust-analyzer syntax][rasyn] · [cstree design][csapi]
3. **Token lexer + Chumsky with explicit recovery + spanned typed AST.** A viable combinator comparison with labelled errors and partial outputs. A representative slice should show that alternative selection and recovery remain clear once the timing phrase and contextual identifiers are combined. Compare nesting behavior, target configuration and clean-build overhead against the baseline. [Chumsky parser API][chparser] · [Chumsky recovery][chrecover] · [Timing grammar][timing153]
4. **Pinned ANTLR Rust generator/runtime + a syntax adapter into a spanned typed AST.** A conditional fidelity comparison because it can consume the ANTLR grammar directly. For `antlr4rust`, regeneration can be JVM-based in an explicit developer workflow if Cargo consumes checked-in Rust. The pure-Rust generator is a separate option to explore if its grammar support, maturity and target behavior clear the same gates. Neither generator removes the need to compare grouping, spans, recovery and ELM JSON. [ANTLR fork][anfork] · [Rust generator/runtime][ophireadme] · [Wayfinder Notes][map]

LALRPOP is a credible reserve candidate if a representative grammar slice stays LR(1) without complex lexer reclassification. Pest and stable Winnow/nom leave more of the batch recovery policy to Elmforge, and the latter two remain candidates for isolated parsers. Tree-sitter is technically viable for compiling from a recovered CST, but its C build, grammar rewrite and compiler diagnostic layer need a benefit beyond editor readiness. [LALRPOP recovery][lrrecover] · [Pest parser API][pestapi] · [Winnow recovery API][winparser] · [nom error model][nomerrors] · [Tree-sitter build][tsbuild] · [Tree-sitter nodes][tsnode] · [Wayfinder scope][map]

## Open questions

- Which #4 cases should form the discriminator corpus? Include role-specific identifiers, literal whitespace between phrase words, the timing phrase/right-operand boundary, precedence, query clause starts, malformed literals and nested missing delimiters. Compare accepted forms and tree grouping first, then Differential Test the emitted ELM JSON. [Grammar hazards ticket][hazards] · [CQL 1.5.3][cql153] · [Timing rules][timing153] · [Wayfinder fidelity policy][map]
- Which recovery guarantees should #18 require? Check that multiple independent errors survive one parse, that skipped spans and zero-width insertions remain distinct, and that a malformed query cannot consume the next declaration. Decide whether a recovered subtree can enter semantic checking without producing cascaded diagnostics. [Diagnostics model ticket][diagnostics] · [rust-analyzer recovery][raparser] · [Biome recovery][biorecover]
- Does ELM fidelity under the #12 option set require trivia, exact token spelling or source annotations beyond the original source and ranges? This determines whether losslessness is a compiler requirement or a potential editor benefit. [Option and normalization ticket][options] · [Wayfinder fidelity policy][map] · [rust-analyzer syntax design][rasyn]
- Can each shortlisted feature graph build and run on the pinned toolchain for `wasm32-unknown-unknown` with a JVM- and Node-free Cargo build and a compiler core that performs no filesystem or network I/O? Exercise deep valid and malformed input to test stack safety. Compare clean Cargo build time, incremental rebuild time, Wasm artifact size, peak memory and native/Wasm release parse time on the same corpus after parity and diagnostics gates pass. [Wayfinder Notes][map] · [Pinned toolchain][toolchain] · [Rust target][wasmtarget] · [Chumsky features][chmanifest] · [ANTLR runtime manifest][anmanifest] · [Tree-sitter build][tsbuild]

[map]: https://github.com/mgramigna/elmforge/issues/1#issue-body
[hazards]: https://github.com/mgramigna/elmforge/issues/4
[options]: https://github.com/mgramigna/elmforge/issues/12
[diagnostics]: https://github.com/mgramigna/elmforge/issues/18
[elmmanifest]: https://github.com/mgramigna/elmforge/blob/658d8fa2e903671937d5d2ebe8d070b439c627dc/Cargo.toml
[toolchain]: https://github.com/mgramigna/elmforge/blob/658d8fa2e903671937d5d2ebe8d070b439c627dc/rust-toolchain.toml
[wasmtarget]: https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html
[cql20]: https://cql.hl7.org/R2/full-ig.zip
[cql153]: https://github.com/HL7/cql/blob/9c8135ad96571ecd1a79da2b4dc30a361d007d96/input/images/cql/cql.g4
[timing153]: https://github.com/HL7/cql/blob/9c8135ad96571ecd1a79da2b4dc30a361d007d96/input/images/cql/cql.g4#L377-L413
[fhir153]: https://github.com/HL7/cql/blob/9c8135ad96571ecd1a79da2b4dc30a361d007d96/input/images/cql/fhirpath.g4
[logosapi]: https://docs.rs/logos/0.16.1/logos/
[logoslexer]: https://github.com/maciejhirsz/logos/blob/8c77ac03c9de98b87d5a8317d441e6a9b4c4b9b2/src/lexer.rs
[logosmanifest]: https://github.com/maciejhirsz/logos/blob/8c77ac03c9de98b87d5a8317d441e6a9b4c4b9b2/Cargo.toml
[lrreadme]: https://github.com/lalrpop/lalrpop/blob/8abaee08d0751c9616448cab64e2b476717c66b4/README.md
[lrrecover]: https://github.com/lalrpop/lalrpop/blob/8abaee08d0751c9616448cab64e2b476717c66b4/doc/src/tutorial/008_error_recovery.md
[lrlexrecover]: https://github.com/lalrpop/lalrpop/blob/8abaee08d0751c9616448cab64e2b476717c66b4/doc/src/lexer_tutorial/006_error_recovery_custom_lexer.md
[lrmanifest]: https://github.com/lalrpop/lalrpop/blob/8abaee08d0751c9616448cab64e2b476717c66b4/lalrpop-util/Cargo.toml
[chapi]: https://docs.rs/chumsky/0.14.2/chumsky/
[chrecover]: https://docs.rs/chumsky/0.14.2/chumsky/recovery/
[chparser]: https://docs.rs/chumsky/0.14.2/chumsky/trait.Parser.html
[chmanifest]: https://docs.rs/crate/chumsky/0.14.2/source/Cargo.toml.orig
[pestapi]: https://github.com/pest-parser/pest/blob/03e6e143181f349edae53c0d3b914de30c13a5be/pest/src/parser.rs
[pestpair]: https://github.com/pest-parser/pest/blob/03e6e143181f349edae53c0d3b914de30c13a5be/pest/src/iterators/pair.rs
[pestvalidator]: https://github.com/pest-parser/pest/blob/03e6e143181f349edae53c0d3b914de30c13a5be/meta/src/validator.rs
[pestmanifest]: https://github.com/pest-parser/pest/blob/03e6e143181f349edae53c0d3b914de30c13a5be/pest/Cargo.toml
[anreadme]: https://github.com/antlr4rust/antlr4/blob/9b5bd1ef379c2fe293edf70196389ac01832df72/runtime/Rust/README.md
[anfork]: https://github.com/antlr4rust/antlr4/tree/9b5bd1ef379c2fe293edf70196389ac01832df72
[anupstream]: https://github.com/antlr/antlr4/blob/4.13.2/README.md
[anmanifest]: https://docs.rs/crate/antlr4rust/0.6.0/source/Cargo.toml.orig
[anrecovery]: https://docs.rs/crate/antlr4rust/0.6.0/source/src/error_strategy.rs
[aninput]: https://docs.rs/crate/antlr4rust/0.6.0/source/src/input_stream.rs
[ophireadme]: https://github.com/ophi-dev/antlr-rust-runtime/blob/513228ada1f8033a81d83a28e62f3a755b8495d9/README.md
[ophitoken]: https://github.com/ophi-dev/antlr-rust-runtime/blob/513228ada1f8033a81d83a28e62f3a755b8495d9/crates/antlr-rust-runtime/src/token.rs
[ophimanifest]: https://github.com/ophi-dev/antlr-rust-runtime/blob/513228ada1f8033a81d83a28e62f3a755b8495d9/crates/antlr-rust-runtime/Cargo.toml
[tsgrammar]: https://github.com/tree-sitter/tree-sitter/blob/3fb7be49145acfb07e33b61ed5689e2b6771b2e9/docs/src/creating-parsers/3-writing-the-grammar.md
[tsbuild]: https://github.com/tree-sitter/tree-sitter/blob/3fb7be49145acfb07e33b61ed5689e2b6771b2e9/lib/binding_rust/build.rs
[tsheaders]: https://github.com/tree-sitter/tree-sitter/blob/3fb7be49145acfb07e33b61ed5689e2b6771b2e9/crates/language/build.rs
[tsmanifest]: https://github.com/tree-sitter/tree-sitter/blob/3fb7be49145acfb07e33b61ed5689e2b6771b2e9/lib/Cargo.toml
[tsnode]: https://github.com/tree-sitter/tree-sitter/blob/3fb7be49145acfb07e33b61ed5689e2b6771b2e9/lib/binding_rust/lib.rs#L1720-L1810
[tsfork]: https://github.com/shadaj/tree-sitter-c2rust/tree/8b493e8fbf92b7a08a81eefee29848cfcf4c3de2
[rssitter]: https://crates.io/crates/rust-sitter/0.4.5
[winapi]: https://docs.rs/winnow/1.0.5/winnow/
[winparser]: https://github.com/winnow-rs/winnow/blob/21b3ab2535a675768a170a851efda83253b9eb21/src/parser.rs
[winmanifest]: https://github.com/winnow-rs/winnow/blob/21b3ab2535a675768a170a851efda83253b9eb21/Cargo.toml
[nomapi]: https://docs.rs/nom/8.0.0/nom/
[nomerrors]: https://github.com/rust-bakery/nom/blob/2cec1b3e4c9ccac62c902d60c00de6d1549ccbe1/doc/error_management.md
[nommanifest]: https://github.com/rust-bakery/nom/blob/2cec1b3e4c9ccac62c902d60c00de6d1549ccbe1/Cargo.toml
[rowanapi]: https://github.com/rust-analyzer/rowan/blob/c781c336f44a28210fefaa4d86b8c9902b781c8e/src/api.rs
[rowanbuilder]: https://github.com/rust-analyzer/rowan/blob/c781c336f44a28210fefaa4d86b8c9902b781c8e/src/green/builder.rs
[rowanmanifest]: https://github.com/rust-analyzer/rowan/blob/c781c336f44a28210fefaa4d86b8c9902b781c8e/Cargo.toml
[csapi]: https://docs.rs/cstree/0.14.0/cstree/
[csstart]: https://github.com/domenicquirl/cstree/blob/c0c513d5065402305d06b6b2425a150d4da048ed/cstree/src/getting_started.rs
[csmanifest]: https://github.com/domenicquirl/cstree/blob/c0c513d5065402305d06b6b2425a150d4da048ed/cstree/Cargo.toml
[raarch]: https://github.com/rust-lang/rust-analyzer/blob/9c74e78e01d7cd31663f4ecf71e65b1cc4b9ccb8/docs/book/src/contributing/architecture.md
[rasyn]: https://github.com/rust-lang/rust-analyzer/blob/9c74e78e01d7cd31663f4ecf71e65b1cc4b9ccb8/docs/book/src/contributing/syntax.md
[rapratt]: https://github.com/rust-lang/rust-analyzer/blob/9c74e78e01d7cd31663f4ecf71e65b1cc4b9ccb8/crates/parser/src/grammar/expressions.rs
[raparser]: https://github.com/rust-lang/rust-analyzer/blob/9c74e78e01d7cd31663f4ecf71e65b1cc4b9ccb8/crates/parser/src/parser.rs
[ralex]: https://github.com/rust-lang/rust-analyzer/blob/9c74e78e01d7cd31663f4ecf71e65b1cc4b9ccb8/crates/parser/src/lexed_str.rs
[ruffreadme]: https://github.com/astral-sh/ruff/blob/8f0189e0e975334474efb938eafc48f22855aadb/crates/ruff_python_parser/README.md
[rufftokens]: https://github.com/astral-sh/ruff/blob/8f0189e0e975334474efb938eafc48f22855aadb/crates/ruff_python_parser/src/token_source.rs
[ruffparse]: https://github.com/astral-sh/ruff/blob/8f0189e0e975334474efb938eafc48f22855aadb/crates/ruff_python_parser/src/parser/mod.rs
[ruffast]: https://github.com/astral-sh/ruff/blob/8f0189e0e975334474efb938eafc48f22855aadb/crates/ruff_python_ast/src/generated.rs
[oxlib]: https://github.com/oxc-project/oxc/blob/ee7d14d6c40d03b0f287bc66834bdf4ec95167ca/crates/oxc_parser/src/lib.rs
[oxcursor]: https://github.com/oxc-project/oxc/blob/ee7d14d6c40d03b0f287bc66834bdf4ec95167ca/crates/oxc_parser/src/cursor.rs
[oxlexer]: https://github.com/oxc-project/oxc/blob/ee7d14d6c40d03b0f287bc66834bdf4ec95167ca/crates/oxc_parser/src/lexer/mod.rs
[bioparser]: https://github.com/biomejs/biome/blob/c199c75ada835390d18b5c7bfd8e258897e2c81e/crates/biome_js_parser/src/lib.rs
[biosink]: https://github.com/biomejs/biome/blob/c199c75ada835390d18b5c7bfd8e258897e2c81e/crates/biome_js_parser/src/parse.rs
[biorecover]: https://github.com/biomejs/biome/blob/c199c75ada835390d18b5c7bfd8e258897e2c81e/crates/biome_parser/src/parse_recovery.rs
[biotree]: https://github.com/biomejs/biome/blob/c199c75ada835390d18b5c7bfd8e258897e2c81e/crates/biome_rowan/src/lib.rs
[swcparser]: https://github.com/swc-project/swc/blob/2c6c0ed19cccc8163ed82129ed91d14fdabc0171/crates/swc_ecma_parser/src/lib.rs
[swclexer]: https://github.com/swc-project/swc/blob/2c6c0ed19cccc8163ed82129ed91d14fdabc0171/crates/swc_ecma_parser/src/lexer/mod.rs
[swcast]: https://github.com/swc-project/swc/blob/2c6c0ed19cccc8163ed82129ed91d14fdabc0171/crates/swc_ecma_ast/src/expr.rs
[swcspan]: https://github.com/swc-project/swc/blob/2c6c0ed19cccc8163ed82129ed91d14fdabc0171/crates/swc_common/src/syntax_pos.rs
[logoscrate]: https://crates.io/api/v1/crates/logos
[lrcrate]: https://crates.io/api/v1/crates/lalrpop
[chcrate]: https://crates.io/api/v1/crates/chumsky
[pestcrate]: https://crates.io/api/v1/crates/pest
[ancrate]: https://crates.io/api/v1/crates/antlr4rust
[anold]: https://crates.io/api/v1/crates/antlr-rust
[ophicrate]: https://crates.io/api/v1/crates/antlr-rust-runtime
[ophigenerator]: https://crates.io/api/v1/crates/antlr-rust-codegen
[tscrate]: https://crates.io/api/v1/crates/tree-sitter
[wincrate]: https://crates.io/api/v1/crates/winnow
[nomcrate]: https://crates.io/api/v1/crates/nom
[rowancrate]: https://crates.io/api/v1/crates/rowan
[cstreecrate]: https://crates.io/api/v1/crates/cstree
