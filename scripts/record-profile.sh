#!/usr/bin/env bash
# Records which code of the interpreter runs often, for a release build laid out from it:
#
#   record-profile.sh OUT [CARGO-BUILD-ARGUMENT...]
#
# Builds the interpreter with counters in its code (`-Cprofile-generate`), runs the benchmark
# programs with it and writes what they counted to OUT. A build with
# `RUSTFLAGS=-Cprofile-use=OUT` then inlines and places code by it: what runs often lies together,
# and what hardly runs is out of the way.
#
# The arguments choose what is built, as in the build that OUT is for: its packages (`-p correxxt`)
# or `--workspace`, and `--target`. The counts are kept by symbol name, and Cargo makes the names
# from the packages' features and the profile. So a build of other packages, or with another
# `CARGO_PROFILE_RELEASE_DEBUG`, finds no counts and is laid out as usual, without a word.
#
# In a GitHub Actions job, the steps that follow get the option in `RUSTFLAGS`.
#
# Where nothing can be recorded, the script says why, writes no OUT and succeeds, and the build
# after it is the ordinary one. That is a build for another platform than the host's, whose programs
# don't run here, and a toolchain without `llvm-profdata` (`rustup component add llvm-tools`). With
# `--require` before OUT, as the release workflow has it when it is asked for such builds, that is
# an error. A build that fails or a program that doesn't end with 0 always is.
#
#   record-profile.sh --check OUT DIR LOG
#
# Fails unless the build that Cargo left in DIR, such as target/release, was laid out by OUT. LOG is
# that build's output with `CARGO_TERM_VERBOSE=true`, which shows the options of each compilation.
# Three things have to hold, as rustc says nothing where the first two don't:
#  * the interpreter was compiled with `-Cprofile-use=OUT`;
#  * at least half of its functions among the 200 that ran most have the same names in the build,
#    where another set of names has none of them. (Not all: the compiler drops one that it has
#    inlined everywhere.)
#  * no function has the name of a recorded one and other code (`hash mismatch`), which is only a
#    warning to rustc.
set -euo pipefail

usage() {
    echo "usage: record-profile.sh [--require] OUT [CARGO-BUILD-ARGUMENT...]" >&2
    echo "       record-profile.sh --check OUT DIR LOG" >&2
    exit 2
}
fail() {
    echo "record-profile.sh: $*" >&2
    exit 1
}
# The absolute path of a file whose directory exists.
absolute() { echo "$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"; }
# A path that a Windows program takes too.
native() { if command -v cygpath > /dev/null; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
host=$(rustc -vV | sed -n 's/^host: //p')
exe=
case $host in *-windows-*) exe=.exe ;; esac
tools=$(rustc --print sysroot)/lib/rustlib/$host/bin
profdata=$tools/llvm-profdata$exe

if [ "${1:-}" = --check ]; then
    [ $# = 4 ] || usage
    out=$2
    build=$3
    log=$4
    [ -s "$out" ] || fail "there is no recorded run at $out"
    compiled=$(grep -F -- '--crate-name correxxt ' "$log" || true)
    [ -n "$compiled" ] ||
        fail "$log shows no compilation of correxxt: build anew, with CARGO_TERM_VERBOSE=true"
    use=-Cprofile-use=$(native "$(absolute "$out")")
    if printf '%s\n' "$compiled" | grep -qvF -- "$use"; then
        fail "correxxt was compiled without $use"
    fi
    mismatches=$(grep -c 'hash mismatch' "$log" || true)
    [ "$mismatches" = 0 ] || fail "$mismatches functions of the build differ from the recorded ones"
    # The functions of a crate named `correxxt`: a symbol has the length of a name before it. Apple's
    # symbols can have one more underscore in front.
    own() { tr -d '\r' | sed -E 's/^_(_R|_ZN)/\1/' | grep -E '(^|[^0-9])8correxxt[^_]' | sort -u; }
    recorded=$("$profdata" show --topn=200 "$out" |
        sed -n 's/^  \(.*\), max count = .*/\1/p' | sed 's/^.*;//' | own || true)
    built=$("$tools/llvm-nm$exe" --quiet --defined-only --just-symbol-name "$build/libcorrexxt.rlib" |
        own || true)
    all=$(printf '%s' "$recorded" | grep -c '' || true)
    found=$(comm -12 <(printf '%s\n' "$recorded") <(printf '%s\n' "$built") | grep -c . || true)
    echo "record-profile.sh: the build has $found of the $all functions of correxxt that ran most"
    [ "$found" -gt 0 ] && [ "$((found * 2))" -ge "$all" ] ||
        fail "the build in $build is not laid out by $out"
    exit 0
fi

required=
if [ "${1:-}" = --require ]; then
    required=1
    shift
fi
[ $# -ge 1 ] || usage
out=$1
shift
root=$(cd "$(dirname "$0")/.." && pwd)

ordinary() {
    [ -z "$required" ] || fail "no recorded run: $*"
    echo "record-profile.sh: no recorded run, so build as usual: $*" >&2
    exit 0
}

rm -f "$out"
target=${CARGO_BUILD_TARGET:-}
previous=
for argument in "$@"; do
    case $argument in --target=*) target=${argument#--target=} ;; esac
    [ "$previous" != --target ] || target=$argument
    previous=$argument
done
[ "${target:-$host}" = "$host" ] || ordinary "a build for $target can't run on $host"
[ -x "$profdata" ] || ordinary "the toolchain has no llvm-profdata (rustup component add llvm-tools)"

mkdir -p "$(dirname "$out")"
out=$(absolute "$out")
# In a target directory of its own, so that the build after it doesn't find these binaries.
cd "$root"
target_dir=${CARGO_TARGET_DIR:-target}/recording
mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd)
counts=$target_dir/counts
echo "record-profile.sh: building with counters"
CARGO_TARGET_DIR=$(native "$target_dir") \
    RUSTFLAGS="${RUSTFLAGS:-} -Cprofile-generate=$(native "$counts")" \
    cargo build --release --locked --lib --bin rexx "$@"
# The build scripts and procedural macros of that build counted themselves.
rm -rf "$counts"
mkdir "$counts"

# What runs is what gets faster, and what doesn't can get slower: so every kind of work that the
# benchmarks have a program for, the hand-off between activities included. Without `extcall`, which
# needs a library of ooTest's.
unset LLVM_PROFILE_FILE
rexx=$target_dir/${target:+$target/}release/rexx$exe
output=$target_dir/output
for program in bench/programs/*.rex bench/programs/pingpong/*.rex; do
    case $program in
        */extcall.rex) continue ;;
    esac
    echo "record-profile.sh: running $program"
    "$rexx" "$program" > "$output" 2>&1 || {
        status=$?
        cat "$output" >&2
        fail "$program ended with $status"
    }
done
[ -n "$(find "$counts" -name '*.profraw' -size +0)" ] || fail "the programs left no counts"
# Without the C API's `Rexx...` functions: `librexx` and `librexxapi` define them under the same
# names, so the counts of one would be taken for the other's.
"$profdata" merge --no-function='^Rexx' -o "$(native "$out")" "$(native "$counts")"

use=-Cprofile-use=$(native "$out")
if [ -n "${GITHUB_ENV:-}" ]; then
    echo "RUSTFLAGS=${RUSTFLAGS:-} $use" >> "$GITHUB_ENV"
fi
echo "record-profile.sh: wrote $out; build with RUSTFLAGS=$use"
