#!/usr/bin/env bash
# Runs BSF4ooRexx's test suite, every .testGroup under bsf4oorexx.dev/testUnits, on a release build
# of correxxt, and fails on any group outside the expected-failure list that does not pass, and on
# any listed group that does.
#
#   run-bsf4oorexx.sh             fetch, build and run the suite
#   run-bsf4oorexx.sh --source-id print the pinned BSF4ooRexx branch and revision as one word, and
#                                 stop
#   run-bsf4oorexx.sh --fetch     export the sources to BSF_SOURCES afresh, replacing any tree
#                                 there, and stop
#
# BSF4ooRexx comes from its SourceForge svn repository at the pinned revision below. Nothing of it is
# committed here. Its Java sources are compiled with the JDK of JAVA_HOME, and its JNI library
# libBSF4ooRexx850.so is compiled against this repository's include/ and linked against correxxt's
# librexx.so.4 and librexxapi.so.4. The library is also reachable as libBSF4ooRexx.so, the name a
# BSF4ooRexx install gives it too, which the groups that call rxFuncAdd with library "BSF4ooRexx" load.
#
# Environment (all optional):
#   REXX_RELEASE   directory holding the release rexx, librexx.so and librexxapi.so.
#                  Default: ${CARGO_TARGET_DIR:-target}/release.
#   BSF_SOURCES    the exported BSF4ooRexx tree, exported there when absent.
#                  Default: target/bsf4oorexx/r<revision>.
#   BSF_WORK       compiled classes, the library directory, logs and results.tsv.
#                  Default: target/bsf4oorexx/work.
#   BSF_EXPECTED   the expected-failure list. Default: ci/bsf-expected-failures.txt.
#   BSF_RETRY      the timing tests whose group runs again when they fail.
#                  Default: ci/bsf-retried-tests.txt.
#   BSF_GROUPS     the list of every group the sources hold. Default: ci/bsf-groups.txt.
#   BSF_TIMEOUT    seconds one group may run. Default: 180.
#   OOTEST         the ooTest checkout whose framework runs the groups. Default: ootest.
#   JAVA_HOME      the JDK. Default: the one `javac` on PATH belongs to.
#
# Each group runs from its own directory under a memory cap (memcap). A group passes when it exits 0
# and its summary reports at least one test ran, no failures and no errors. A listed group is an
# expected failure only when it ran normally, exited 0, and the tests it failed are exactly the ones
# the list names for it: a crash, a kill, a timeout or a run without tests fails the job whether the
# group is listed or not. Each group's line of the verdict table goes to stdout and, when set, to
# $GITHUB_STEP_SUMMARY as soon as the group ends.
set -euo pipefail

# The pinned BSF4ooRexx branch and revision, the one place they are written.
BSF_BRANCH=branches/850
BSF_REVISION=1132
BSF_URL=https://svn.code.sf.net/p/bsf4oorexx/code/$BSF_BRANCH

mode=run
case ${1:-} in
    --source-id)
        echo "${BSF_BRANCH//\//-}-r$BSF_REVISION"
        exit 0
        ;;
    --fetch) mode=fetch ;;
    '') ;;
    *)
        echo "run-bsf4oorexx.sh: unknown argument $1" >&2
        exit 2
        ;;
esac
if [ $# -gt 1 ]; then
    echo "run-bsf4oorexx.sh: unknown argument $2" >&2
    exit 2
fi

die() {
    echo "run-bsf4oorexx.sh: $*" >&2
    exit 1
}

root=$(cd "$(dirname "$0")/.." && pwd)
sources=${BSF_SOURCES:-$root/target/bsf4oorexx/r$BSF_REVISION}
group_list=${BSF_GROUPS:-$root/ci/bsf-groups.txt}
[ -f "$group_list" ] || die "no group list at $group_list"

# Every group the tree $1 holds must be one the list names, and the other way round: a tree that
# lost or gained groups is refused before anything is built. Returns nonzero, naming the groups
# that differ, when it is. The groups found are left in `groups`.
check_groups() {
    local units=$1/bsf4oorexx.dev/testUnits listed_groups missing added group
    [ -d "$units" ] || {
        echo "run-bsf4oorexx.sh: no $units" >&2
        return 1
    }
    mapfile -t groups < <(cd "$units" && find . -name '*.testGroup' | sed 's|^\./||' | LC_ALL=C sort)
    listed_groups=$(grep -a -v -E '^(#|$)' "$group_list" | LC_ALL=C sort) || {
        echo "run-bsf4oorexx.sh: $group_list names no group" >&2
        return 1
    }
    missing=$(LC_ALL=C comm -23 <(printf '%s\n' "$listed_groups") <(printf '%s\n' "${groups[@]}"))
    added=$(LC_ALL=C comm -13 <(printf '%s\n' "$listed_groups") <(printf '%s\n' "${groups[@]}"))
    [ -n "$missing$added" ] || return 0
    while read -r group; do
        [ -z "$group" ] || echo "missing from $units: $group" >&2
    done <<< "$missing"
    while read -r group; do
        [ -z "$group" ] || echo "not in $group_list: $group" >&2
    done <<< "$added"
    echo "run-bsf4oorexx.sh: the groups under $units differ from $group_list" >&2
    return 1
}

# Exports into a temporary directory, retrying a failed export, and renames the result into place,
# replacing any tree there. An export that exits 0 but holds other groups than the list names counts
# as a failed one, so a short tree is never renamed into place, where the source cache would keep
# it. --fetch always replaces the tree, so a partly restored cache is never kept. A run reuses a
# tree that is there, and the group list stops it if that tree lost groups.
fetch() {
    local attempt
    mkdir -p "$(dirname "$sources")"
    for attempt in 1 2 3; do
        rm -rf "${sources:?}.tmp"
        if svn export -q -r "$BSF_REVISION" "$BSF_URL@$BSF_REVISION" "$sources.tmp" &&
            check_groups "$sources.tmp"; then
            rm -rf "${sources:?}"
            mv "$sources.tmp" "$sources"
            return
        fi
        echo "run-bsf4oorexx.sh: svn export failed or is short of the groups (attempt $attempt)" >&2
        [ "$attempt" = 3 ] || sleep 10
    done
    rm -rf "${sources:?}.tmp"
    die "svn export of $BSF_URL@$BSF_REVISION failed or was short of the groups on every attempt"
}
if [ "$mode" = fetch ]; then
    fetch
    exit 0
fi
[ -d "$sources" ] || fetch

release=${REXX_RELEASE:-${CARGO_TARGET_DIR:-$root/target}/release}
work=${BSF_WORK:-$root/target/bsf4oorexx/work}
expected=${BSF_EXPECTED:-$root/ci/bsf-expected-failures.txt}
retry_list=${BSF_RETRY:-$root/ci/bsf-retried-tests.txt}
group_timeout=${BSF_TIMEOUT:-180}
ootest=${OOTEST:-$root/ootest}
if [ -z "${JAVA_HOME:-}" ]; then
    JAVA_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")
fi
export JAVA_HOME

for f in "$release/rexx" "$release/librexx.so" "$release/librexxapi.so"; do
    [ -e "$f" ] || die "$f is missing (build with cargo build --release)"
done
[ -f "$ootest/framework/OOREXXUNIT.CLS" ] || die "no ooTest framework under $ootest"
[ -f "$JAVA_HOME/include/jni.h" ] || die "no JDK at JAVA_HOME=$JAVA_HOME"
[ -f "$expected" ] || die "no expected-failure list at $expected"
[ -f "$retry_list" ] || die "no retry list at $retry_list"
command -v memcap >/dev/null || die "memcap is not on PATH"

dev=$sources/bsf4oorexx.dev
units=$dev/testUnits

# The tree must hold the groups the list names, nothing more and nothing less, before anything is
# built.
check_groups "$sources" || exit 1

# The expected-failure list: a group path relative to testUnits, then its reason, and under it an
# indented line for each test the group fails: `failure` or `error`, then the test's class and its
# name joined by `::`, each as ooTest prints it, spaces included.
#
# The retry list has the same form. A group it names, which may not be in the expected-failure list
# too, runs a second time when its first run ends normally and every test it failed is one the list
# names for it; the second run's verdict is the group's. These are tests that assert an upper bound
# on how long a sleep took, which a loaded host can miss on any engine.
#
# read_list FILE REASONS TESTS: reads FILE into the associative arrays named REASONS (group to
# reason) and TESTS (group to its `failure` or `error` lines, newline-terminated).
read_list() {
    local file=$1 line group='' kind name reason
    local -n reasons=$2 tests=$3
    while IFS= read -r line; do
        case ${line#"${line%%[![:space:]]*}"} in '' | '#'*) continue ;; esac
        case $line in
            [[:space:]]*)
                [ -n "$group" ] || die "$file: a test before any group: $line"
                read -r kind name <<< "$line"
                [ "$kind" = failure ] || [ "$kind" = error ] ||
                    die "$file: not failure or error: $line"
                case $name in
                    ?*::?*) ;;
                    *) die "$file: not a kind and a CLASS::NAME: $line" ;;
                esac
                tests[$group]+="$kind $name"$'\n'
                ;;
            *)
                read -r group reason <<< "$line"
                [ -n "$reason" ] || die "$file: $group has no reason"
                reasons[$group]=$reason
                tests[$group]=
                ;;
        esac
    done < "$file"
    for group in "${!reasons[@]}"; do
        [ -n "${tests[$group]}" ] || die "$file: $group names no failing test"
    done
}
declare -A listed failing retried retrying
read_list "$expected" listed failing
read_list "$retry_list" retried retrying
for group in "${!retried[@]}"; do
    [ -z "${listed[$group]+x}" ] || die "$retry_list: $group is in $expected too"
done

mkdir -p "$work"
rm -rf "${work:?}/classes" "${work:?}/lib" "${work:?}/logs"
mkdir -p "$work/classes" "$work/lib" "$work/logs"
work=$(cd "$work" && pwd)
lib=$work/lib

# The engine classes, compiled fresh so they match the native library built below. The rest of
# BSF4ooRexx's classes come precompiled with the sources.
"$JAVA_HOME/bin/javac" -nowarn -Xlint:none --release 8 -encoding ISO-8859-1 \
    -cp "$sources:$sources/jars/Xalan/xalan.jar" -implicit:none -d "$work/classes" \
    "$dev"/source_java/*.java

for library in librexx librexxapi; do
    cp "$release/$library.so" "$lib/$library.so.4"
    ln -sfn "$library.so.4" "$lib/$library.so"
done
api=$root/include
. "$root/scripts/api-flags.sh"
(cd "$dev/source_cc" && "$api_cxx" -w -shared -O2 -DUNIX -DUSE_OREXX -DBSF4REXX_64_BIT \
    "${api_flags[@]}" -I. -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" \
    -o "$lib/libBSF4ooRexx850.so" BSF4ooRexx.cc \
    -L"$lib" -Wl,--disable-new-dtags,-rpath,"$lib" -lrexx -lrexxapi -lpthread)
ln -sfn libBSF4ooRexx850.so "$lib/libBSF4ooRexx.so"
# The library needs librexx.so.4 (librexxapi.so.4 only if the linker kept it), each from $lib.
needed=$(ldd "$lib/libBSF4ooRexx850.so" | awk '$1 ~ /^librexx(api)?\.so/ { print $1, $3 }')
case $'\n'$needed$'\n' in
    *$'\n'"librexx.so.4 $lib/librexx.so.4"$'\n'*) ;;
    *) die "libBSF4ooRexx850.so does not resolve librexx.so.4 to $lib" ;;
esac
while read -r name path; do
    [ "$path" = "$lib/$name" ] || die "libBSF4ooRexx850.so resolves $name to '$path', not $lib"
done <<< "$needed"

export CLASSPATH=.:$work/classes:$sources:$sources/jars/Xalan/xalan.jar:$units/bsf4rexx
export REXX_PATH=$dev/bin:$ootest:$ootest/framework
export PATH=$dev/bin:$PATH
export LD_LIBRARY_PATH=$lib

# The API service directory every group uses, and the daemon serving it stopped and the directory
# removed when the script ends, however it ends. correxxt refuses a service directory that is not
# private to this user (mode 700) and one whose socket path does not fit, and a group then runs
# without a service, so it is a fresh one under the temporary directory: `mktemp -d` makes it
# private, and a path there is short where the work directory's may not be.
service=$(mktemp -d "${TMPDIR:-/tmp}/rxa-bsf.XXXXXX")
stop_services() {
    REXX_API_DIR="$service" "$release/rxapi" --stop >/dev/null 2>&1 || true
    local pid
    for pid in $(pgrep -x rxapi); do
        if tr '\0' '\n' 2>/dev/null <"/proc/$pid/environ" | grep -qx "REXX_API_DIR=$service"; then
            kill "$pid" 2>/dev/null || true
        fi
    done
    rm -rf "$service"
}
trap stop_services EXIT
# correxxt's socket name, `rxapi.VERSION.sock`, and the path's terminating NUL must fit in 108 bytes.
if [ $((${#service} + 16)) -gt 107 ]; then
    die "the API service directory $service leaves no room for a socket path; set TMPDIR to a shorter directory"
fi
export REXX_API_DIR=$service

results=$work/results.tsv
printf 'group\trc\tran\tassertions\tfailures\terrors\tsecs\tverdict\n' > "$results"
# One line of the verdict table, to stdout and the step summary as soon as it is known, so a job
# cancelled partway still shows how far it got.
row() {
    printf '%s\n' "$1"
    if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
        printf '%s\n' "$1" >> "$GITHUB_STEP_SUMMARY"
    fi
}
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    printf '## BSF4ooRexx test suite\n\n' >> "$GITHUB_STEP_SUMMARY"
fi
row "| group | rc | ran | assertions | failures | errors | secs | verdict |"
row "|---|---|---|---|---|---|---|---|"
passed=0 total=0 bad=0
field() { grep -a -m1 "^$1:" "$log" | awk '{ print $NF }' || true; }
# The tests the log reports as failed, one `failure CLASS::NAME` or `error CLASS::NAME` per line,
# sorted. ooTest prints each after the summary: a `[failure]` or `[error]` line, then the test's
# `Test:` line and the `Class:` line of the test's class, each as the whole rest of its line. A test
# that does not show both lines in that order is not named.
failed_tests() {
    awk 'function rest(label, text) {
            text = $0
            sub("^[ \t]*" label ":[ \t]*", "", text)
            sub(/[ \t]+$/, "", text)
            return text
        }
        /^Tests ran:/ { summary = 1; next }
        summary && /^\[(failure|error)\] / {
            kind = substr($1, 2, length($1) - 2)
            want = "Test"
            next
        }
        want == "Test" {
            want = ""
            if ($1 == "Test:") { name = rest("Test"); want = "Class" }
            next
        }
        want == "Class" {
            want = ""
            if ($1 == "Class:") print kind, rest("Class") "::" name
        }' "$log" | LC_ALL=C sort
}
# Runs $group once into $log and sets rc, elapsed, secs, ran, assertions, failures, errors,
# abnormal and clean from it.
run_group() {
    start=$(date +%s%N)
    rc=0
    (cd "$units/$(dirname "$group")" &&
        timeout -k 5 "$group_timeout" memcap 8G "$release/rexx" "$(basename "$group")" \
            </dev/null >"$log" 2>&1) || rc=$?
    elapsed=$(( ($(date +%s%N) - start) / 100000000 ))
    secs="$((elapsed / 10)).$((elapsed % 10))"
    ran=$(field 'Tests ran') assertions=$(field Assertions)
    failures=$(field Failures) errors=$(field Errors)
    # How the run ended when it did not end normally. timeout exits 124 when the group stopped on
    # its TERM, and 137 when the group outlived it and was killed. memcap reports its own kill in
    # the log. A program ended by a Rexx error exits with 256 minus the error number and reports
    # that error in the log. Any other status above 128 is a signal.
    abnormal=
    if [ "$rc" = 124 ]; then
        abnormal="timeout after ${group_timeout}s"
    elif [ "$rc" = 137 ] && grep -a -q '^memcap: OOM-killed' "$log"; then
        abnormal="killed at the memory cap"
    elif [ "$rc" = 137 ] && [ "$elapsed" -ge $((group_timeout * 10)) ]; then
        abnormal="timeout after ${group_timeout}s, killed"
    elif [ "$rc" -gt 128 ] && grep -a -q -E "^Error $((256 - rc))[.:]" "$log"; then
        abnormal="ended by Rexx error $((256 - rc))"
    elif [ "$rc" -gt 128 ]; then
        abnormal="ended by signal $((rc - 128))"
    elif [ -z "$ran" ] || [ "$ran" = 0 ]; then
        abnormal="no tests ran"
    fi
    clean=
    if [ "$rc" = 0 ] && [ -z "$abnormal" ] && [ "$failures" = 0 ] && [ "$errors" = 0 ]; then
        clean=1
    fi
}
declare -A seen
[ "${#groups[@]}" -gt 0 ] || die "no .testGroup under $units"
for group in "${groups[@]}"; do
    seen[$group]=1
    total=$((total + 1))
    log=$work/logs/$(echo "$group" | tr / _).log
    run_group
    # A group on the retry list runs again, once, when its run ended normally and failed only
    # tests the list names for it. The first run's log is kept beside the second's.
    rerun=
    if [ -n "${retried[$group]+x}" ] && [ "$rc" = 0 ] && [ -z "$abnormal" ] && [ -z "$clean" ]; then
        found=$(failed_tests)
        named=$(grep -c . <<< "$found" || true)
        unlisted=$(LC_ALL=C comm -13 <(printf '%s' "${retrying[$group]}" | LC_ALL=C sort) \
            <(echo "$found"))
        if [ "$named" -gt 0 ] && [ "$named" = $((${failures:-0} + ${errors:-0})) ] &&
            [ -z "$unlisted" ]; then
            rerun=$(sed 's/^[a-z]* //' <<< "$found" | paste -s -d, -)
            mv "$log" "${log%.log}.first.log"
            run_group
        fi
    fi
    if [ -n "${listed[$group]+x}" ]; then
        if [ -n "$abnormal" ]; then
            verdict="FAIL: $abnormal (listed for ${listed[$group]}, which covers failed tests only)"
            bad=$((bad + 1))
        elif [ -n "$clean" ]; then
            verdict="UNEXPECTED PASS: remove it from the expected failures"
            bad=$((bad + 1))
        elif [ "$rc" = 0 ] && { [ "${failures:-0}" != 0 ] || [ "${errors:-0}" != 0 ]; }; then
            # The Errors count includes exceptions, which ooTest reports without a test name, so
            # every failure and error must have its name in the log before the names are compared.
            found=$(failed_tests)
            named=$(grep -c . <<< "$found" || true)
            pinned=$(printf '%s' "${failing[$group]}" | LC_ALL=C sort)
            counted=$((${failures:-0} + ${errors:-0}))
            if [ "$named" != "$counted" ]; then
                verdict="FAIL: the log names $named of its $counted failed tests"
                verdict+=" (listed for ${listed[$group]})"
                bad=$((bad + 1))
            elif [ "$found" = "$pinned" ]; then
                verdict="expected failure (${listed[$group]})"
            else
                new=$(LC_ALL=C comm -13 <(echo "$pinned") <(echo "$found") | paste -s -d, -)
                gone=$(LC_ALL=C comm -23 <(echo "$pinned") <(echo "$found") | paste -s -d, -)
                verdict="FAIL: failed tests differ from the list (listed for ${listed[$group]})."
                [ -z "$new" ] || verdict+=" Failed but not listed: ${new//,/, }."
                [ -z "$gone" ] || verdict+=" Listed but did not fail: ${gone//,/, }."
                bad=$((bad + 1))
            fi
        elif [ "$rc" != 0 ]; then
            if [ "${failures:-0}" = 0 ] && [ "${errors:-0}" = 0 ]; then
                verdict="FAIL: exit status $rc without a failed test"
            else
                verdict="FAIL: exit status $rc, not 0 as a group with only failed tests exits"
            fi
            verdict+=" (listed for ${listed[$group]})"
            bad=$((bad + 1))
        else
            verdict="FAIL: the summary has no Failures or Errors count"
            verdict+=" (listed for ${listed[$group]})"
            bad=$((bad + 1))
        fi
    elif [ -n "$clean" ]; then
        verdict=pass
        if [ -n "$rerun" ]; then
            verdict="pass on its second run"
            verdict+=" (the first failed $rerun; retried for ${retried[$group]})"
        fi
        passed=$((passed + 1))
    elif [ -n "$abnormal" ]; then
        verdict="FAIL: $abnormal"
        bad=$((bad + 1))
    else
        verdict="FAIL: exit status $rc"
        [ -z "$rerun" ] || verdict+=" on its second run too"
        bad=$((bad + 1))
    fi
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$group" "$rc" "$ran" "$assertions" "$failures" \
        "$errors" "$secs" "$verdict" >> "$results"
    row "| $group | $rc | $ran | $assertions | $failures | $errors | $secs | $verdict |"
done
for group in "${!listed[@]}"; do
    if [ -z "${seen[$group]+x}" ]; then
        row "| $group | | | | | | | FAIL: listed as an expected failure but no such group |"
        bad=$((bad + 1))
    fi
done
for group in "${!retried[@]}"; do
    if [ -z "${seen[$group]+x}" ]; then
        row "| $group | | | | | | | FAIL: listed for a retry but no such group |"
        bad=$((bad + 1))
    fi
done

summary="BSF4ooRexx r$BSF_REVISION: $passed of $total groups pass, ${#listed[@]} listed as expected failures, $bad wrong"
row ""
row "$summary"
if [ "$bad" -gt 0 ]; then
    awk -F'\t' 'NR > 1 && $8 ~ /^(FAIL|UNEXPECTED)/ { print $1 }' "$results" | while read -r group; do
        echo "::group::log of $group"
        tail -n 40 "$work/logs/$(echo "$group" | tr / _).log"
        echo "::endgroup::"
    done
    exit 1
fi
