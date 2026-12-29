#!/bin/bash
# stress.sh LIBDIR LABEL RUNS MODE...: runs the fork driver of LIBDIR, three at a time, and
# samples the threads of the first that hang.
lib=$1 label=$2 runs=$3; shift 3
cd "$lib" || exit 1
ln -sf librexx.dylib librexx.4.dylib
ln -sf librexxapi.dylib librexxapi.4.dylib
python3 "$SRC/ci/diag/patch.py" "$SRC/src/correxxt/tests/classic_api/hostforks.cpp" > hf2.cpp || exit 1
c++ -g -Wall -pthread -I "$SRC/include" -I "$SRC/include/platform/unix" hf2.cpp -L. -lrexx -lrexxapi -Wl,-rpath,"$PWD" -o hostforks || exit 1
export LABEL=$label
export PATH="$PWD:$PATH" DYLD_LIBRARY_PATH="$PWD"
one() {
  out=$RUNNER_TEMP/$label.$1.$2
  REXX_API_DIR=$RUNNER_TEMP/api.$label.$1; export REXX_API_DIR; mkdir -p -m 700 "$REXX_API_DIR"
  for i in $(seq "$3"); do
    ./hostforks $2 > "$out.now" 2>&1 & pid=$!
    for _ in $(seq 200); do kill -0 $pid 2>/dev/null || break; sleep 0.1; done
    if kill -0 $pid 2>/dev/null; then
      echo hung >> "$out.res"
      if mkdir "$RUNNER_TEMP/sampled.$label.$(ls -d "$RUNNER_TEMP"/sampled.$label.* 2>/dev/null | wc -l | tr -d ' ')" 2>/dev/null && [ "$(ls -d "$RUNNER_TEMP"/sampled.$label.* | wc -l)" -le 2 ]; then
        sample $pid 1 -file "$RUNNER_TEMP/$label.$1.$i.sample" >/dev/null 2>&1
      fi
      kill -9 $pid
    else
      cat "$out.now" >> "$out.res"
    fi
    wait $pid 2>/dev/null
  done
}
for mode in "$@"; do
  for k in 1 2 3; do one $k "$mode" $((runs / 3)) & done; wait
  echo "=== $label $mode"; cat "$RUNNER_TEMP/$label".?."$mode".res | sort | uniq -c | sort -rn | head -60
done
for f in $(ls "$RUNNER_TEMP/$label".*.sample | head -5); do [ -f "$f" ] && { echo "--- $f"; sed -n '/Call graph/,/Total number/p' "$f" | cut -c1-200 | head -260; }; done
true
