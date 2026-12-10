#!/usr/bin/env bash
# Checks that the ELF programs and shared libraries directly in a directory need no glibc newer
# than a floor, for the release workflow (`.github/workflows/release.yml`):
#
#   check-glibc-floor.sh FLOOR DIR
#
# FLOOR  the newest glibc version the release may need, such as 2.39.
# DIR    Cargo's output directory of the release build, such as target/release.
#
# A program or library needs every glibc symbol version that its version-needs table lists without
# the WEAK flag: the dynamic loader refuses to load it where one is missing. Versions that only weak
# references need are left out, since the loader accepts those as missing. The binaries need the
# versions of the glibc that linked them, so a newer build host raises the floor; this check makes
# that a failure instead of a release that no longer loads where the user guide says it does.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 FLOOR DIR" >&2
  exit 2
fi
floor=$1
dir=$2

checked=0
status=0
while IFS= read -r -d '' f; do
  head -c 4 "$f" | grep -q $'^\x7fELF' || continue
  checked=$((checked + 1))
  # The version-needs entries of glibc's own libraries, without those marked WEAK.
  needs=$(readelf -V --wide "$f" |
    sed -n '/^Version needs section/,/^Version/p' |
    grep -v 'Flags: WEAK' |
    grep -o 'Name: GLIBC_[0-9.]*' | sed 's/^Name: GLIBC_//' | sort -uV || true)
  newest=$(printf '%s\n' "$needs" | tail -n 1)
  if [ -z "$newest" ]; then
    echo "$f: needs no versioned glibc"
    continue
  fi
  echo "$f: needs glibc $newest"
  if [ "$(printf '%s\n%s\n' "$floor" "$newest" | sort -V | tail -n 1)" != "$floor" ]; then
    echo "::error file=$f::$f needs glibc $newest, newer than the floor $floor"
    status=1
  fi
done < <(find "$dir" -maxdepth 1 -type f \( -name '*.so' -o -perm -u+x \) -print0)

if [ "$checked" -eq 0 ]; then
  echo "::error::no ELF program or library in $dir"
  exit 1
fi
exit "$status"
