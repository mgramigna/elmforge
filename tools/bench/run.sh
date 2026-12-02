#!/usr/bin/env bash
# The performance baseline (#64): Elmforge's divan benchmarks in release mode, then the Reference Translator
# over the same workloads, on this machine. Usage: tools/bench/run.sh
#
#   (a) every Conformance Suite Library in tests/corpus/conformance/, one test per Library, compiled in-process
#   (b) one Library of a chain of 1,000 defines
#   (c) a CLI cold start: one fresh process compiling the whole Conformance corpus and writing its ELM
#   (d) the FHIR 4.0.1 Model Info loaded on its own (Elmforge only)
#
# Needs Cargo and Node 24; the translator side installs its pinned version when it is missing.
# There are no targets: the numbers are a reference for later work.
set -euo pipefail
cd "$(dirname "$0")/../.."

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

echo "## Reference Translator"
echo
node tools/bench/translator.ts
