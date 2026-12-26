#!/usr/bin/env bash
# Stages a release build of the commands and libraries into an installation tree and packs it,
# for the release workflow (`.github/workflows/release.yml`) on Linux and macOS:
#
#   stage-release.sh --build DIR --name NAME --out DIR
#
# --build  Cargo's output directory of the release build, such as target/release.
# --name   the archive's name and its top directory, such as correxxt-v0.1.0-x86_64-unknown-linux-gnu.
# --out    where NAME.tar.gz goes.
#
# The tree is a prefix as the Debian package lays one out under /usr: the commands in bin/, the
# two shared libraries in lib/ with the versioned names a launcher, `librexxapi` and a native
# extension look for (librexx.so.4 on Linux, librexx.4.dylib on macOS), the API headers in
# include/, the platform's own beside the others, the schema files of the class packages in
# share/correxxt/, and the README, NOTICE, licences and third-party notices
# (scripts/third_party_notices.py) at the top. A launcher in bin/ finds its library in ../lib,
# so the tree works wherever it is unpacked. Before packing, `bin/rexx` runs one clause from the
# staged tree, so an archive whose launcher cannot find its library is not made.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
build=
name=
out=
while [ $# -gt 0 ]; do
    case $1 in
        --build) build=$2; shift 2 ;;
        --name) name=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        *) echo "stage-release.sh: unknown argument $1" >&2; exit 2 ;;
    esac
done
if [ -z "$build" ] || [ -z "$name" ] || [ -z "$out" ]; then
    echo "stage-release.sh: --build, --name and --out are required" >&2
    exit 2
fi

case $(uname -s) in
    Darwin) suffix=dylib; versioned() { echo "lib$1.4.dylib"; } ;;
    Linux) suffix=so; versioned() { echo "lib$1.so.4"; } ;;
    *) echo "stage-release.sh: $(uname -s) is not a host this script stages for" >&2; exit 2 ;;
esac

mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tree=$work/$name
mkdir -p "$tree/bin" "$tree/lib" "$tree/include"

for command in rexx rexxc rexx-ir rxapi rxqueue rxsubcom; do
    cp "$build/$command" "$tree/bin/"
done
for library in rexx rexxapi; do
    cp "$build/lib$library.$suffix" "$tree/lib/"
    ln -s "lib$library.$suffix" "$tree/lib/$(versioned "$library")"
done
# One directory, as ooRexx installs them, so a compiler needs one `-I`: the headers include the
# platform's by their bare names.
cp "$root"/include/*.h "$root"/include/platform/unix/*.h "$tree/include/"
mkdir -p "$tree/share"
cp -R "$root/src/correxxt/share" "$tree/share/correxxt"
cp "$root/README.md" "$root/NOTICE" "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$tree/"
python3 "$root/scripts/third_party_notices.py" --out "$tree/THIRD-PARTY-NOTICES.txt"

answer=$("$tree/bin/rexx" -e 'say 2 + 2')
if [ "$answer" != 4 ]; then
    echo "stage-release.sh: the staged rexx answered '$answer' to 'say 2 + 2'" >&2
    exit 1
fi

tar -C "$work" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"
