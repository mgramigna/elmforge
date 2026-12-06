#!/usr/bin/env bash
# The performance baseline (#64, #97): Elmforge's divan benchmarks in release mode, then every other CQL-to-ELM
# translator over the same workloads (tools/bench/compare.ts), on this machine. Usage: tools/bench/run.sh [--elmforge-only]
#
#   (a) every Conformance Suite Library in tests/corpus/conformance/, one test per Library, compiled in-process
#   (b) one Library of a chain of 1,000 defines
#   (c) a CLI cold start: one fresh process compiling the whole Conformance corpus and writing its ELM
#   (d) the FHIR 4.0.1 Model Info loaded on its own
#   (e) each measure in tests/corpus/measures/ in-process, with its includes and its own Model Info load
#   (f) a CLI cold start per measure: one fresh process each, writing the measure's ELM
#
# `--elmforge-only` skips the other translators, which need a strong machine: (d) to (f) build FHIR once per
# translation. Needs Cargo and Node 24; each other translator also needs its toolchain and is skipped without it
# (see tools/bench/README.md).
# There are no targets: the numbers are a reference for later work.
set -euo pipefail
cd "$(dirname "$0")/../.."

case "${1:-}" in
  "" | --elmforge-only) ;;
  *)
    echo "usage: tools/bench/run.sh [--elmforge-only]" >&2
    exit 2
    ;;
esac

echo "## Machine"
echo
echo "- OS: $(uname -srm)"
if [[ -r /proc/cpuinfo ]]; then
  echo "- CPU: $(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo | head -n 1) ($(nproc) threads)"
  echo "- Memory: $(awk '/MemTotal/ { printf "%.0f GiB", $2 / 1048576 }' /proc/meminfo)"
elif command -v sysctl > /dev/null; then
  echo "- CPU: $(sysctl -n machdep.cpu.brand_string) ($(sysctl -n hw.ncpu) threads)"
  echo "- Memory: $(( $(sysctl -n hw.memsize) / 1073741824 )) GiB"
fi
echo "- $(rustc --version)"
echo "- Node $(node --version)"
echo

echo "## Elmforge"
echo
cargo bench -p elmforge --bench baseline
cargo bench -p elmforge-cli --bench cold_start
echo

[[ "${1:-}" == "--elmforge-only" ]] && exit

echo "## Other translators"
echo
node tools/bench/compare.ts
