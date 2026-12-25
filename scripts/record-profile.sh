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
# don't run here, and a toolchain without `llvm-profdata` (`rustup component add llvm-tools`). A
# build that fails or a program that doesn't end with 0 is an error.
set -euo pipefail

if [ $# -lt 1 ]; then
    echo "usage: record-profile.sh OUT [CARGO-BUILD-ARGUMENT...]" >&2
    exit 2
fi
out=$1
shift
root=$(cd "$(dirname "$0")/.." && pwd)

ordinary() {
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
        echo "::warning::no recorded run, so the build is laid out as usual: $*"
    else
        echo "record-profile.sh: no recorded run, so build as usual: $*" >&2
    fi
    exit 0
}

rm -f "$out"
host=$(rustc -vV | sed -n 's/^host: //p')
target=${CARGO_BUILD_TARGET:-}
previous=
for argument in "$@"; do
    case $argument in --target=*) target=${argument#--target=} ;; esac
    [ "$previous" != --target ] || target=$argument
    previous=$argument
done
[ "${target:-$host}" = "$host" ] || ordinary "a build for $target can't run on $host"
exe=
case $host in *-windows-*) exe=.exe ;; esac
profdata=$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata$exe
[ -x "$profdata" ] || ordinary "the toolchain has no llvm-profdata (rustup component add llvm-tools)"

mkdir -p "$(dirname "$out")"
out=$(cd "$(dirname "$out")" && pwd)/$(basename "$out")
# A path that a Windows program takes too.
native() { if command -v cygpath > /dev/null; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }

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
        echo "record-profile.sh: $program ended with $status" >&2
        exit 1
    }
done
if [ -z "$(find "$counts" -name '*.profraw' -size +0)" ]; then
    echo "record-profile.sh: the programs left no counts" >&2
    exit 1
fi
"$profdata" merge -o "$(native "$out")" "$(native "$counts")"

use=-Cprofile-use=$(native "$out")
if [ -n "${GITHUB_ENV:-}" ]; then
    echo "RUSTFLAGS=${RUSTFLAGS:-} $use" >> "$GITHUB_ENV"
fi
echo "record-profile.sh: wrote $out; build with RUSTFLAGS=$use"
