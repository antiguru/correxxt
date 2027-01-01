#!/usr/bin/env bash
# Linux gate. Build one shared object and load it with both interpreters.
set -euo pipefail
cd "$(dirname "$0")/.."
ulimit -v 8388608
cargo build --locked -p correxxt -p correxxt-capi -p correxxt-capi-rxapi \
    -p correxxt-macros --lib --bin rexx --example rxcounter
profile=$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)
oracle="$PWD/third_party/oracle"
program="$PWD/src/macros/examples/rxcounter.rex"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$profile/examples/librxcounter.so" "$work/"
cd "$work"
mkdir api runtime
REXX_API_DIR="$work/api" LD_LIBRARY_PATH="$work:$profile" \
    "$profile/rexx" "$program" >correxxt.out
XDG_RUNTIME_DIR="$work/runtime" PATH="$oracle/bin:$PATH" LD_LIBRARY_PATH="$work:$oracle/lib" \
    "$oracle/bin/rexx" "$program" >oracle.out
diff -u oracle.out correxxt.out
diff -u - correxxt.out <<'EXPECTED'
00FF 123 b
1 0
LIT
88.901 88.909
88.909 88.922
88.909 40.1
2
5 12
40.1 6
88.901
1
EXPECTED
