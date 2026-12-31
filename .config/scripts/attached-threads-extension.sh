#!/bin/sh
# Compile the attached-threads fixture once, for this nextest invocation.
# Nextest runs setup scripts in the actual (possibly remapped) workspace root.
# Use g++ from PATH, including the ci/m32 wrapper for a native i686 run.
set -eu

root=$(pwd -P)
tmp=$(cd "${TMPDIR:-/tmp}" && pwd -P)
dir=$(mktemp -d "$tmp/rexx-attach.XXXXXX")
trap 'rm -rf "$dir"' EXIT
g++ "-I$root/include" "-I$root/include/platform/unix" \
    "$root/src/correxxt/tests/attached_threads/attach.cpp" \
    -shared -fPIC -O1 -static-libstdc++ -pthread -o "$dir/libattach.so"

# Nextest has no teardown scripts. As with method-bodies-api.sh, leave a
# watcher that removes this invocation's private directory once nextest exits.
nextest=$PPID
(
    while kill -0 "$nextest" 2>/dev/null; do
        sleep 1
    done
    rm -rf "$dir"
) </dev/null >/dev/null 2>&1 &
echo "CORREXXT_TEST_ATTACH_LIBRARY=$dir/libattach.so" >> "$NEXTEST_ENV"
trap - EXIT
