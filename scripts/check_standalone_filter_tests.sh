#!/usr/bin/env bash
# Controls for the standalone filter's name check, run through its CLI.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
rexx=$(command -v "${REXX:-rexx}")
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"

# config FILTER_LINES: a nextest config whose standalone profile has that filter.
config() {
    printf '[profile.default]\nfailure-output = "final"\n\n[profile.standalone]\n'
    printf 'inherits = "ci"\ndefault-filter = '"'''"'\n%s\n'"'''"'\n\n[profile.other]\n' "$1"
}
filter='not (
  binary_id(=a::wholly)
  | test(=everywhere)
  | (binary_id(=a::mixed) & test(=one))
)'
cat > list.txt <<'LIST'
a::wholly x
a::wholly y
a::mixed one
a::mixed two
a::mixed everywhere
a::other everywhere
LIST

failures=0
# expect STATUS TEXT FILTER [LIST]: the check answers STATUS and prints a line that is TEXT.
expect() {
    local status=0
    config "$3" > nextest.toml
    "$rexx" "$here/check_standalone_filter.rex" nextest.toml < "${4:-list.txt}" > out.txt 2>&1 ||
        status=$?
    if [ "$status" != "$1" ] || ! grep -qxF -- "$2" out.txt; then
        echo "FAIL: expected status $1 and the line '$2', got status $status:" >&2
        sed 's/^/    /' out.txt >&2
        failures=$((failures + 1))
    fi
}

# Entries in all three shapes are read, and a filter of existing names passes.
expect 0 'All 3 entries of the standalone filter name a test of the list' "$filter"
expect 1 '  binary a::mixed, test onee' "${filter/=one)/=onee)}"
expect 1 '  binary a::wholy, test (whole binary)' "${filter/a::wholly/a::wholy}"
expect 1 '  binary a::other, test one' "${filter/a::mixed/a::other}"
expect 1 '  binary (any), test nowhere' "${filter/=everywhere/=nowhere}"
# An unknown entry shape and a missing wrapper are refused.
expect 1 'check_standalone_filter: not an entry of the filter: | test(/every/)' \
    "${filter/| test(=everywhere)/| test(/every/)}"
expect 1 'check_standalone_filter: not an entry of the filter: | test(=everywhere) or more' \
    "${filter/| test(=everywhere)/| test(=everywhere) or more}"
expect 1 'check_standalone_filter: the filter must be `not (` entries `)`, one entry per line' \
    'binary_id(=a::wholly)'
# A list made with colour codes is refused by name rather than as unresolved entries.
printf 'a::wholly x\n\033[35ma::mixed\033[0m one\n' > colour.txt
expect 1 'check_standalone_filter: the test list has terminal colour codes; list it with --color never' \
    "$filter" colour.txt
# It fails closed: an empty list finds nothing, and a config without the filter is refused.
: > empty.txt
expect 1 'The standalone filter names tests that are not in the list:' "$filter" empty.txt
printf '[profile.standalone]\ninherits = "ci"\n' > nextest.toml
status=0
"$rexx" "$here/check_standalone_filter.rex" nextest.toml < list.txt > out.txt 2>&1 || status=$?
if [ "$status" != 1 ] || ! grep -qF 'has no default-filter' out.txt; then
    echo "FAIL: a profile without a default-filter answered $status" >&2
    failures=$((failures + 1))
fi
if [ "$failures" != 0 ]; then
    echo "$failures check(s) failed" >&2
    exit 1
fi
echo "check_standalone_filter: all checks passed"
