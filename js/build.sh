#!/bin/sh
# Assemble a package from the same checkout as its Wasm module.
set -eu
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
out=$target/npm
mkdir -p "$out"
cargo build --locked -p correxxt-browser --lib --profile wasm --target wasm32-wasip1
cp "$target/wasm32-wasip1/wasm/correxxt_session.wasm" "$out/"
node js/classes.mjs > "$out/classes.js"
cp js/copies.js js/objects.js js/promises.js js/index.js js/index.d.ts js/package.json js/README.md tutorial/page/wasi.js LICENSE-* "$out/"
python3 scripts/third_party_notices.py --target wasm32-wasip1 --out "$out/THIRD-PARTY-NOTICES.txt"
