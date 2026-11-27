# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON. Elmforge is a companion to [Efficacy](https://github.com/mgramigna/efficacy), which executes ELM.

This repository is a scaffold; compilation is not implemented yet. The first target is the CQL 1.5.3 normative core.

## Getting started

```sh
cargo test
node tools/spec/lookup.ts "function resolution"
```

Rust builds need only Cargo and the Rust toolchain. Spec lookup requires Node.js 24 or later and, on a fresh machine, access to the pinned upstream sources. See [spec/README.md](spec/README.md) for details.
