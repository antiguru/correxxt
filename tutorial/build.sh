#!/bin/sh
# Builds what the tutorial's page needs beside its own files: the interpreter as `correxxt.wasm`
# with the notices of what it contains, and the highlighter of the specification's examples. Run it
# from anywhere. The site is then `tutorial/page/`.
#
# Needs both targets once: rustup target add wasm32-wasip1 wasm32-unknown-unknown
# The highlighter needs the `wasm-bindgen` tool of the version in `Cargo.lock`. Without it the
# programs have one colour.
set -eu
cd "$(dirname "$0")/.."
page=tutorial/page
target=${CARGO_TARGET_DIR:-target}

cargo build --locked --profile wasm --target wasm32-wasip1 -p correxxt-browser
cp "$target/wasm32-wasip1/wasm/correxxt-browser.wasm" "$page/correxxt.wasm"
python3 scripts/third_party_notices.py --target wasm32-wasip1 --out "$PWD/$page/THIRD-PARTY-NOTICES.txt"

version=$(cargo tree --locked -p correxxt-highlight --target wasm32-unknown-unknown \
  -e normal --depth 1 --prefix none | awk '$1 == "wasm-bindgen" { print substr($2, 2) }')
if [ "$(wasm-bindgen --version 2>/dev/null)" = "wasm-bindgen $version" ]; then
  cargo build --locked --profile wasm --target wasm32-unknown-unknown -p correxxt-highlight
  glue=$(mktemp -d)
  wasm-bindgen --target no-modules --no-typescript --out-dir "$glue" \
    "$target/wasm32-unknown-unknown/wasm/correxxt_highlight.wasm"
  cp "$glue/correxxt_highlight_bg.wasm" "$page/rexx-highlight.wasm"
  cp "$glue/correxxt_highlight.js" "$page/rexx-highlight-glue.js"
  rm -r "$glue"
else
  echo "no highlighter: it needs wasm-bindgen $version (cargo install wasm-bindgen-cli --version $version)" >&2
fi
