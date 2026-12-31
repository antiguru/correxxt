#!/usr/bin/env bash
# Test selection without compiling the interpreter. Run from any working directory.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export MOCK_METADATA="$tmp/metadata.json" MOCK_CALLS="$tmp/calls"
cargo metadata --locked --no-deps --format-version 1 > "$MOCK_METADATA"
mkdir "$tmp/bin" "$MOCK_CALLS"
cat > "$tmp/bin/cargo" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
    metadata) cat "$MOCK_METADATA" ;;
    nextest)
        n=1
        while test -e "$MOCK_CALLS/$n"; do
            n=$((n + 1))
        done
        printf '%s\n' "$@" > "$MOCK_CALLS/$n"
        ;;
    *) exit 2 ;;
esac
MOCK
chmod +x "$tmp/bin/cargo"
export PATH="$tmp/bin:$PATH"

check_plan() {
    # Exactly one runtime invocation, in the shipped non-JIT configuration.
    test "$(ls -1 "$MOCK_CALLS" | wc -l)" = 1
    grep -qx -- '--no-tests=fail' "$MOCK_CALLS/1"
    grep -qxF 'correxxt/nightly' "$MOCK_CALLS/1"
    if grep -qF jit "$MOCK_CALLS/1"; then
        echo "the ordinary i686 suite enables jit" >&2
        exit 1
    fi
}

scripts/test-i686.sh pull-request
check_plan
grep -qx -- '--lib' "$MOCK_CALLS/1"
expected_filter='kind(lib) | package(=correxxt-api) | package(=correxxt-capi) | package(=correxxt-capi-rxapi) | package(=correxxt-rxapi) | binary(=native_entries) | binary(=classic_api) | binary(=attached_threads) | binary(=api_group_tests) | binary(=compiled) | binary(=numeric_cases) | binary(=metaclasses) | binary(=buffer_growth_error_exit) | binary(=deadline) | binary(=instance_identity) | binary(=kept_local_reference) | binary(=rexxc) | (package(=correxxt-parse) & binary(=errors))'
grep -qxF "$expected_filter" "$MOCK_CALLS/1"
# Independently check the build projection of the previous nextest filter
# against the actual workspace metadata (Cargo matches names globally).
jq -r '
    .packages[] | .name as $p | .targets[] |
    select(.test and (.kind == ["test"] or .kind == ["bin"])) |
    select(($p == "correxxt-api" or $p == "correxxt-capi" or
            $p == "correxxt-capi-rxapi" or $p == "correxxt-rxapi") or
           (.name | IN("native_entries", "classic_api", "attached_threads", "api_group_tests",
                       "compiled", "numeric_cases", "metaclasses", "buffer_growth_error_exit",
                       "deadline", "instance_identity", "kept_local_reference", "rexxc")) or
           ($p == "correxxt-parse" and .name == "errors")) |
    "--\(.kind[0])=\(.name)"
' "$MOCK_METADATA" | sort -u > "$tmp/expected"
grep -E '^--(test|bin)=' "$MOCK_CALLS/1" | sort -u > "$tmp/actual"
diff -u "$tmp/expected" "$tmp/actual"

# An API integration target added later participates in both filters.
jq '.packages |= map(if .name == "correxxt-api" then
    .targets += [{"name":"a_future_api_test","kind":["test"],"test":true}]
    else . end)' "$MOCK_METADATA" > "$tmp/future.json"
mv "$tmp/future.json" "$MOCK_METADATA"
rm "$MOCK_CALLS/"*
scripts/test-i686.sh pull-request
check_plan
grep -qx -- '--test=a_future_api_test' "$MOCK_CALLS/1"
grep -qF 'package(=correxxt-api)' "$MOCK_CALLS/1"

# A new tested example or bench needs an explicit selection decision, rather
# than silently dropping a target the old package filter would have admitted.
cp "$MOCK_METADATA" "$tmp/valid.json"
jq '.packages |= map(if .name == "correxxt-api" then
    .targets += [{"name":"a_future_example","kind":["example"],"test":true}]
    else . end)' "$MOCK_METADATA" > "$tmp/unsupported.json"
mv "$tmp/unsupported.json" "$MOCK_METADATA"
rm "$MOCK_CALLS/"*
if scripts/test-i686.sh pull-request; then
    exit 1
fi
test -z "$(ls -A "$MOCK_CALLS")"
mv "$tmp/valid.json" "$MOCK_METADATA"

# Full standalone never applies PR target selection.
scripts/test-i686.sh full
check_plan
if grep -qE '^--(lib|test=|bin=)' "$MOCK_CALLS/1"; then
    echo "full standalone restricts Cargo targets" >&2
    exit 1
fi
grep -qxF 'all()' "$MOCK_CALLS/1"

# A missing metadata selection must not succeed by running only --lib.
rm "$MOCK_CALLS/"*
printf '{"packages":[]}\n' > "$MOCK_METADATA"
if scripts/test-i686.sh pull-request; then
    exit 1
fi
test -z "$(ls -A "$MOCK_CALLS")"

# Refuse a missing mode rather than accidentally choosing full/PR tests.
if scripts/test-i686.sh invalid; then
    exit 1
fi
echo "i686 target selection checks passed"
