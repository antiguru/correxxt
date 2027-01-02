#!/bin/bash
# Linux real-program differential: no GUI, MPD installation, or system logger needed.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
oracle=${REXX_CORPUS_ORACLE:-$root/third_party/oracle}
crate=${REXX_CORPUS_CRATE:-$root/target/debug}
framework=${REXX_CORPUS_FRAMEWORK:-$root/ootest/framework}
gnuplot=$(command -v gnuplot) || { echo "install headless gnuplot first" >&2; exit 1; }
for file in "$oracle/bin/rexx" "$crate/rexx" "$crate/bounded-run" "$framework/OOREXXUNIT.CLS"; do
    [ -f "$file" ] || { echo "missing $file (see corpus/README.md)" >&2; exit 1; }
done
declare -A source
while read -r repo revision hash; do
    source[$repo]=$root/third_party/corpus/$repo-$revision
    [ -d "${source[$repo]}" ] || { echo "run scripts/fetch-corpus.sh --sparrac first" >&2; exit 1; }
done < scripts/sparrac-corpus.tsv

work=$(mktemp -d /tmp/sparrac.XXXXXX)
echo "Sparrac corpus outputs in $work" >&2
mkdir "$work/packages" "$work/bin"
for package in "$oracle"/bin/*.cls; do
    case $(basename "$package") in
        rxregexp.cls | socket.cls | streamsocket.cls | mime.cls | smtp.cls) ;;
        *) cp "$package" "$work/packages/" ;;
    esac
done
# Wait for the persistent Gnuplot process to finish before hashing its files.
cat > "$work/bin/gnuplot" <<'WRAPPER'
#!/bin/bash
echo start >> "$GNUPLOT_TRACE"
"$GNUPLOT_BINARY" "$@"
rc=$?
echo "$rc" >> "$GNUPLOT_TRACE"
exit "$rc"
WRAPPER
cat > "$work/bin/logger" <<'WRAPPER'
#!/bin/sh
printf '%s\n' "$@" > logger.args
WRAPPER
chmod +x "$work/bin/"*
export GNUTERM=dumb GNUPLOT_BINARY="$gnuplot" TZ=UTC LC_ALL=C.UTF-8
unset COLOR
api=$root/include
. "$root/scripts/api-flags.sh"
for side in oracle crate; do
    mkdir -m 700 "$work/$side-service" "$work/$side-native"
    lib=$oracle/lib
    if [ "$side" = crate ]; then
        api_stage "$crate" "$work/$side-native"
        lib=$work/$side-native
    fi
    api_rpath "$lib"
    c++ -std=c++17 "${api_flags[@]}" "${source[eorexx]}"/src/*.cpp -o "$work/$side-native/eorexx" \
        -L"$lib" "${api_rpath_flags[@]}" -lrexx -lrexxapi -pthread
    c++ -std=c++11 -shared "${api_flags[@]}" "${source[oorexx-gnuplot-subcom]}/src/rxgnuplot.cpp" \
        -o "$work/$side-native/librxgnuplot.so" -L"$lib" "${api_rpath_flags[@]}" -lrexx -lrexxapi -pthread
done

stop_services() {
    REXX_API_DIR="$work/crate-service" "$crate/rxapi" --stop >/dev/null 2>&1 || true
    for pid in $(pgrep -x rxapi || true); do
        if tr '\0' '\n' 2>/dev/null <"/proc/$pid/environ" |
            grep -qx "XDG_RUNTIME_DIR=$work/oracle-service"; then
            kill "$pid" || true
        fi
    done
}
trap stop_services EXIT

engine() { # side program-directory executable arguments...
    local side=$1 project=$2 executable=$3
    shift 3
    local bin=$oracle/bin lib=$oracle/lib packages=$oracle/bin
    if [ "$side" = crate ]; then
        bin=$crate; lib=$work/crate-native; packages=$work/packages
    fi
    if [ "$executable" = rexx ]; then executable=$bin/rexx; fi
    env PATH="$work/bin:$bin:$packages:/usr/bin:/bin" \
        REXX_PATH="$project:$framework:$packages" LD_LIBRARY_PATH="$work/$side-native:$lib" \
        XDG_RUNTIME_DIR="$work/oracle-service" REXX_API_DIR="$work/crate-service" \
        GNUPLOT_TRACE="$PWD/gnuplot.trace" \
        "$crate/bounded-run" -v 4194304 -k 2 60 "$executable" "$@"
}

normalize() { # TinyLog's timestamp is the only nondeterministic part of its log records.
    sed -E 's/[0-9]{1,2} [A-Za-z]+ [0-9]{4} [0-9]{2}:[0-9]{2}:[0-9]{2}/DATE TIME/g; s/[0-9]{2}:[0-9]{2}:[0-9]{2}/TIME/g' "$1"
}
failures=0
check() { # project case args... ; invokes a Rexx program unless selected below
    local project=$1 name=$2
    shift 2
    local src=${source[$project]} run=$work/run side out rc=0 failed=0 file
    for side in oracle crate; do
        out=$work/$project-$name-$side
        mkdir "$out"
        rm -rf "$run"
        mkdir "$run"
        (
            cd "$run"
            case "$project/$name" in
                eorexx/*)
                    engine "$side" "$src" "$work/$side-native/eorexx" "$@" ;;
                oorexx-mpd/*)
                    engine oracle "$src" rexx "$root/scripts/sparrac/mpd-server.rex" >"$out/protocol" 2>"$out/server.err" &
                    server=$!
                    trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true' EXIT
                    for ((i=0; i<100; i++)); do [ ! -s port ] || break; sleep .05; done
                    [ -s port ] || exit 1
                    engine "$side" "$src" rexx "$root/scripts/sparrac/mpd-client.rex" "$(cat port)" || exit $?
                    wait "$server" || exit $?
                    printf 'status\ncurrentsong\n' | cmp - "$out/protocol" || exit 1
                    ;;
                oorexx-math-sequences/test*)
                    mkdir tests
                    ln -s "$src/Math" Math
                    cd tests
                    engine "$side" "$src" rexx "$src/tests/$name.rex" ;;
                *)
                    engine "$side" "$src" rexx "$@" ;;
            esac
        ) </dev/null >"$out/stdout" 2>"$out/stderr" || rc=$?
        if [ "$rc" != 0 ]; then failed=1; fi
        printf '%s\n' "$rc" > "$out/rc"
        rc=0
        case "$project/$name" in
            oorexx-mpd/*)
                printf '0.24.0\nplay\nTest song\nTest artist\n' | cmp - "$out/stdout" || failed=1
                [ ! -s "$out/server.err" ] || failed=1 ;;
            oorexx-tinylog/*)
                for file in "$out/stdout" "$out/stderr" "$run"/*.log; do
                    [ -f "$file" ] || continue
                    normalize "$file" > "$out/$(basename "$file").normalized"
                done
                for file in "$run"/*.log "$run/logger.args"; do
                    [ -s "$file" ] || continue
                    cp "$file" "$out/"
                done
                case "$name" in
                    basic | rotate_log | outputs)
                        [ -s "$run/$name.log" ] || failed=1 ;;
                    syslog) [ -s "$run/logger.args" ] || failed=1 ;;
                esac
                ;;
            oorexx-math-sequences/test*)
                grep -Eq 'Count of tests ran: *[1-9][0-9]*$' "$out/stdout" || failed=1
                grep -q 'Count of failures: *0$' "$out/stdout" || failed=1
                grep -q 'Count of errors: *0$' "$out/stdout" || failed=1
                grep '^Count of' "$out/stdout" > "$out/stdout.normalized" || failed=1 ;;
            oorexx-gnuplot/* | oorexx-gnuplot-subcom/*)
                for ((i=0; i<600; i++)); do
                    if [ -s "$run/gnuplot.trace" ] &&
                        [ "$(grep -c '^start$' "$run/gnuplot.trace")" = "$(grep -c '^[0-9]' "$run/gnuplot.trace")" ]; then
                        break
                    fi
                    sleep .05
                done
                [ -s "$run/gnuplot.trace" ] && ! grep -qE '^[1-9][0-9]*$' "$run/gnuplot.trace" && [ "$i" -lt 600 ] || failed=1
                case "$name" in
                    gnuplot_outputs)
                        [ -s "$run/output.png" ] && [ -s "$run/output.svg" ] && [ -s "$run/output.pdf" ] || failed=1 ;;
                    session_explicit_outputs)
                        for n in $(seq -w 1 100); do [ -s "$run/output_$n.png" ] || failed=1; done ;;
                    subcom) [ -s "$run/smoke.png" ] || failed=1 ;;
                esac
                # PDF creation dates are not reproducible; compare PNG and SVG contents.
                (cd "$run"; for file in *.png *.svg; do [ ! -f "$file" ] || sha256sum "$file"; done) > "$out/images"
                cp "$run/gnuplot.trace" "$out/" 2>/dev/null || true
                ;;
        esac
    done
    for file in stdout stderr; do
        local a=$work/$project-$name-oracle/$file b=$work/$project-$name-crate/$file
        if [ -f "$a.normalized" ] && [ -f "$b.normalized" ]; then a=$a.normalized; b=$b.normalized; fi
        diff -u "$a" "$b" || failed=1
    done
    for file in "$work/$project-$name-oracle"/{*.log.normalized,logger.args,images,protocol}; do
        [ ! -f "$file" ] || diff -u "$file" "$work/$project-$name-crate/$(basename "$file")" || failed=1
    done
    if [ "$failed" = 0 ]; then
        printf '%s/%s\tPASS\n' "$project" "$name"
    else
        printf '%s/%s\tFAIL\n' "$project" "$name"
        failures=$((failures + 1))
    fi
}

for repo in oorexx-ranges oorexx-math-sequences oorexx-dotenv; do
    for file in "${source[$repo]}"/examples/*.rex; do check "$repo" "$(basename "$file" .rex)" "$file"; done
done
for test in testArithmeticSequence testGeometricSequence; do check oorexx-math-sequences "$test"; done
for test in basic custom_formatter levels outputs rotate_log syslog; do
    check oorexx-tinylog "$test" "${source[oorexx-tinylog]}/examples/$test.rex"
done
check oorexx-mpd now_playing
for test in gnuplot_outputs session_explicit_outputs simple_2D; do
    check oorexx-gnuplot "$test" "${source[oorexx-gnuplot]}/examples/$test.rex"
done
check oorexx-gnuplot-subcom subcom "$root/scripts/sparrac/subcom.rex"
check eorexx hello "${source[eorexx]}/examples/hello.rex"
check eorexx mean "${source[eorexx]}/examples/mean.rex" 1 2 3
check eorexx eval --eval 'say 2+2'
[ "$failures" = 0 ]
