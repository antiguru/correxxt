#!/usr/bin/env bash
# Exercise the renderer through its CLI against an isolated tracked inventory.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
rexx=$(command -v "${REXX:-rexx}")
case "$rexx" in
    /*) ;;
    *) rexx="$PWD/$rexx" ;;
esac
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
repo="$scratch/inventory checkout"
mkdir -p "$repo/scripts" "$repo/corpus" "$repo/src/correxxt/tests/concurrency_tests"
mkdir -m 700 "$scratch/api"

export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export REXX_API_DIR="$scratch/api"
cp "$here/conformance_summary.rex" "$repo/scripts/"
cd "$repo/corpus"
printf '%s\n' 13624 > suite-revision.txt
cat > suite-groups.txt <<'LIST'
# ootest revision 13624
API/classic/CLASSIC
API/oo/METHOD
base/class/Stream
base/keyword/GUARD
extensions/sockets/TCPSocket
extensions/sockets/nested/Example
LIST
printf '  # included paths\n\nlang/one.rex\n\tlang/two.rex \t\nlang/three.rex\n \xc2\xa0lang/one.rex\n' > differential.txt
printf '  # excluded paths\n  lang/four.rex\tRecorded\tDeviation  \n' > unfiled.txt
printf 'LENGTH\timplemented\nBEEP\tlater-level\n' > builtin-status.txt
printf '1\tactive\t-\t-\n2\twithdrawn\t-\t-\n3\tuntestable\t-\t-\n' > deviations.tsv
cat > suite-licences.txt <<'TSV'
# ootest revision 13624
base/bif/LENGTH	TEST_A	Unspecified	Wording is unspecified
base/class/Stream	TEST_B	Deviation 1	Stream differs
base/keyword/GUARD	TEST_G	Deviation 1	Guard differs
base/keyword/GUARD	TEST_H	Deviation 1	Guard differs
TSV
cat > suite-not-run.txt <<'TSV'
# ootest revision 13624
base/rexxutil/platform/windows/SysIni	TEST_C	NotRun	restrictOS line 12
extensions/platform/windows/ole/OLEObject	TEST_D	NotRun	platform windows
utilities/rexx/rexx	TEST_U	NotRun	no terminal
samples/windows/sample	TEST_S	NotRun	platform windows
extensions/json/JSON	TEST_J	NotRun	platform windows
base/expressions/ARITH	TEST_X	NotRun	platform windows
base/source.file/SOURCE	TEST_Y	NotRun	platform windows
extensions/sockets/TCPSocket	*	Excluded	not shipped (#1245)
extensions/sockets/UDPSocket	*	Excluded	not shipped (#1245)
TSV
# The concurrency list names tests, not groups: GUARD's TEST_G and Stream's TEST_F move to the
# Concurrency area, and the other tests of those groups stay where their directory puts them.
cat > "$repo/src/correxxt/tests/concurrency_tests/derived-list.txt" <<'LIST'
base/class/Stream.testGroup TEST_F SysSleep
base/keyword/GUARD.testGroup TEST_G GUARD,REPLY
LIST
cd "$repo"
git init -q --object-format=sha1
git add scripts corpus src
pin=1111111111111111111111111111111111111111
git update-index --add --cacheinfo "160000,$pin,third_party/ooRexx"
git -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false commit -qm Inventory
commit=$(git rev-parse HEAD)
# The renderer reads the Git snapshot even if its source files are dirty.
printf '%s\n' 'uncommitted inventory edit' >> corpus/differential.txt

cd "$scratch"
cat > 'suite results.tsv' <<'TSV'
# ootest revision 13624
# groups base/class/Stream,API/oo/METHOD,base/keyword/GUARD,extensions/sockets/TCPSocket
group	test	row	oracle	crate
base/class/Stream	TEST_A	-	passed	passed
base/class/Stream	TEST_B	Deviation(1)	passed	not started
base/class/Stream	TEST_C	-	passed	failed
base/class/Stream	TEST_D	-	passed	blocked: timeout
base/class/Stream	TEST_E	-	passed	started
base/class/Stream	TEST_F	-	passed	passed
base/keyword/GUARD	TEST_G	-	passed	failed
base/keyword/GUARD	TEST_H	-	passed	passed
API/oo/METHOD	TEST_A	-	passed	blocked at load: no summary
extensions/sockets/TCPSocket	TEST_A	Excluded	passed	excluded: not shipped (#1245)
extensions/sockets/TCPSocket	TEST_B	Excluded	failed	excluded: not shipped (#1245)
# judged base/class/Stream
# judged API/oo/METHOD
# judged base/keyword/GUARD
# judged extensions/sockets/TCPSocket
# complete 4
TSV
shard() {
    printf 'correxxt differential corpus report -- corpus/differential.txt -- shard %s of 2\n' "$1"
    printf 'mode: STRICT (the gate) -- REXX_CORPUS_GATE is set\n%s of %s matching\n' "$2" "$3"
}
shard 0 1 2 > 'corpus first.log'
{ cat 'corpus first.log'; shard 1 1 1; } > 'corpus complete.log'

render() {
    "$rexx" "$repo/scripts/conformance_summary.rex" "$@" > summary.md 2> summary.err
}
shows() {
    grep -Fqx -- "$1" summary.md
}
clean_stderr() {
    if test -s summary.err; then
        cat summary.err >&2
        return 1
    fi
}
rejects() {
    local needle=$1
    shift
    local status=0
    render "$@" || status=$?
    test "$status" = 1
    test ! -s summary.md
    grep -Fq -- "$needle" summary.err
}

render
clean_stderr
shows "- Correxxt inventory commit \`$commit\`"
shows "- ooRexx pin \`$pin\` from \`third_party/ooRexx\`"
shows '- ooTest pin r13624'
shows '- 3 programs are listed in `differential.txt`.'
shows '- `deviations.tsv` lists 2 active (1 of them untestable) and 1 withdrawn Deviations.'
shows '| later-level | 1 | BEEP |'
shows '| Built-in functions | 0 | 1 | 0 | 0 |'
shows '| Streams | 1 | 0 | 0 | 0 |'
shows '| Concurrency | 1 | 0 | 0 | 0 |'
shows '| Keywords | 1 | 0 | 0 | 0 |'
shows '| Utilities | 0 | 0 | 1 | 0 |'
shows '| Samples | 0 | 0 | 1 | 0 |'
shows '| Other extensions | 0 | 0 | 1 | 0 |'
shows '| Expressions | 0 | 0 | 1 | 0 |'
shows '| Runtime and source | 0 | 0 | 1 | 0 |'
shows '| RexxUtil | 0 | 0 | 1 | 0 |'
shows '| Platform extensions | 0 | 0 | 1 | 0 |'
shows '| ooSockets | 0 | 0 | 0 | 2 |'
shows '| RexxUtil | NotRun | restrictOS line 12 | 1 |'
shows '| ooSockets | Excluded | not shipped (#1245) | 2 |'
shows $'| lang/four.rex | Recorded\tDeviation |'
shows 'No strict corpus log supplied.'
shows 'No ooTest per-test report supplied.'
if grep -Fq 'Program comparisons reported' summary.md; then exit 1; fi

render --run-commit="$commit" --corpus-log 'corpus first.log' --suite-report 'suite results.tsv'
clean_stderr
shows 'Strict differential reports cover 1 of 2 shards.'
shows '| 2 | 1 | 1 |'
shows 'ooTest r13624, selected groups (base/class/Stream,API/oo/METHOD,base/keyword/GUARD,extensions/sockets/TCPSocket), the run complete over 4 groups. These are per-test outcomes as recorded by the suite gate.'
shows '| Streams | correxxt | 4 | 1 | 1 | 1 | 1 | 0 | 1 | 0 |'
shows '| Streams | ooRexx | 5 | 5 | 0 | 0 | 0 | 0 | 0 | 0 |'
shows '| Native API | correxxt | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 |'
shows '| Concurrency | correxxt | 2 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |'
shows '| Concurrency | ooRexx | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 |'
shows '| Keywords | correxxt | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |'
shows '| ooSockets | correxxt | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 |'
shows '| ooSockets | ooRexx | 2 | 1 | 1 | 0 | 0 | 0 | 0 | 0 |'

render --run-commit "$commit" --corpus-log 'corpus complete.log'
clean_stderr
shows 'Strict differential reports cover 2 of 2 shards.'
shows '| 3 | 2 | 1 |'

sed $'s/$/\r/' 'corpus complete.log' > crlf.log
render --run-commit "$commit" --corpus-log crlf.log
clean_stderr
shows 'Strict differential reports cover 2 of 2 shards.'

# A record of every group is called that only with its completion lines: one valid row of a run
# of every group, without them, is unverified.
cat > 'one row.tsv' <<'TSV'
# ootest revision 13624
# groups all
group	test	row	oracle	crate
API/classic/CLASSIC	TEST_01_CREATE_QUEUE	-	passed	passed
TSV
render --run-commit "$commit" --suite-report 'one row.tsv'
clean_stderr
shows 'ooTest r13624, all groups, unverified: the record has no completion line. These are per-test outcomes as recorded by the suite gate.'
{ cat 'one row.tsv'; printf '# judged API/classic/CLASSIC\n# judged base/class/Stream\n# judged API/oo/METHOD\n# judged base/keyword/GUARD\n# judged extensions/sockets/TCPSocket\n# judged extensions/sockets/nested/Example\n# complete 6\n'; } > complete.tsv
render --run-commit "$commit" --suite-report complete.tsv
clean_stderr
shows 'ooTest r13624, all groups, the run complete over 6 groups. These are per-test outcomes as recorded by the suite gate.'

# Same count but a different path (and no rows in the substituted group).
sed 's/# judged extensions\/sockets\/TCPSocket/# judged extensions\/sockets\/UDPSocket/' complete.tsv > invalid.tsv
rejects 'group census differs' --run-commit "$commit" --suite-report invalid.tsv
sed '/# judged extensions\/sockets\/TCPSocket/d; s/# complete 6/# complete 5/' complete.tsv > invalid.tsv
rejects 'group census differs' --run-commit "$commit" --suite-report invalid.tsv
sed 's/# judged extensions\/sockets\/TCPSocket/# judged API\/oo\/METHOD/' complete.tsv > invalid.tsv
rejects 'malformed or repeated judged line' --run-commit "$commit" --suite-report invalid.tsv
sed 's/# groups all/# groups all but extensions\/sockets/; /# judged extensions\/sockets\/TCPSocket/d; s/# complete 6/# complete 5/' complete.tsv > stable.tsv
render --run-commit "$commit" --suite-report stable.tsv
clean_stderr
shows 'ooTest r13624, selected groups (all but extensions/sockets), the run complete over 5 groups. These are per-test outcomes as recorded by the suite gate.'

rejects 'observations require --run-commit' --corpus-log 'corpus first.log'
rejects '--run-commit does not match the inventory commit' --run-commit "$pin"
sed 's/revision 13624/revision 13625/' 'suite results.tsv' > invalid.tsv
rejects 'does not match the ooTest pin' --run-commit "$commit" --suite-report invalid.tsv
sed 's/blocked: timeout/passed eventually/' 'suite results.tsv' > invalid.tsv
rejects 'unknown verdict' --run-commit "$commit" --suite-report invalid.tsv
sed 's/blocked: timeout/passed: unexpected reason/' 'suite results.tsv' > invalid.tsv
rejects 'unknown verdict' --run-commit "$commit" --suite-report invalid.tsv
sed 's/blocked: timeout/blocked/' 'suite results.tsv' > invalid.tsv
rejects 'unknown verdict' --run-commit "$commit" --suite-report invalid.tsv
sed 's/excluded: not shipped (#1245)/excluded/' 'suite results.tsv' > invalid.tsv
rejects 'unknown verdict' --run-commit "$commit" --suite-report invalid.tsv
cat 'corpus first.log' 'corpus first.log' > invalid.log
rejects 'repeated or inconsistent shard indices' --run-commit "$commit" --corpus-log invalid.log
shard 0 1 1 > invalid.log
rejects 'does not match the tracked inventory size' --run-commit "$commit" --corpus-log invalid.log
sed '2s/.*/*** REPORT MODE -- NOT THE GATE. Set REXX_CORPUS_GATE=1 to run this as the gate. ***/' \
    'corpus first.log' > invalid.log
rejects 'no strict differential report' --run-commit "$commit" --corpus-log invalid.log
sed '$d' 'corpus first.log' > invalid.log
rejects 'incomplete shard report' --run-commit "$commit" --corpus-log invalid.log
{ cat 'corpus first.log'; shard 1 1 1 | sed '3s/.*/output from another process/'; } > invalid.log
rejects 'malformed shard report' --run-commit "$commit" --corpus-log invalid.log
rejects 'cannot read' --run-commit "$commit" --suite-report missing.tsv
sed 's/# complete 4/# complete 5/' 'suite results.tsv' > invalid.tsv
rejects 'does not count its judged groups' --run-commit "$commit" --suite-report invalid.tsv
sed '/# complete 4/d' 'suite results.tsv' > invalid.tsv
rejects 'judged lines but no completion line' --run-commit "$commit" --suite-report invalid.tsv
{ cat 'suite results.tsv'; printf 'base/keyword/GUARD\tTEST_I\t-\tpassed\tpassed\n'; } > invalid.tsv
rejects 'must end with its one completion line' --run-commit "$commit" --suite-report invalid.tsv
sed '/# judged base\/keyword\/GUARD/d; s/# complete 4/# complete 3/' 'suite results.tsv' > invalid.tsv
rejects 'has a row of a group it did not judge: base/keyword/GUARD' --run-commit "$commit" \
    --suite-report invalid.tsv

# A script used against a historical commit without a manifest can display observations,
# but cannot certify group completeness even if a report has a footer.
git -C "$repo" rm -q corpus/suite-groups.txt
git -C "$repo" -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false \
    commit -qm 'Historical inventory without manifest'
old_commit=$(git -C "$repo" rev-parse HEAD)
render --run-commit "$old_commit" --suite-report complete.tsv
clean_stderr
shows 'ooTest r13624, all groups, unverified: inventory has no pinned group manifest. These are per-test outcomes as recorded by the suite gate.'
render --run-commit "$old_commit" --suite-report 'one row.tsv'
clean_stderr
shows 'ooTest r13624, all groups, unverified: inventory has no pinned group manifest. These are per-test outcomes as recorded by the suite gate.'

printf 'base/keyword/GUARD.testGroup TEST_Z\n' >> "$repo/src/correxxt/tests/concurrency_tests/derived-list.txt"
git -C "$repo" -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false \
    commit -qm 'Invalid concurrency row' -- src/correxxt/tests/concurrency_tests/derived-list.txt
rejects 'derived-list.txt has a malformed row'

printf '4\tretired\t-\t-\n' >> "$repo/corpus/deviations.tsv"
git -C "$repo" -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false \
    commit -qm 'Invalid deviation' -- corpus/deviations.tsv
rejects 'deviations.tsv has an unknown status: retired'

printf 'lang/five.rex is missing its tab\n' >> "$repo/corpus/unfiled.txt"
git -C "$repo" -c user.name=Fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false \
    commit -qm 'Invalid unfiled entry' -- corpus/unfiled.txt
rejects 'unfiled.txt has a malformed row'

printf '%s\n' 'Conformance summary CLI checks passed.'
