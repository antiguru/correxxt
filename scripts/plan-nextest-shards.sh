#!/usr/bin/env bash
# Generate and verify the six standalone masks from the extracted archive.
# This reuses one extracted archive; no Cargo build or extra runner is needed.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "$#" != 2 ]; then
    echo "usage: $0 EXTRACTED_ARCHIVE_DIR SHARD_OUTPUT_DIR" >&2
    exit 2
fi
extracted=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
rexx=${REXX:-"$PWD/target/debug/rexx"}
reuse=(--workspace-remap "$PWD" --target-dir-remap "$extracted/target"
       --cargo-metadata "$extracted/target/nextest/cargo-metadata.json"
       --binaries-metadata "$extracted/target/nextest/binaries-metadata.json")
selection=(--profile standalone --run-ignored default --message-format oneline --color never)
cargo nextest list "${reuse[@]}" "${selection[@]}" > "$output/all"
"$rexx" scripts/plan_nextest_shards.rex plan ci/nextest-shard-costs.txt "$output" < "$output/all"
for shard in {1..6}; do
    mask=$(cat "$output/$shard.filter")
    cargo nextest list "${reuse[@]}" "${selection[@]}" -E "$mask" > "$output/$shard.effective"
done
"$rexx" scripts/plan_nextest_shards.rex verify ci/nextest-shard-costs.txt "$output" < "$output/all"
