# Linux application parity benchmark

Run from the root on Linux 5.3+ with Python 3.12+, curl, and util-linux's prlimit. Build Correxxt
in the standard fat-LTO release configuration without the optional JIT, and use
the pinned ooRexx release oracle from scripts/setup-third-party.sh. You can also
supply separate frozen builds. Keep each executable with its own libraries: the
runner searches its directory and the adjacent lib directory. The parser needs
ooRexx's rxregexp.cls next to the oracle executable, and the Correxxt package
from this checkout.

    scratch=$(mktemp -d)
    systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 \
        python3 scripts/bench-parity.py \
        --oracle third_party/oracle/bin/rexx --candidate target/release/rexx \
        --inputs "$scratch/inputs" --output "$scratch/run" --fetch

If the user systemd bus is unavailable, use scripts/rss-cap.sh 8388608 instead
of the systemd-run prefix. Keep the cache and output outside the checkout.
Platforms other than Linux are not supported: the runner records Linux wait4 CPU
and peak RSS, and puts an additional 8 GiB address-space cap on each execution.
Python keeps the runner usable with two prebuilt interpreters and no Cargo
build; Rexx does not expose wait4 accounting or the needed process controls.

Use a new output directory each time. Reuse the input cache and omit --fetch on
later runs. The runner checks the pinned SHA-256 hashes even with cached files.
The inputs are ooRexx documentation tooling and the utility classes grammar at
SVN r13932, a pinned Rosetta Code word-frequency program, and a pinned
rexx-parser archive. No external program or generated output belongs in Git.

The four rows are the repository's fixed-work REXXCPS, railroad-diagram SVG
generation, word frequency on 64 copies of the same grammar, and rxcheck
parsing the SVG generator. The REXXCPS fixture preserves the original
1,000-clause body verbatim but replaces the calibration wrapper with a fixed
iteration count. Use --case to select rows and --reps 2 for a smoke run with both
orders. Runs alternate interpreter order and rotate workload order. Each
process has a private working directory, temporary directory and short,
mode-0700 API directory outside the output tree. ooRexx gets XDG_RUNTIME_DIR;
Correxxt gets REXX_API_DIR. After each measured process exits, the runner
stops detached rxapi helpers belonging to that run before removing its API
directory.
The harness rejects nonzero exit, nonempty stderr, and unequal output after
removing the REXXCPS version/rate lines and word-count elapsed time. It checks
all 346 SVG filenames and bytes and requires the parser success message.

Optional rows, selected explicitly with `--case`, leave the default
four-workload comparison unchanged. `mqzos` runs IBM's unmodified CSQUTIL
normalizer at commit `1f03bf75` on 4,096 generated queue definitions. It adds
file output and compound-variable work to the mix. Each run must match exact
stdout and the expected output-file hash. Pass `--fetch` on first use.

`shipment-rollup` streams 150,000 generated pipe-delimited shipment rows
through a date filter, grouped counts, and fixed-point price aggregation.
It is inspired by TPC-H Q1, not an official TPC benchmark. Generation is
outside timing; exact stdout is checked against an independently verified
SQLite reference hash. The interpreter does not use SQLite. Generate other
sizes with `bench/data-intensive/generate-shipments.py --rows N --output DIR`.

`forum-rank` scans a generated graph snapshot of 12,000 people, 300 forums
and 240,000 posts. It ranks forums by distinct country membership, semijoins
selected memberships to posts, and returns the top authors with stable ties.
It is inspired by LDBC SNB BI, not an LDBC benchmark result. SQLite independently
computes the expected report outside timing. See `bench/data-intensive/forum-rank.md`
for the scale knobs and the duplicate-membership witness.

The diagnostic rows below run checked-in programs and check exact
stdout, without downloading new inputs:

- `grid-bfs`: original grid pathfinding on deterministic walls; exercises
  arrays, queues, and branches. The output records the shortest distance,
  number of visited cells, and distance checksum over twelve passes.
- `interpret`: compile and run 20,000 short fragments with a heap string.
- `listops`: rotate, insert, remove and traverse a list with 100,000 live items.
- `parse-delimiters`: check both fields for all four variable-delimiter shapes
  used by REXXCPS. The existing mixed `parse.rex` remains a separate benchmark.

Compare candidate/oracle process CPU below or above 1 separately for each row.
The runs.jsonl file also records wall time, process peak RSS (KiB), and the
reported REXXCPS score; the summary reports median paired CPU ratios and their
ranges, not a pooled score. Process figures exclude helper processes and the
totals are not end-to-end toolchain timing. Record the build revisions, settings,
toolchain and host alongside the JSON results, and run on otherwise quiet
hardware for comparisons. Do not commit a run: it can contain third-party files
and output.
