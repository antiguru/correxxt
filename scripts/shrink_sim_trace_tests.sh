#!/usr/bin/env bash
# Controls for the simulation trace shrinker's judgement of a replay, run through its CLI: a
# replay is cut off where bounded-run's report says so, whatever its status.
#
# REXX is the interpreter, with bounded-run beside it (BOUNDED_RUN names it elsewhere).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
rexx=$(command -v "${REXX:-rexx}")
case "$rexx" in
    /*) ;;
    *) rexx="$PWD/$rexx" ;;
esac
bounded=${BOUNDED_RUN:-$(dirname "$rexx")/bounded-run}
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir -m 700 "$scratch/api"
export REXX_API_DIR="$scratch/api"
unset REXX_SIM_CHILD REXX_SWITCH_MODE
cd "$scratch"

printf "say 'boom'\nexit 3\n" > fails.rex
printf "do forever\n  nop\nend\n" > hangs.rex
REXX_SWITCH_MODE="sim:7,trace=$scratch/fails.trace" "$rexx" fails.rex > /dev/null 2>&1 || true

# A bounded-run that runs the command to its end, waits out the bound too where STUB_OUTLAST is
# set, and then answers STUB_STATUS, writing STUB_REPORT to its -r file where that is not empty.
# It takes the options the shrinker gives.
cat > stub-bounded-run <<'SH'
#!/bin/sh
report=
while :; do
    case "$1" in
        -s | -k) shift 2 ;;
        -r) report=$2; shift 2 ;;
        *) break ;;
    esac
done
bound=$1
shift
"$@"
if [ -n "$STUB_OUTLAST" ]; then
    sleep "$bound"
fi
if [ -n "$report" ] && [ -n "$STUB_REPORT" ]; then
    printf '%s\n' "$STUB_REPORT" > "$report"
fi
exit "$STUB_STATUS"
SH
chmod +x stub-bounded-run

failures=0
# check STATUS TEXT PROGRAM TRACE [OPTION]...: the shrinker, given the options, answers STATUS
# and prints a line that is TEXT.
check() {
    local want=$1 text=$2 program=$3 trace=$4 status=0
    shift 4
    rm -f small.trace
    "$rexx" "$here/shrink-sim-trace.rex" --rexx "$rexx" --timeout 2 --trials 4 "$@" \
        "$trace" small.trace -- "$program" > out.txt 2>&1 || status=$?
    if [ "$status" != "$want" ] || ! grep -qxF -- "$text" out.txt; then
        echo "FAIL: $program $*: expected status $want and the line '$text', got status $status:" >&2
        sed 's/^/    /' out.txt >&2
        failures=$((failures + 1))
    fi
}

no_failure='shrink-sim-trace: the input trace did not replay to a completed failure'
# Through the real bounded-run: a replay that fails is shrunk, and one that runs past the bound
# is cut off.
check 0 '0 -> 0 recorded decisions in 0 trials' fails.rex fails.trace --bounded-run "$bounded"
check 1 "$no_failure" hangs.rex fails.trace --bounded-run "$bounded"
# The report decides, not the status: a replay reported as ended that answers 137 after the
# bound has passed is a failure with that status, and one reported as cut off that answers 3
# has no signature.
STUB_REPORT=ended STUB_STATUS=137 STUB_OUTLAST=1 \
    check 0 '0 -> 0 recorded decisions in 0 trials' fails.rex fails.trace \
    --bounded-run "$scratch/stub-bounded-run"
STUB_REPORT='cut off' STUB_STATUS=3 \
    check 1 "$no_failure" fails.rex fails.trace --bounded-run "$scratch/stub-bounded-run"
# A replay with no report is refused rather than judged by its status.
STUB_REPORT='' STUB_STATUS=3 \
    check 1 'shrink-sim-trace: bounded-run did not report how the replay ended (status 3)' \
    fails.rex fails.trace --bounded-run "$scratch/stub-bounded-run"

if [ "$failures" -ne 0 ]; then
    echo "$failures shrink-sim-trace check(s) failed" >&2
    exit 1
fi
echo "shrink-sim-trace checks passed"
