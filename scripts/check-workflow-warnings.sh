#!/bin/sh
# Fails unless every workflow turns rustc's and rustdoc's warnings into errors for all its jobs.
#
# Each workflow sets `RUSTFLAGS: -D warnings` and `RUSTDOCFLAGS: -D warnings` in its top-level
# `env`. A job or step may set either again only to add flags after `-D warnings`, as a job that
# builds with a `--cfg` does. The toolchain action's `rustflags` input is refused: the action
# writes it only where `RUSTFLAGS` is unset, so under the top-level value it would be dropped.
# The action's own `build-warnings` default is not relied on, since a cargo older than its
# `build.warnings` setting ignores it, and jobs that install their toolchain with rustup get none.
set -eu
cd "$(git rev-parse --show-toplevel)"
status=0
for f in .github/workflows/*.yml; do
  if ! awk '
    /^env:[[:space:]]*$/ { top = 1; next }
    /^[^[:space:]#]/ { top = 0 }
    top && /^  RUSTFLAGS: -D warnings[[:space:]]*$/ { r = 1 }
    top && /^  RUSTDOCFLAGS: -D warnings[[:space:]]*$/ { d = 1 }
    END { exit !(r && d) }
  ' "$f"; then
    echo "$f: the top-level env must set RUSTFLAGS and RUSTDOCFLAGS to -D warnings" >&2
    status=1
  fi
  bad=$(grep -nE '^[[:space:]]+(RUSTFLAGS|RUSTDOCFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_ENCODED_RUSTDOCFLAGS|rustflags):' "$f" \
    | grep -vE '^[0-9]+:[[:space:]]+(RUSTFLAGS|RUSTDOCFLAGS): -D warnings([[:space:]]|$)' || true)
  if [ -n "$bad" ]; then
    echo "$f: these lines set flags without -D warnings first, or use the action's rustflags input:" >&2
    echo "$bad" >&2
    status=1
  fi
done
exit "$status"
