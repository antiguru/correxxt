#!/usr/bin/env bash
# Linux native package check. The gate loads one shared object in both interpreters.
# An ordinary checkout can check correxxt alone without the upstream trees.
set -euo pipefail
cd "$(dirname "$0")/.."
ulimit -v 8388608
oracle_check=true
build=true
for arg in "$@"; do
    case "$arg" in
        --correxxt-only) oracle_check=false ;;
        --skip-build) build=false ;;
        *) echo "usage: $0 [--correxxt-only] [--skip-build]" >&2; exit 2 ;;
    esac
done
if "$build"; then
    cargo build --locked -p correxxt -p correxxt-capi -p correxxt-capi-rxapi \
        -p correxxt-macros --lib --bin rexx --example rxcounter
fi
profile=$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)
oracle="$PWD/third_party/oracle"
program="$PWD/src/macros/examples/rxcounter.rex"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$profile/examples/librxcounter.so" "$work/"
cd "$work"
mkdir api
REXX_API_DIR="$work/api" LD_LIBRARY_PATH="$work:$profile" \
    "$profile/rexx" "$program" >correxxt.out
if "$oracle_check"; then
    mkdir runtime
    XDG_RUNTIME_DIR="$work/runtime" PATH="$oracle/bin:$PATH" LD_LIBRARY_PATH="$work:$oracle/lib" \
        "$oracle/bin/rexx" "$program" >oracle.out
    diff -u oracle.out correxxt.out
fi
diff -u - correxxt.out <<'EXPECTED'
00FF 123 b
1 0
LIT
88.901 88.909
88.909 88.922
88.909 40.1
0 4 2 0 1 00FF
3 001 1 00FF
fallback 2 1 00FF
88.914 88.914
88.909 88.914
123.5E+3 0.46
0
1 0
88.902 34.901
2
5 12
88.907 40.1 6
88.901
1
88.907 4 1 0 18446744073709551615 bad
00FF 1
88.901 88.914
1 1
70
93.900 7
80
EXPECTED
