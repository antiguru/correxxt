#!/usr/bin/env bash
# Build only the test targets that the PR's nextest filter admits. nextest's
# -E filters execution, not compilation. Run the full suite on main/manual
# as before. The workflow runs its feature-on JIT fallback witness separately.
set -euo pipefail
cd "$(dirname "$0")/.."

targets=()
filter='all()'
case "${1:-}" in
    pull-request)
        packages=(correxxt-api correxxt-capi correxxt-capi-rxapi correxxt-rxapi)
        binaries=(native_entries classic_api attached_threads api_group_tests compiled
                  numeric_cases metaclasses buffer_growth_error_exit deadline instance_identity
                  kept_local_reference rexxc)
        errors_package=correxxt-parse
        errors_binary=errors

        # These lists describe both the runtime filter and the Cargo selection.
        # Include future test/bin targets of the API packages automatically.
        # Cargo selects targets by name across the workspace; if two packages
        # have a target with the same name (e.g. errors), the runtime filter
        # still excludes any extra test binaries Cargo builds.
        filter='kind(lib)'
        for package in "${packages[@]}"; do
            filter+=" | package(=$package)"
        done
        for binary in "${binaries[@]}"; do
            filter+=" | binary(=$binary)"
        done
        filter+=" | (package(=$errors_package) & binary(=$errors_binary))"

        # Fail if metadata or selection fails, rather than silently passing
        # an empty target list. --lib preserves every workspace library test.
        named_targets=$(cargo metadata --locked --no-deps --format-version 1 |
            jq -er --arg packages "${packages[*]}" --arg binaries "${binaries[*]}" \
                --arg errors_package "$errors_package" --arg errors_binary "$errors_binary" '
            ($packages | split(" ")) as $packages |
            ($binaries | split(" ")) as $binaries |
            [
                .packages[] | .name as $package |
                .targets[] |
                select(.test) |
                .name as $name |
                select(($packages | index($package)) != null or
                       ($binaries | index($name)) != null or
                       ($package == $errors_package and $name == $errors_binary)) |
                if .kind == ["test"] or .kind == ["bin"] then
                    "--\(.kind[0])=\(.name)"
                elif .kind == ["example"] or .kind == ["bench"] then
                    error("check i686 selection of new tested target \($package)::\($name)")
                else empty end
            ] | unique | if length == 0 then error("no selected test targets") else .[] end')
        mapfile -t targets <<< "$named_targets"
        targets=(--lib "${targets[@]}")
        ;;
    full)
        # No Cargo target restriction or PR-only runtime restriction.
        ;;
    *)
        echo "usage: $0 pull-request|full" >&2
        exit 2
        ;;
esac

# Keep the shipped non-JIT VarSlot layout in both runtime suites. The
# distinct feature-on JIT fallback witness is built by the following workflow step.
build=(--locked --workspace --features correxxt/nightly "${targets[@]}")
cargo nextest run "${build[@]}" --profile standalone --no-tests=fail -E "$filter"
