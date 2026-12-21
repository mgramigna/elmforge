# A Checked Tree between the AST and ELM, a post-order driver, and one nesting limit

Each Library goes through **parse → bind → check**, and only a root Library with no errors goes on to **lower → strip → serialize**. The checker does not annotate the AST. It builds a separate [Checked Tree](../../GLOSSARY.md) for each definition, in which every node is already resolved (a catalog operator, a `Property`, a list-traversal `Query`, a `FunctionRef`, an explicit conversion), so lowering is close to a 1:1 mapping onto the ELM wire types ([ADR 0005](0005-elm-types-generated-wire-model.md)). The AST's generic nodes (Membership, Timing, paths) get their meaning only during checking ([ADR 0002](0002-hand-written-front-end-typed-ast.md)), so that meaning belongs in a tree of its own, not in slots on the syntax tree. Checking stays on demand and memoized ([ADR 0008](0008-overload-resolution-without-order-dependence.md)). To keep long reference chains from recursing deeply, the driver checks definitions in post-order of a syntactic reference graph, and one depth limit in the parser bounds every later recursion.

## Considered options

- **Side tables keyed by AST node ids**: this needs ids on a Boxed AST, and it leaves lowering to re-derive choices the checker has already made.
- **Filling `Option<TypeId>` slots in the AST**: this mixes syntax with resolution, and it has nowhere to put inserted conversions or a node kind that the checker chose.
- **Purely on-demand checking order**: a chain of 1,000 defines, each referencing the previous one, would recurse 1,000 definitions deep and overflow a small wasm stack.
- **Depth checks in every pass**: these are redundant, because every later tree's depth is a constant multiple of the AST's.

## Pipeline

1. **Parse**: produces the spanned AST and the token stream (ADR 0002). The parser enforces the nesting limit.
2. **Bind**: builds the Library-level namespace (one flat namespace) and the function overload sets, and reports duplicate Library-level names. A syntax-failed definition is still registered by name, so references to it get the error type silently. A function whose header parsed joins its overload set, and calls to it get its declared return type, or the error type if it declares none. A definition whose name failed to parse registers nothing. The binder also records each definition's **reference over-approximation**: every unqualified identifier or call name that might refer to a definition or function, after removing names that syntactic aliases, `let`s, and operands shadow.
3. **Check**: on demand and memoized per definition, with an in-progress mark. The checker keeps a lexical scope stack of aliases, `let`s, and operands as it walks, and reports duplicate aliases and hiding warnings itself. It also runs the literal range checks and produces the Library's interface.
4. **Lower**: root Library only, and only when it has no errors (ADR 0007). The exception is an included Library that compiling it as a root does not give the ELM for, because a CQL 2.0 `#DefaultComparisonPrecision` policy from above changes it or resolves a conflict it has as a root: it is checked again and lowered with the precision the policy gives it. Lowering is the only code that builds ELM. It emits all metadata (the superset of ADR 0004) and enforces the language-version gate. `statements` follow source order, not check order. An error type reaching lowering is an `internal` diagnostic.
5. **Strip**: drops the metadata that the options turn off.
6. **Serialize.**

Included Libraries go through steps 1–3 only.

## Rules

- **Checked Tree shape:** one tree per definition, stored in an arena (a `Vec` of nodes addressed by `u32` index), so dropping it doesn't recurse. Every node carries a `TypeId` and a `Span` (source id plus byte range), and nothing points back into the AST. Locators and narrative are rebuilt from spans plus the token stream.
- **Implicit conversions are nodes:** each is an explicit `Convert` node that records its kind (a System operator such as `ToDecimal` or `As`, or a `FunctionRef` to the function that a Model Info or a CQL 2.0 `define conversion` names), an `implicit` flag, and the span of the operand it wraps. Lowering uses the flag to match the translator's metadata choices for inserted nodes.
- **Check order:** the driver checks definitions iteratively, in post-order of the reference graph, so a definition's dependencies are usually done before its turn. On-demand recursion is the fallback, and it happens only inside strongly connected groups. The graph only picks an order: resolution is still decided during checking, and a false cycle (such as a sort-clause property that shares a name with a define) costs only order, never diagnostics. A real cycle is reported once, at the reference that closes it, with the chain as secondary spans, and every definition on the cycle fails silently. Diagnostics are sorted by span, so check order never shows up in output.
- **Libraries:** the driver resolves the whole include graph first, then checks the Libraries iteratively from the leaves up, so there is no recursion across Libraries.
- **Cache:** append-only, synchronized with `std` locks, which also build for wasm. Entries are immutable `Arc`s. It holds parsed Models, and for each checked included Library its interface (definition names, access levels, `TypeId`s, function overloads, usings, terminology) and its diagnostics. Checked Trees of included Libraries are dropped. None of a checked Library's entry depends on what includes it: a default comparison precision changes neither types nor diagnostics, so the entry records only the Library's own directive and which defaults its comparisons take. The policies are resolved over the whole include graph on every compile, and their diagnostics are never cached. ELM lowered for an included Library is cached by Library and effective precision. The `TypeId` interner lives in the cache, append-only, so ids stay stable across every compile that shares it. This refines "immutable" in [ADR 0003](0003-host-resolver-boundary.md)'s cache to "immutable entries in an append-only map".
- **Nesting limit:** one compiler-wide limit of **256 levels of AST expression nesting**, checked only in the parser. Exceeding it is a diagnostic at the node that crosses the limit, and it makes the definition syntax-failed (ADR 0007). The checker adds its on-demand entries inside a strongly connected group to the same counter, as a backstop. No other pass checks depth, because the Checked Tree adds at most one conversion level per node, and ELM JSON is about twice the AST's depth.

## Consequences

- A regression test compiles a 256-deep input on a thread with a 1 MiB stack, which is Rust's `wasm32` default. If it fails, the fix is to lower the limit.
- The test-only `Deserialize` feature uses serde_json's `unbounded_depth` mode, because real ELM is deeper than serde_json's default limit of 128.
- Emitting statements in source order differs from the translator's compile order. Differential Tests match statements by key (ADR 0004), so this is not a Deviation.
- The decisions are recorded on [Compiler passes and intermediate trees](https://github.com/mgramigna/elmforge/issues/29).
