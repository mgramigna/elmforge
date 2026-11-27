# Elmforge

Elmforge is a from-scratch native Rust compiler for HL7 Clinical Quality Language (CQL). It emits ELM JSON. Efficacy is a separate execution engine and one consumer of that output; neither project should require the other to build.

## Rust

Run `tools/check.sh` before finishing Rust changes; it runs the same fmt, clippy (`-D warnings`), test, and rustdoc gates as CI. `tools/check.sh --fix` applies fmt and machine-fixable clippy suggestions first. Use public compiler behavior for regression tests and benchmark performance changes in release mode.

Lints live in `Cargo.toml` `[lints]` (clippy pedantic, no `unsafe`, no `unwrap`/`expect`/`panic`/printing outside tests). Report invalid CQL as diagnostics, never panics. Fix lints rather than silencing them; when an exception is justified, use `#[expect(lint, reason = "...")]`, not `#[allow]`. The toolchain is pinned in `rust-toolchain.toml`; bump it in its own change and fix any new lints there.

## CQL spec

Use the [cql-spec skill](.agents/skills/cql-spec/SKILL.md) before planning, implementing, or reviewing parsing, type checking, or ELM emission. Target the **CQL 1.5.3 normative core** first; gate 2.0 features by language version. The indexed 2.0 publication is a lookup aid, not the 1.5.3 grammar or schema. Generate the local spec with `node tools/spec/lookup.ts <name>`; keep generated files ignored and unmodified.

Use official conformance cases for end-to-end behavior and a pinned reference translator for differential tests of ELM output. Keep the reference implementation out of the compiler's runtime dependencies.

## References and workflow

- **Upstream source:** Use [reference-repos](.agents/skills/reference-repos/SKILL.md) for crate APIs and reference implementations. Match crate source to `Cargo.lock`; see `references.toml` for pinned CQL references.
- **Issues:** Read [issue-tracker.md](docs/agents/issue-tracker.md) before filing, reading, or updating tickets.
- **Triage:** Read [triage-labels.md](docs/agents/triage-labels.md) when triaging issues.
- **Domain:** Read [domain.md](docs/agents/domain.md) before exploring terminology or design decisions.
