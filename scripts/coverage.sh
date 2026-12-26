#!/bin/bash
# Runs the workspace's tests on a build that counts the lines it runs, and writes the counts of all
# their processes to DIRECTORY/lines.lcov. scripts/coverage_summary.py reads that file.
#
# Usage: coverage.sh DIRECTORY [NEXTEST-ARGUMENT...]
#
# It builds into the usual target directory, which it leaves full of instrumented binaries, so set
# CARGO_TARGET_DIR to keep your own build. It needs cargo-nextest, the `llvm-tools` component and what
# the tests need (docs/developing.md). DIRECTORY must be empty or new. A failing test is listed in
# DIRECTORY/failed.txt and ends the script neither early nor with an error.
set -euo pipefail
if [ "$#" -lt 1 ]; then
    echo "usage: coverage.sh DIRECTORY [NEXTEST-ARGUMENT...]" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
shift
if [ -n "$(ls -A "$out")" ]; then
    echo "coverage.sh: $out is not empty" >&2
    exit 2
fi
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
tools=$(dirname "$(rustc --print target-libdir)")/bin
if [ ! -x "$tools/llvm-cov" ]; then
    echo "coverage.sh: no llvm-cov; run 'rustup component add llvm-tools'" >&2
    exit 2
fi

# `%c` keeps the counters in the mapped file from the start, and the flag lets them live there. Without
# the two, a process writes its counts when it exits, so one that a test kills, or whose file size a
# test limits, leaves nothing. `%8m` shares eight files among the processes of a binary.
export RUSTFLAGS="${RUSTFLAGS:--D warnings} -C instrument-coverage -C llvm-args=-runtime-counter-relocation"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
tests=(--locked --workspace --features correxxt/nightly --profile ci)
# What build scripts, macros and the listing of the tests run is not what the tests run.
export LLVM_PROFILE_FILE="$out/build/%8m.profraw"
cargo build --locked --workspace --bins --features correxxt/nightly
cargo nextest list "${tests[@]}" > /dev/null

export LLVM_PROFILE_FILE="$out/run/%c%8m.profraw"
status=0
cargo nextest run "${tests[@]}" --no-fail-fast --status-level fail --final-status-level fail \
    --color never "$@" 2>&1 | tee "$out/tests.log" || status=$?
# nextest exits with 100 where it ran the tests and some failed.
if [ "$status" -ne 0 ] && [ "$status" -ne 100 ]; then
    exit "$status"
fi
sed -nE 's/^ +(FAIL|TIMEOUT|SIG[A-Z]+) +\[[^]]*\] +(\([^)]*\) +)?(.*)$/\3/p' "$out/tests.log" | sort -u > "$out/failed.txt"

unset LLVM_PROFILE_FILE
# A process killed while it opens its file leaves one that cannot be read.
"$tools/llvm-profdata" merge --sparse --failure-mode=all -o "$out/run.profdata" "$out"/run/*.profraw 2> "$out/merge.log"
# Every binary and library with counters, once, whatever names cargo linked it under.
objects=()
while IFS= read -r file; do
    objects+=(--object "$file")
done < <(find "$target/debug" -type f \( -perm -u+x -o -name '*.so' \) -size +100k \
    ! -name 'build-script*' ! -name 'build_script*' -exec grep -q __llvm_covmap {} \; \
    -printf '%i\t%p\n' | sort -u -k1,1 | cut -f2-)
"$tools/llvm-cov" export --format=lcov --instr-profile="$out/run.profdata" "${objects[@]}" \
    --ignore-filename-regex='/(\.cargo|\.rustup|rustc)/' > "$out/lines.lcov" 2> "$out/export.log"
rm -r "$out/run" "$out/build" "$out/run.profdata"
echo "$out/lines.lcov"
