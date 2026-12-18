#!/bin/sh
# Setup script: gives the method-body tests (one process each) one API service directory of
# their own for this run.
# Its `RexxQueue create` row is stable only against a service no other test holds open, and
# the target directory's shared service is held open by whichever test last left a queue.
# Under `cargo test`, where binaries run one after another, the shared service is used.
# The directory is a fresh one under the temporary directory, not the target directory: the
# service's socket lives in it, a Unix socket path is bounded, and a `REXX_API_DIR` whose socket
# path does not fit is refused, so the script checks the length itself.
#
# The first test to reach the directory starts a daemon there, and a daemon that has served a
# client never exits on its own. Nextest runs no teardown, so this script leaves a watcher behind
# that waits for the nextest that ran it to end, then stops the daemon and removes the directory.
# A directory whose watcher did not get to it is stopped and removed by a later run.
set -eu

# Stops the daemon that holds the lock of directory $1, then removes the directory. The lock file
# names the daemon's process; it is signalled only while that process is still an `rxapi`.
stop_and_remove() {
    for lock in "$1"/rxapi.*.lock; do
        [ -f "$lock" ] || continue
        pid=$(cat "$lock" 2>/dev/null) || continue
        case $pid in
            '' | *[!0-9]*) continue ;;
        esac
        case $(ps -o comm= -p "$pid" 2>/dev/null) in
            rxapi | */rxapi) kill "$pid" 2>/dev/null || true ;;
        esac
    done
    rm -rf "$1"
}

tmp=${TMPDIR:-/tmp}
find "$tmp" -maxdepth 1 -name 'rxa-mb.*' -user "$(id -u)" -mmin +120 2>/dev/null |
    while IFS= read -r old; do
        stop_and_remove "$old"
    done
dir=$(mktemp -d "$tmp/rxa-mb.XXXXXX")
socket=$dir/rxapi.2.sock
if [ "${#socket}" -gt 107 ]; then
    echo "method-bodies-api.sh: the API socket path $socket is over 107 bytes; set TMPDIR to a shorter directory" >&2
    rmdir "$dir"
    exit 1
fi

nextest=$PPID
(
    while kill -0 "$nextest" 2>/dev/null; do
        sleep 1
    done
    stop_and_remove "$dir"
) </dev/null >/dev/null 2>&1 &

echo "REXX_API_DIR=$dir" >> "$NEXTEST_ENV"
