#!/bin/sh
# Builds the C and C++ API reference from the headers in include/ with Doxygen
# (#1131), as docs/capi/Doxyfile configures it, and fails on any Doxygen
# warning, such as an undocumented declaration.
#
# Usage: build-capi-docs.sh OUT VERSION
#
# Writes the HTML into OUT/html, naming VERSION as the version it documents.
# Each r[rule.id] a header cites links to that rule in the specification of
# the same VERSION, published beside the reference at ../../spec/VERSION/
# (deploy-spec.yml); capi-spec-links, built here with cargo, writes the links,
# and fails the build first if a header cites an ID that is no rule.
# Uses the pinned Doxygen release below, downloading it into OUT/.doxygen on
# Linux x86-64 when it is not there yet and checking its digest; elsewhere,
# set DOXYGEN to a doxygen of that version. Run it from the repository root.
set -eu

DOXYGEN_VERSION=1.14.0
DOXYGEN_SHA256=e5d6ae24d0bf3f0cdc4d8f146726b89ca323922f19441af99b1872d503665ad6

out=$1
version=$2
mkdir -p "$out"

if [ -z "${DOXYGEN:-}" ]; then
  dir="$out/.doxygen"
  DOXYGEN="$dir/doxygen-$DOXYGEN_VERSION/bin/doxygen"
  if [ ! -x "$DOXYGEN" ]; then
    mkdir -p "$dir"
    tarball="$dir/doxygen.tar.gz"
    tag=Release_$(printf '%s' "$DOXYGEN_VERSION" | tr . _)
    curl -sSfL --retry 3 -o "$tarball" \
      "https://github.com/doxygen/doxygen/releases/download/$tag/doxygen-$DOXYGEN_VERSION.linux.bin.tar.gz"
    echo "$DOXYGEN_SHA256  $tarball" | sha256sum -c -
    tar -xzf "$tarball" -C "$dir" "doxygen-$DOXYGEN_VERSION/bin/doxygen"
    rm "$tarball"
  fi
fi

cargo build --locked --release --quiet -p correxxt-spec --bin capi-spec-links
links=${CARGO_TARGET_DIR:-target}/release/capi-spec-links
"$links" --check spec include/*.h include/platform/unix/*.h

"$DOXYGEN" --version
CAPI_OUT=$out CAPI_VERSION=$version CAPI_SPEC_LINKS="$links spec ../../spec/$version/" \
  "$DOXYGEN" docs/capi/Doxyfile
