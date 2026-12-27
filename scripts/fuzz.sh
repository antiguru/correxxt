#!/bin/bash
# Fuzzes the targets of fuzz/ for a time each, several at once, and keeps what they learn in
# fuzz/corpus/. Exits 1 when a target failed; the input is then in fuzz/artifacts/TARGET/.
#
# Usage: fuzz.sh SECONDS [TARGET...]
#
# Without a target it runs all of them. FUZZ_JOBS sets how many run at once (default: one for each
# processor). Run it under the memory cap (docs/developing.md). It needs a nightly toolchain and
# cargo-fuzz (docs/design/testing.md, Fuzzing).
set -eu
if [ "$#" -lt 1 ]; then
    echo "usage: fuzz.sh SECONDS [TARGET...]" >&2
    exit 2
fi
seconds=$1
shift
cd "$(dirname "$0")/../fuzz"
if [ "$#" -eq 0 ]; then
    # shellcheck disable=SC2046
    set -- $(cargo +nightly fuzz list)
fi

# The PKCS #12 target reads a selector, a password up to a NUL and then the file.
keystores=$(mktemp -d)
logs=$(mktemp -d)
trap 'rm -rf "$keystores" "$logs"' EXIT
tls=../src/correxxt/tests/oosockets_tls
for file in "$tls"/*.p12; do
    for selector in 0 1 2 3; do
        { printf "\\00$selector"'test\0'; cat "$file"; } > "$keystores/$selector-$(basename "$file")"
    done
done

fuzz() {
    target=$1 longest=1024 seeds=seeds/$1 limits=
    # A generator that reads its input as choices makes little of a short one, so libFuzzer
    # starts these at full length.
    case $target in
    number) longest=160 limits=-len_control=0 ;;
    template) longest=200 limits=-len_control=0 ;;
    interpret) longest=300 limits=-len_control=0 ;;
    parser | parsed_image | compiled_image) longest=4096 ;;
    tls_pkcs12) longest=4096 seeds=$keystores ;;
    tls_*) longest=4096 seeds=$tls ;;
    esac
    [ -d "$seeds" ] || seeds=
    mkdir -p "corpus/$target"
    # Without AddressSanitizer: its shadow memory does not fit under an address space limit.
    # shellcheck disable=SC2086
    cargo +nightly fuzz run -s none "$target" "corpus/$target" $seeds -- "-max_len=$longest" \
        $limits -timeout=10 -rss_limit_mb=2048 "-max_total_time=$seconds" > "$logs/$target" 2>&1 || {
        echo "=== $target failed" >&2
        grep -v '^#\|^INFO\|^WARNING\|# Uses' "$logs/$target" >&2
        return 1
    }
    # Keep the inputs that reach something no other one reaches.
    cargo +nightly fuzz cmin -s none "$target" "corpus/$target" -- "-max_len=$longest" \
        -timeout=10 -rss_limit_mb=2048 >> "$logs/$target" 2>&1
    echo "$target: $(grep '^Done' "$logs/$target" | head -1), $(ls "corpus/$target" | wc -l) inputs kept"
}
export -f fuzz
export seconds keystores logs tls

cargo +nightly fuzz build -s none
printf '%s\n' "$@" | xargs -P "${FUZZ_JOBS:-$(getconf _NPROCESSORS_ONLN)}" -I{} bash -euc 'fuzz {}'
