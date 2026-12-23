#!/usr/bin/env bash
# Controls for the standalone filter's name check, run through its CLI.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
rexx=$(command -v "${REXX:-rexx}")
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"

# The tier comments of the filter below; a prose line whose first word names no binary is not
# one of them.
tiers='# source: prose, not a tier line
# a::wholly: oracle: the whole binary (2 tests)
# a::mixed: source: one test (1 test)'
# config FILTER_LINES [TIERS]: a nextest config whose standalone profile has that filter, under
# the comment lines TIERS (the tiers above by default).
config() {
    printf '[profile.default]\nfailure-output = "final"\n\n%s\n[profile.standalone]\n' "${2-$tiers}"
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
# check STATUS TEXT [LIST]: the check of nextest.toml answers STATUS and prints a line that is
# TEXT.
check() {
    local status=0
    "$rexx" "$here/check_standalone_filter.rex" nextest.toml < "${3:-list.txt}" > out.txt 2>&1 ||
        status=$?
    if [ "$status" != "$1" ] || ! grep -qxF -- "$2" out.txt; then
        echo "FAIL: expected status $1 and the line '$2', got status $status:" >&2
        sed 's/^/    /' out.txt >&2
        failures=$((failures + 1))
    fi
}
# expect STATUS TEXT FILTER [LIST]: as check, with a config whose filter is FILTER.
expect() {
    config "$3" > nextest.toml
    check "$1" "$2" "${4:-list.txt}"
}

# Entries in all three shapes are read, and a filter of existing names passes.
expect 0 'All 3 entries of the standalone filter name a test of the list' "$filter"
expect 1 '  binary a::mixed, test onee' "${filter/=one)/=onee)}"
expect 1 '  binary a::wholy, test (whole binary)' "${filter/a::wholly/a::wholy}"
expect 1 '  binary a::other, test one' "${filter/a::mixed/a::other}"
expect 1 '  binary (any), test nowhere' "${filter/=everywhere/=nowhere}"
# The tier comments must count what the filter holds: a whole binary's tests in the list, a
# binary's entries otherwise; every binary needs a line with a count, and a line names an entry.
expect_tiers() {
    config "$filter" "$2" > nextest.toml
    check 1 "$1"
}
expect_tiers '  binary a::mixed: the tier lines count 2, the filter holds 1' \
    "${tiers/one test (1 test)/one test (2 tests)}"
expect_tiers '  binary a::wholly: the tier lines count 1, the filter holds 2' \
    "${tiers/the whole binary (2 tests)/the whole binary (1 test)}"
expect_tiers '  binary a::wholly: no tier line' "$(printf '%s\n' "$tiers" | grep -v wholly)"
expect_tiers 'check_standalone_filter: the tier line of a::mixed states no count: # a::mixed: source: one test' \
    "${tiers/ (1 test)/}"
expect_tiers '  binary a::other: a tier line, but no entry names it' \
    "$(printf '%s\n# a::other: oracle: no entry (1 test)' "$tiers")"
# Counts in one line add up, as `oracle (1 test), source (1 test)` does.
config "$filter" "${tiers/the whole binary (2 tests)/oracle (1 test), source (1 test)}" > nextest.toml
check 0 'All 3 entries of the standalone filter name a test of the list'
# An unknown entry shape and a missing wrapper are refused.
expect 1 'check_standalone_filter: not an entry of the filter: | test(/every/)' \
    "${filter/| test(=everywhere)/| test(/every/)}"
expect 1 'check_standalone_filter: not an entry of the filter: | test(=everywhere) or more' \
    "${filter/| test(=everywhere)/| test(=everywhere) or more}"
expect 1 'check_standalone_filter: the filter must be `not (` entries `)`, one entry per line' \
    'binary_id(=a::wholly)'
# Three entry lines without the `not (` ... `)` wrapper are refused, not read as entries.
expect 1 'check_standalone_filter: the filter must be `not (` entries `)`, one entry per line' \
    "$(printf 'binary_id(=a::wholly)\n| test(=x)\n| test(=everywhere)')"
# A list line without a test name is refused, not read as a binary.
printf 'a::wholly\n' > binary-only.txt
expect 1 'check_standalone_filter: not a line of a oneline test list: a::wholly' \
    "$filter" binary-only.txt
# A list made with colour codes is refused by name rather than as unresolved entries.
printf 'a::wholly x\n\033[35ma::mixed\033[0m one\n' > colour.txt
expect 1 'check_standalone_filter: the test list has terminal colour codes; list it with --color never' \
    "$filter" colour.txt
# It fails closed: an empty list finds nothing, and a config without the filter is refused.
: > empty.txt
expect 1 'The standalone filter names tests that are not in the list:' "$filter" empty.txt
printf '[profile.standalone]\ninherits = "ci"\n' > nextest.toml
check 1 'check_standalone_filter: the [profile.standalone] table in nextest.toml has no default-filter'
# Only a multi-line literal string is read: a basic or one-line literal string is refused.
printf '[profile.standalone]\ndefault-filter = "not (\\n  test(=everywhere)\\n)"\n' > nextest.toml
check 1 'check_standalone_filter: the default-filter in nextest.toml is not a multi-line literal string'
printf "[profile.standalone]\ndefault-filter = 'test(=everywhere)'\n" > nextest.toml
check 1 'check_standalone_filter: the default-filter in nextest.toml is not a multi-line literal string'
# A second default-filter, or a second standalone table, is refused rather than one of them
# being read.
gone="'''
not (
  test(=gone)
)
'''"
{ config "$filter"; printf '[profile.standalone]\ndefault-filter = %s\n' "$gone"; } > nextest.toml
check 1 'check_standalone_filter: [profile.standalone] appears twice in nextest.toml'
{ printf '[profile.standalone]\ndefault-filter = %s\n' "$gone"
  config "$filter" | sed '1,/^\[profile\.standalone\]$/d'; } > nextest.toml
check 1 'check_standalone_filter: default-filter appears twice in [profile.standalone] in nextest.toml'
# Another key's multi-line string is skipped whole, so a filter inside it is not read.
{ printf '%s\n[profile.standalone]\nnote = """\ndefault-filter = %s\n"""\n' "$tiers" "$gone"
  config "$filter" | sed '1,/^\[profile\.standalone\]$/d'; } > nextest.toml
check 0 'All 3 entries of the standalone filter name a test of the list'
# TOML allows no control character but tab and newline in a literal string.
config "$(printf '%s\f' "$filter")" > nextest.toml
check 1 'check_standalone_filter: the default-filter string in nextest.toml holds a control character'
if [ "$failures" != 0 ]; then
    echo "$failures check(s) failed" >&2
    exit 1
fi
echo "check_standalone_filter: all checks passed"
