# Benchmarks

`tools/bench/run.sh` runs Elmforge's divan benches, then `compare.ts`, which runs every other CQL-to-ELM translator over the same workloads on the same machine. Results from different machines are not comparable, so run the whole thing on one machine and publish it as one set.

| Key      | Translator                                                                         | Harness          |
| -------- | ---------------------------------------------------------------------------------- | ---------------- |
| `js`     | Reference Translator, JavaScript build (`@cqframework/cql`, pinned in `tools/oracle/pin.ts`) | `translator.ts`  |
| `jvm`    | Reference Translator, JVM build (`org.cqframework:cql-to-elm-jvm`, same version)    | `jvm/`           |
| `dotnet` | Firely CQL SDK's translator (`Hl7.Cql.CqlToElm`)                                    | `dotnet/`        |
| `dart`   | fhir-fli `cql` (Dart)                                                              | `dart/`          |

The workloads, (a) to (f), are described at the top of `compare.ts`.

## What differs between the harnesses

- **Model Info.** `js`, `jvm`, and Elmforge load the FHIR 4.0.1 Model Info from `crates/elmforge-cli/bundled/`. `dotnet` and `dart` have no hook for that and use their own built-in copies, so (d) is not a like-for-like comparison for them: Dart's model is compiled into the program.
- **Includes.** `js` and `jvm` resolve includes through a source provider, as Elmforge does. Firely's toolkit has no provider, so its harness passes in the measure and every Library it includes. `dart` translates each Library on its own, without resolving or type-checking the Libraries it includes, and it emits almost no result types. Its harness translates the measure and each included Library separately, so it handles the same source, but it does less work than the others.
- **Errors.** A workload a translator crashes on, or reports an error for, is shown as `fails`, not timed. "Measures compiled" counts the measures a translator compiled without errors. It is not a check that the ELM is correct.

## Running on macOS

Install the toolchains with Homebrew:

```sh
brew install node openjdk maven dotnet dart-lang/dart/dart
```

`openjdk` is keg-only. Put it on `PATH` for the run:

```sh
export PATH="$(brew --prefix openjdk)/bin:$PATH"
```

Then, from the repository root:

```sh
node tools/bench/compare.ts --samples 1 --warm-ups 1 --measures BreastCancerScreeningsFHIR   # a quick check, ~1 minute
tools/bench/run.sh > results.md                                                               # the full run
```

The full run takes a while: each of the 5 samples runs every translator over every workload in fresh processes. Close other apps and keep the machine on power while it runs. Progress goes to stderr, and the tables go to stdout.

A translator whose toolchain is missing is skipped with a message, and the others still run. `--only js,jvm` limits the run to the translators you name.

Published runs live in [`results/`](results/), one file per machine. The README's Performance table quotes [`results/apple-m3-max.md`](results/apple-m3-max.md).
