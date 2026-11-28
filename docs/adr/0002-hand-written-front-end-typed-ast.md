# Hand-written front end over a spanned typed AST

The lexer and parser are hand-written: recursive descent with two Pratt tiers that mirror the grammar's `expression` over `expressionTerm`. They have no parser-generator or combinator dependency, and the HL7 1.5.3 ANTLR grammar serves only as the reference they are checked against. They build a spanned typed AST of `Box`ed nodes and also return the full token stream, trivia included. The AST is not a lossless CST and does not mirror ANTLR's rule-context nesting. CQL needs at most about 5 tokens of lookahead and no backtracking. Its real difficulties are keyword tiers that depend on position, multi-word tokens, and greedy trailing expressions, and direct control handles those better than a generator or a combinator library. A lossless tree (Rowan) mainly helps editors and formatters, which are out of scope, while the retained token stream keeps that door open.

## Considered options

- **Generated ANTLR parser (antlr4rust)**: the most faithful to the grammar, but it puts a JVM in the regeneration workflow, has an unproven `wasm32` runtime, and recovers from errors poorly.
- **Chumsky**: good built-in recovery, but it adds a dependency and struggles with timing phrases and position-dependent keyword tiers.
- **Logos lexer**: its regex-DFA model can't express single-space multi-word tokens or date-literal backoff cleanly.
- **Rowan CST with typed views**: lossless, but its cost only pays off for editor tooling.

## Consequences

- The lexer reproduces ANTLR's tokenization exactly: longest-match multi-word tokens with exactly one space (`or onset` lexes as `or on` + `set`) and longest match with backoff for date/time literals. The lexer takes the language version as an input.
- The parser, not the lexer, decides by position whether a keyword is an identifier.
- If annotations and locators are emitted, they are rebuilt from the spans of the AST nodes that produce ELM, plus the token stream. Where they can't match ANTLR's chunk boundaries, the mismatch becomes a recorded Deviation instead of reshaping the AST.
