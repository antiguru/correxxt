#!/bin/sh
# Setup script: gives the method-body tests (one process each) one API service directory of
# their own for this run.
# Its `RexxQueue create` row is stable only against a service no other test holds open, and
# the target directory's shared service is held open by whichever test last left a queue.
# Under `cargo test`, where binaries run one after another, the shared service is used.
# The directory is a fresh one under the temporary directory, not the target directory: the
# service's socket lives in it, a Unix socket path is bounded, and a `REXX_API_DIR` whose socket
# path does not fit is passed over for another directory, which would not be this run's.
set -eu
tmp=${TMPDIR:-/tmp}
find "$tmp" -maxdepth 1 -name 'rxa-mb.*' -user "$(id -u)" -mmin +120 -exec rm -rf {} + 2>/dev/null || true
dir=$(mktemp -d "$tmp/rxa-mb.XXXXXX")
socket=$dir/rxapi.2.sock
if [ "${#socket}" -gt 107 ]; then
    echo "method-bodies-api.sh: the API socket path $socket is over 107 bytes; set TMPDIR to a shorter directory" >&2
    rmdir "$dir"
    exit 1
fi
echo "REXX_API_DIR=$dir" >> "$NEXTEST_ENV"
