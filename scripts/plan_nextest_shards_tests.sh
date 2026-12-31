#!/usr/bin/env bash
# Lightweight controls for the planner and its identity checks; no Cargo build.
set -euo pipefail
cd "$(dirname "$0")/.."
rexx=${REXX:-"$PWD/target/debug/rexx"}
plan=$PWD/scripts/plan_nextest_shards.rex
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/masks" "$tmp/reversed"
cat > "$tmp/all" <<'CASES'
core test::a
core test::b
core test::c
core test::d
core test::e
core test::f
core::bin/tool test::a
core::bin/tool future
CASES
cat > "$tmp/costs" <<'COSTS'
20000 core test::a
4000 core::bin/tool test::a
99000 old::removed case
COSTS
run() {
    "$rexx" "$plan" "$1" "$tmp/costs" "$2"
}
run plan "$tmp/masks" < "$tmp/all"
tac "$tmp/all" | run plan "$tmp/reversed"
for i in {1..6}; do
    cmp "$tmp/masks/$i.filter" "$tmp/reversed/$i.filter"
    cmp "$tmp/masks/$i.planned" "$tmp/reversed/$i.planned"
    cp "$tmp/masks/$i.planned" "$tmp/masks/$i.effective"
done
run verify "$tmp/masks" < "$tmp/all"

# A duplicate input or unrepresentable name must never yield a plan.
if { cat "$tmp/all"; head -n 1 "$tmp/all"; } | run plan "$tmp/reversed"; then
    exit 1
fi
if { cat "$tmp/all"; echo 'core test.*'; } | run plan "$tmp/reversed"; then
    exit 1
fi

# Equal total counts are not enough: exchange two effective lists.
cp "$tmp/masks/1.effective" "$tmp/saved"
cp "$tmp/masks/2.effective" "$tmp/masks/1.effective"
cp "$tmp/saved" "$tmp/masks/2.effective"
if run verify "$tmp/masks" < "$tmp/all"; then exit 1; fi
cp "$tmp/masks/1.planned" "$tmp/masks/1.effective"
cp "$tmp/masks/2.planned" "$tmp/masks/2.effective"

# A dropped identity and an extra identity each fail verification.
: > "$tmp/masks/1.effective"
if run verify "$tmp/masks" < "$tmp/all"; then exit 1; fi
cp "$tmp/masks/1.planned" "$tmp/masks/1.effective"
echo 'core unexpected' >> "$tmp/masks/1.effective"
if run verify "$tmp/masks" < "$tmp/all"; then exit 1; fi
cp "$tmp/masks/1.planned" "$tmp/masks/1.effective"

# Even agreeing manifests cannot omit a selected identity or repeat one
# between otherwise valid shards.
identity=$(head -n1 "$tmp/masks/1.planned")
echo "$identity" >> "$tmp/masks/2.planned"
cp "$tmp/masks/2.planned" "$tmp/masks/2.effective"
if run verify "$tmp/masks" < "$tmp/all"; then exit 1; fi
cp "$tmp/reversed/2.planned" "$tmp/masks/2.planned"
cp "$tmp/reversed/2.planned" "$tmp/masks/2.effective"
echo 'core newly_selected' >> "$tmp/all"
if run verify "$tmp/masks" < "$tmp/all"; then exit 1; fi
echo 'Shard planner controls passed'
