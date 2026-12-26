# Testing

## What correct means

The language specification under `spec/` is normative. ooRexx is the differential instrument: a
program's stdout, stderr and exit status on correxxt must match ooRexx's byte for byte, compared
as separate streams. Every intended difference in what the specification fixes is a numbered
Deviation in `spec/src/deviations.md`; such a difference with no Deviation is a defect on one side,
settled in the specification before it is settled in code. A new Deviation needs the project
owner's ruling. Each active Deviation has a check that catches drift: a spec rule ending
`.deviation.N`, a model test or gate table it licenses, or a witness in `licensed_divergences.rs`,
recorded in `corpus/deviations.tsv`. One that no test here can show is marked `untestable` in that
table, and its entry says why (`every_active_deviation_is_checked` in `tests/spec.rs`).

A comparison checks only what the specification fixes. For an error that is the code and the
subcode (`r[conv.error.name]`): the wording of a message (`r[conv.error.text]`) and the items of
`ADDITIONAL` for an error the interpreter raises (`r[conv.error.additional]`) are free, so a check
that compares them tests behaviour nothing promises. A test that needs an error compares its
`Error N.M`, or `condition('O')~code`, and not the text after it. The traceback lines of built-in
methods (`r[class.stackframe.builtin]`) are not compared either. The differential harnesses have
no way to mark part of a program's output as unspecified and compare every byte, so a
differential program prints only what the specification fixes. The one cut they make is on an
error report line, compared up to the colon after its numbers. Each harness that compares a run's
error stream makes it there, and the spec makes it on an example's output too, so an output block
shows a report line without its text.

Precedence is the one exception to that rule. Which of several faults of one operation raises its
error is unspecified (`r[conv.error.precedence]`), so a difference in it between correxxt and
ooRexx is neither a Deviation nor a defect. The harnesses still demand ooRexx's precedence, as a
convenience that keeps them quiet, and correxxt keeps ooRexx's precedence where it has it. A
comparison where correxxt keeps an older precedence of its own, such as the argument count
checked first in a native builtin or LOSTDIGITS before an operator's error, carries a licence
row that cites `r[conv.error.precedence]` in place of a Deviation, or its program is reduced to
one fault. A differential program may assert a two-fault outcome on which both agree.

Where ooRexx is defective (a crash, an unbounded loop, an answer that depends on memory layout),
correxxt does not reproduce the defect. `corpus/oracle-crashes.txt` lists the programs that
crash ooRexx; no differential case may run one.

Checks against the ANSI X3.274 standard record three values per finding: what ANSI says, what
ooRexx does, what correxxt does. Where ooRexx departs from ANSI, correxxt follows ooRexx, so a
two-way comparison against ANSI would report deliberate choices as defects.

## The differential corpus

`corpus/` holds deterministic programs: `lang/` (language features), `errors/` (parse errors
through `rexxc`), `expr/`, `num/`, `model/` and `gate-tables/`. `differential.txt` names
the programs `tests/corpus.rs` runs under both interpreters. stdout and exit status compare byte for
byte; stderr does too, apart from a narrow trace-indent normalisation that a program can opt out of.
Both sides' stderr is cut first (`tests/support/error_text.rs`), by the structure the specification
fixes and never by a wording: an error report keeps its code, the lines of an interactive trace stop
keep `+++` and the code, a trace announcement keeps its flag, and a traceback line of a built-in
level (blank number column, `*-*`, a text that names it in double quotes and ends with a period) is
dropped. A numbered traceback line whose text names the package `REXX` as its last quoted string is
a library level and is normalised to a placeholder. Stdout is compared whole, except where the
group runner masks it (an ooTest group's holds the traceback of an error a test meets, so the
runner cuts the lines of an error report and the built-in levels of a traceback and compares every
other line whole; the simulation gate compares a program row's stdout whole), so a program in
this corpus prints the codes, flags and Rexx levels of a run and never the wording of a message,
an announcement or a built-in level.
A program here prints nothing that varies between runs of one interpreter.

A program that needs files runs in a directory of its own at the same absolute path on both sides,
emptied between runs. A `<name>.env` sidecar sets `PATH`, `REXX_PATH`, `CWD` or `LD_LIBRARY_PATH`
for both sides, and a `<name>.d/` directory holds fixtures.

Each `corpus/lang/*.rex` has a recorded copy of its source lines under
`src/parse/tests/sourceline_oracle/`, and `SOURCELINE` is checked against it; editing
a corpus program means regenerating that file as the test's module comment describes.

Other tables in `corpus/` are derived from ooRexx, ooTest or `oodocs` and committed with the
revision they were derived at: builtin and keyword exemptions, method bodies, collection and
introspection argument tables, refusal sites and their dispositions.

## The ooTest suite gate

`tests/suite.rs`, under `REXX_SUITE_GATE=1`, runs every group `testOORexx.rex` finds under
`ootest/ooRexx`, each through its single-group form, on correxxt and on ooRexx, each side from a
fresh copy with its own API service.

* A group passes when every test in its expected set started and passed, every test that ran is
  expected or listed, and the run ended normally. The expected set is the group's test methods,
  enumerated from source, less its rows in `corpus/suite-licences.txt` (Deviation,
  environment and known-flaky rows, each with a checked reason) and
  `corpus/suite-not-run.txt` (tests the framework does not run on this host).
* An Excluded row of `suite-not-run.txt` takes a whole group out of the gate on correxxt: its
  test field is `*`, and its reason names the issue whose resolution ends the exclusion. Both
  sides still run the group. `verdicts.tsv` gives it the verdict `excluded` with the row's reason,
  and the per-test record gives each of its tests the owner `Excluded` and the crate verdict
  `excluded: REASON`. The group is red only when correxxt passes it, so the row goes once its
  cause is gone; the row check fails a row of a group that does not exist, one that names no
  issue, and any other row of an excluded group.
* The `extensions/sockets` groups run on a nightly build only: the stable build does not ship
  ooSockets (`r[oosockets.index.nightly]`), so the suite gate leaves them out there and names each
  on standard error. The suite gate's CI job builds nightly. The crate side's `bin` gets every
  class file of ooRexx's `bin` but the ones `WITHHELD_CLASS_FILES` names, such as
  `oosockets.cls`, so the crate side runs its own copies of those packages, not ooRexx's. A group that tests parts correxxt does not implement yet is an Excluded
  row naming the issue: #1970 for DTLS and #1954 for the features of the r14152 pin. The row
  covers the whole group, so a group with one such test is out of the gate with its other tests,
  and a Deviation or Unspecified row for a test of it waits until the row goes, since the row check
  refuses one in an excluded group; the row's reason then names the Deviation or the rule that the
  test fails against, as TLSSocket's does for `TEST_THE_OPENSSL_VERSION`. A group with no such test gates like any other.
* The concurrency list holds no ooSockets test: `corpus/sim-gate.tsv` has no rows for the
  `extensions/sockets` groups, and its table check requires rows for every group the list names (#2029).
* An unspecified row in `suite-licences.txt` leaves its test in the expected set and names, by
  line in the group file, the assertions that check what a cited rule leaves unspecified, such as
  a message's wording. In each side's copy a guard in front of each named line keeps that
  assertion from running while one of its rows' tests runs, on the same line, so no line number
  changes; a shared helper's assertion still runs for every other test. A named line starts an
  assertion, or is an IF ending in THEN whose next line does, and lies in the row's test or in a
  method or routine that is no other test; the row check fails a line that does not. An assertion
  that checks wording and specified behaviour in one call stays exempt, and its row says so.
  A branch whose condition tests wording, such as the routine announcement's, is not an assertion:
  the row names its IF line as `conditions LINES as EXPRESSION; `, and the copy's condition on that
  line becomes the pair of the row's tests running EXPRESSION, a structural test of the same
  distinction, and every other test running the line's own condition, so the assertions in the
  branch's bodies stay gated. The row check fails a condition line that is no IF ending in THEN or
  that lies in another test, and the rewrite keeps the line and its THEN, so an ELSE binds as
  before. Both conditions are evaluated, so the line's own must not raise for the row's tests.
* A crash, refusal, timeout or memory kill on correxxt renames the last started test out and runs
  the group again, so one failure does not hide the rest.
* Runs are bounded: ooRexx 300 s, correxxt four times ooRexx's time and at least 60 s, under a
  memory cap. The suite revision is pinned in `corpus/suite-revision.txt` and asserted.
* ooRexx's results are reported beside correxxt's and never gate.
* The `suite` job of `.github/workflows/gate.yml` runs the gate nightly, and on a pull request
  that changes that workflow or the pinned ooRexx and ooTest trees. It uploads `target/suite/` as
  the `suite-gate` artifact. When the gate fails, the job's log lists each red group's line of
  `verdicts.tsv` and prints `failures.txt`: the failure and error blocks of each side's `-V 2`
  output for every red group, at most 25 blocks a side and 40 lines a block, so that why a group
  is red can be read without the artifact.

## Generate a conformance summary

From the checkout root, render the inventories at the current commit with
`rexx scripts/conformance_summary.rex > conformance.md`. Use a built
correxxt `rexx` and Git. The report includes the ooRexx gitlink, ooTest
revision, recorded built-in probe statuses, and the reasons for suite
exclusions and corpus programs outside the differential.

To add observations, run the gates from the same clean checkout and record
`git rev-parse HEAD` with their output. The differential corpus test binary
writes its strict shard reports to stderr. Save that stream for
`--corpus-log` when running with `REXX_CORPUS_GATE=1`. Reports from a subset
of shards describe only that subset. For `--suite-report`, use the
`tests.tsv` written by `REXX_SUITE_GATE=1` beside the suite table. Set
`REXX_SUITE_TABLE` to a fresh path if you need to keep several runs. A
restricted suite run is reported as selected groups. The record ends with a
`# judged` line for each group the run judged and a last line `# complete N`
that counts them. A record without them is reported as unverified, and one
whose completion lines disagree with its rows stops the renderer. A complete
full run must also match the pinned group census in `corpus/suite-groups.txt`
exactly. Historical inventory commits without this manifest can display
observations, but their group completeness remains unverified.

```sh
rexx scripts/conformance_summary.rex \
    --run-commit "$(cat results/commit)" \
    --corpus-log results/corpus.log \
    --suite-report results/tests.tsv > conformance.md
```

Either results input can be omitted independently. The run commit is supplied
by the caller because the gate records do not contain it. The renderer checks
it against the inventory commit, checks the suite revision when supplied, and
prints the tracked inventory separately from observed results.

The suite tables group ooTest tests into areas. A test the concurrency list
([`derived-list.txt`](../../src/correxxt/tests/concurrency_tests/derived-list.txt))
names belongs to Concurrency, whichever group holds it; its group's other tests
stay in the group's area. Every other test takes its group's area from the
directory layout under the ooTest root: `api/` is Native API; under `base/`,
`bif` is Built-in functions (Streams for the stream functions), `class` is
Classes, `directives`, `expressions`, `keyword` and `rexxutil` are the areas
of those names, and `runtime.objects`, `security.manager`, `source.file` and
`special.variables` together are Runtime and source; under `extensions/`,
`platform`, `rxsock` and `sockets` are Platform extensions, RxSock and
ooSockets and the rest are Other extensions; `samples/`, `utilities/`,
`regressions/` and `doc/` are Samples, Utilities, Regressions and
Documentation examples. Other holds what is left. A group excluded whole has
no test to name, so it takes its group's area. A row of the concurrency list
that does not have the form group, test, reason stops the renderer.

Run `bash scripts/conformance_summary_tests.sh` under the same memory
cap as the interpreter tests. Set `REXX` to select a specific built
interpreter.

The `conformance` job of `.github/workflows/gate.yml` renders the summary
wherever that workflow runs either gate, whatever the gates concluded. It
passes the gate job's standard error, which that job keeps as the `gate-log`
artifact, as `--corpus-log` when it holds a strict shard report, and the
suite gate's `tests.tsv` as `--suite-report` when the suite job wrote one.
The summary goes to the job summary and, rendered as a one-page mdBook with
its Markdown source, to the `conformance` artifact. A run on main publishes
that page to the documentation site's `conformance/` directory, which the
README links.

## The BSF4ooRexx suite

The `bsf4oorexx` CI job runs `scripts/run-bsf4oorexx.sh`: it exports BSF4ooRexx from its svn
repository at the revision pinned in the script, compiles its Java classes and its JNI library
(against `include/`, linked to a release `librexx.so.4` and `librexxapi.so.4`), and runs every
`.testGroup` under `bsf4oorexx.dev/testUnits` on the release `rexx`, each under a memory cap and a
per-group time bound (`BSF_TIMEOUT`). The cap holds for local runs only: CI's `memcap` passes the
command through, so CI runs have no memory cap. The groups it finds must be the ones
`ci/bsf-groups.txt` lists, or the fetch fails and the run stops. Groups that fail for a known cause
are listed with it in `ci/bsf-expected-failures.txt`: a second interpreter instance cannot reach the
first's objects (Deviation 85, #731). Each listed group also names the tests it fails, with their
classes, as ooTest reports them in the group's log. It is an expected failure only when it exits 0
and the tests it fails are exactly those, so a test that starts or stops failing fails the job. A
listing covers failed tests only. Any other group that does not pass fails the job, and so does a
listed group that passes, crashes, times out or runs no tests. Tests that assert an upper bound on
how long a sleep took are listed in `ci/bsf-retried-tests.txt` (#1224): a loaded host stretches the
measured window past the test's margin under the oracle and correxxt alike. A group listed there
runs once more when its run ends normally and fails only the tests listed for it, and its second
run decides its verdict. Every group uses one API service, in a fresh private directory under the
temporary directory, which the script stops and removes when it ends. The script also runs locally,
with the environment overrides listed in its header.

## The programs for the parser

`corpus/parser/` holds what reading a program must answer. 241 programs stand there with their
output, errors and trace, and `scripts/parser_tests/cases.py` runs them. Two million small programs
are not stored: `scripts/parser_tests/check.py` makes them by rule and from a seed, and compares a
checksum of the answers to every 400 of them with `corpus/parser/checksums.txt`. Where one differs,
the script builds the commit that last wrote the checksums, runs those programs with both
interpreters and prints the ones that changed. The BSF4ooRexx job, which has a release build, runs
the longer programs and a sample of the small ones on every change, and the `Parser nightly`
workflow runs all of them on `main` once a night and on a change to the parser.

The checksums say that an answer changed, not that it was right. When they were first written, every
answer was compared with ooRexx's, and the differences were those of the Deviations. After a wanted
change, look at the programs that the script prints before `check.py record` writes them anew.

## The ooSQLite examples

The `ooSQLite nightly` workflow runs `scripts/run-oosqlite.sh` on `main` once a night. It exports
ooSQLite and the APICommon helper it compiles with from ooRexx's svn repository at the revision
pinned in the script (both are under ooRexx's licence, so nothing of them is committed), compiles
`liboosqlite.so` and the example extension libraries unmodified against `include/`, and runs each
example program listed in `ci/oosqlite-examples.txt` on the release `rexx` and on the oracle, from
the same fresh copy of the examples tree. Exit status and standard output must match byte for
byte, and standard error in its error codes only. The examples found must be exactly the listed
ones. An example listed with its reason in `ci/oosqlite-expected-differences.txt` must instead match
up to the order of the words on each line (Deviation 33: a result row kept as a `Directory` lists
its columns in the order they were put), and fails the run if it matches exactly. ooSQLite keeps
local object references across native calls, so this is the run that exercises Deviation 95's
rule. The script also runs locally, with the environment overrides listed in its header.

Older, narrower instruments still run: extracted ooTest assertions run standalone
(`assertions.rs`, `bif_assertions.rs`, `keyword_assertions.rs`), and gate tables of directive,
concept and class rows (`gate_tables/`).

## Simulation

The simulation mode (see `architecture.md`) has its own gate in `tests/group_runs/whole_groups.rs`:
the concurrency test groups and corpus programs, run under seeds derived by rule and a fixed mix of
policies (`corpus/sim-gate.tsv`). It fails on a panic, a scheduler invariant breach, a
determinism breach, a hang, a design-limit refusal where ooRexx does not deadlock, or a failed
check of the program's own that no recorded ooRexx outcome shares. Known exceptions are rows in
`corpus/sim-exempt.tsv`. ooRexx outcomes per group part are committed under
`corpus/sim-oracle/`, and differences from them are reported, never gating. A program row
compares its stdout whole and its stderr after the structural cut of `tests/support/error_text.rs`;
a group part's stdout is cut like the group runner's (error-report and built-in traceback lines
only). A change to what a row compares changes the digests of its recorded outcomes, so the sets
are refreshed with a full `REXX_SIM_ORACLE_REFRESH=1` run in the same change. A failing run
prints a replay line naming the group, part, seed and policy.

## Test tiers

A test belongs to one of three tiers, by what it needs. The regular tier needs only files of this
repository and the ooTest and `oodocs` checkouts. The source tier also reads files of the pinned
`third_party/ooRexx` submodule: the `api/` headers, the builtin function and directive parser
sources, and the `testbinaries/`, `extensions/` and `samples/` programs that the upstream-built
tests compile or run. The oracle tier runs or loads the built ooRexx, `third_party/oracle` and its
`build/lib` extension libraries. The source and oracle tiers together are the upstream tier.

* The `standalone` nextest profile runs the regular tier. The `build` CI job compiles the test
  archive and the six `shard` jobs run this profile over it, all on a checkout with no submodule
  and no oracle build.
* The `upstream-tier` CI job runs the rest of the archive, the upstream tier, with the same
  profile and `--ignore-default-filter -E 'not default()'`, on a checkout with the submodule and
  the oracle build. The `ci` profile still runs every test in one go. The `spec-oracle` job runs
  the specification's examples on the oracle, and the `pinning` job runs the pinning reports. The `jit` job builds the `jit` feature, runs
  clippy with it, and runs the JIT's own tests in debug, where the Cranelift verifier checks every
  loop compiled. The `jit-eager` job builds it with `--cfg jit_eager`, which compiles every loop
  at its first pass and skips the cost gate and retirement, and runs the specification's examples
  and the corpus in gate mode, so that loops too short to reach the threshold run compiled too.
  macOS nightly runs the JIT's own tests on AArch64, beside the regular tier and the macOS build
  and clippy, the one part a pull request labelled `macos` runs too. The Windows checks, where the
  library's tests do not build, run the JIT's cases through a `rexx.exe` built with the feature
  (`ci/jit-cases.rex`). The i686 job checks that on 32-bit x86 the feature compiles nothing.
* The `upstream-interface` CI job needs the submodule and no oracle. It checks the generated
  tables against the pinned sources, the internal routine names, the ABI dump against the pinned
  headers, and the names of `include/` against them.
* The gates (`REXX_CORPUS_GATE`, `REXX_SUITE_GATE` and the others in the environment table) compare
  against the oracle, so they need the oracle tier. Gate mode runs under `cargo test`, not
  nextest.

A test that needs the submodule or the oracle fails loudly when it is absent; it does not skip.
The `standalone` profile's `default-filter` keeps it out of the regular run, and a comment beside
the filter in `.config/nextest.toml` records each entry's tier and the path it needs. The one
exception is a test that compares against the oracle only in gate mode, such as
`an_unreadable_console_is_end_of_input`: it stays in the profile, and it prints that it was skipped
and returns when its gate variable is unset.

## Test runners

CI runs `cargo nextest run --workspace --profile ci` and then `cargo test --workspace --doc`.
nextest runs every test as a process of its own, in parallel across binaries, where `cargo test`
runs one binary at a time; a binary of a few long tests bounds the wall-clock time. Both runners
are supported, so a test may not assume the process it runs in is shared with the rest of its
binary, or that it is alone.

`.config/nextest.toml` holds the configuration:

* The `wall-clock` test group holds the tests whose assertion is a time boundary: a signal inside
  a sleep, a halt, a prompt before a read, a watchdog deadline. They run one at a time and claim
  four test threads each.
* Tests started by nextest share one oracle `XDG_RUNTIME_DIR` per run, keyed by
  `NEXTEST_RUN_ID`, so a run starts one oracle `rxapi` and not one per test; a watcher stops it
  after nextest has ended. Under `cargo test` each test process has a directory of its own.
* Gate mode (`REXX_CORPUS_GATE=1`) runs under `cargo test`: the group runner's quiet-machine and
  row bounds hold within one process, which nextest does not provide.
* The method-body table runs against an API service directory of its own, set by a setup script:
  its `RexxQueue create` row is stable only against a service no other test holds open.
* A harness that gives a run an API service of its own makes a fresh `0700` directory under the
  temporary directory (`tests/support/api_socket.rs`), never under the target directory, and
  fails when its socket path would not fit: a `REXX_API_DIR` whose socket path is too long is
  refused, so the run would get no API service at all.
* `scripts/build-testbinaries.sh` and `scripts/build-extensions.sh` take a lock and skip a build
  whose inputs are those of the build already present, so tests that need them may start at once.
  Both compile against `include/`. `build-testbinaries.sh --stage-only` only stages `librexx` and
  `librexxapi`, which needs no upstream source: the drivers this repository owns link against that.

## Property tests

Hegel (`hegeltest`, pinned to 0.54.10 while its API is in beta) generates and shrinks inputs in
opt-in unit tests on 64-bit Linux under `--cfg hegel_tests`. Its dependency and tests are absent
from ordinary builds, other targets and the Loom and Miri builds. `property-nightly.yml` runs
both properties in one nightly job (also available by hand), without building ooRexx. Each
property checks 100 cases; in CI Hegel selects its `ci` profile, derives the random seed
from the test name and turns off the example database. Local runs keep failing examples in
`.hegel/examples` under the working directory and try them first; the directory is ignored by Git.

* `hegel_generated_plain_run_programs_match_the_driver` generates complete programs from a bounded
  Lark grammar and reuses the plain-run test switch. It compares stdout and stderr bytes and exit
  status, requires successful completion and checks that every generated program entered plain
  runs. The generator keeps loops finite and exercises assignments and conditional branches.
* `hegel_queue_operations_agree_with_a_vector` generates bounded operations on a Rexx Queue and
  checks their answers and intermediate states against a Rust vector, including stored NIL,
  missing indexes, head/tail and iteration order.

Run either property under the usual memory cap, for example:

```sh
CI=1 RUSTFLAGS="--cfg hegel_tests" systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 \
    cargo test --locked -p correxxt --lib hegel_generated_plain_run_programs_match_the_driver
CI=1 RUSTFLAGS="--cfg hegel_tests" systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 \
    cargo test --locked -p correxxt --lib hegel_queue_operations_agree_with_a_vector
```

The Hegel failure report gives a seed or replay annotation and the shrunk input. Keep a minimized
reproducer as an ordinary regression when it exposes an interpreter defect. For a seed replay
independent of the example database, set `HEGEL_SEED` to the reported seed and
`HEGEL_DATABASE=disabled`. `HEGEL_PHASES=generate` disables shrinking when inspecting an initial
failure; omit it to shrink. These properties are internal algorithm/model checks, not new claims
of ooRexx compatibility or exhaustive input coverage.

## Shrinking a failing simulation trace

Use the same interpreter build, working directory and program arguments that recorded the failing
trace. Start from the repository root under the usual test memory cap. The shrinker runs each
replay under `bounded-run`, which it looks for beside `--rexx` (default `target/debug/rexx`), so
build both:
`cargo build --locked -p correxxt -p correxxt-capi -p correxxt-capi-rxapi --lib --bin rexx --bin bounded-run`.

```sh
REXX_SWITCH_MODE=sim:7,uniform:0.3,trace=failed.trace target/debug/rexx example.rex
target/debug/rexx scripts/shrink-sim-trace.rex failed.trace smaller.trace -- example.rex
REXX_SWITCH_MODE=sim:replay=smaller.trace target/debug/rexx example.rex
```

The shrinker checks for a repeatable nonzero exit with the same stdout and stderr, excluding the
interpreter's final simulation summary. It tries omitting blocks of decisions, retaining forced
preemptions and using FIFO defaults for omitted picks. Each accepted trial records the decisions
it actually took, which must then reproduce the failure in strict replay. The output is an ordinary
trace file. An existing output file is refused.

The search is bounded by `--trials` and `--timeout` and may leave some removable decisions. The
program runs repeatedly with stdin at EOF, so use a fixture whose state can be reused between runs.
Use `--rexx` if the original trace was recorded with a binary at a different path.

## Fuzzing

`fuzz/` holds cargo-fuzz targets. It is its own crate outside the workspace, so stable builds and
`cargo deny` never see libFuzzer; it needs a nightly toolchain and `cargo install cargo-fuzz`.
Run a target from `fuzz/` under the memory cap, without AddressSanitizer (its shadow memory does
not fit under `ulimit -v`), with libFuzzer's own limits as well:

```sh
cargo +nightly fuzz run -s none regexp -- -max_len=1024 -timeout=10 -rss_limit_mb=4096 -max_total_time=600
```

The `regexp` target splits its input at the first NUL into a pattern and a subject and calls
`correxxt::exercise_regexp`, which compiles the pattern, runs every matcher of the RxRegExp engine
on the subject and panics when an answer is out of range, when `pos` and `match` disagree on where
the first match starts, or when a pass pops more automaton states than four times the subject
length plus one, times the state count. MAXIMAL `pos` makes two passes, so its bound is that of
one pass over twice the subject plus one byte. The same function runs over a generated set of patterns
in the unit test `regexp::tests::matchers_agree_and_stay_linear`, so the checks run on stable too.
The `tls_der`, `tls_x509`, `tls_pem` and `tls_pkcs12` targets feed their input to the readers of the `oosockets` package's TLS layer
through `correxxt::exercise_der`, `exercise_x509`, `exercise_pem` and `exercise_pkcs12`
(`src/correxxt/src/builtin/oosockets/tls/exercise.rs`, `#[doc(hidden)]` like `exercise_regexp`).
Every reader answers an error or nothing for input it does not take, so a panic is the finding.
`tls_der` walks every value of the input and decodes its primitives, `tls_x509` reads it as a
certificate, `tls_pem` as PEM text and as a trust or identity file, and `tls_pkcs12` as a
keystore, an encrypted key, or a trust or identity file, as the input's first byte modulo four selects, with the bytes up to the next NUL as the password, so that one input pays for one bounded read. They run the
same way as `regexp`.
The fixtures in `src/correxxt/tests/oosockets_tls` seed the TLS targets: pass the directory after
the target's own corpus directory and raise `-max_len` to 4096, because the keystores are larger
than 1024 bytes and libFuzzer truncates a longer seed. Seeded as they are, the files reach the
`tls_der`, `tls_x509` and `tls_pem` readers, but `tls_pkcs12` reads the bytes before the first NUL
as the password after a selector byte, so a keystore seed needs a selector byte, `test` and a NUL
in front of it (the empty keystore needs only the selector and the NUL) to get past the MAC check
into the decryption; one copy for each selector reaches each of the four reads:

```sh
seeds=$(mktemp -d)
for f in ../src/correxxt/tests/oosockets_tls/*.p12; do for s in 0 1 2 3; do { printf "\\00$s"'test\0'; cat "$f"; } > "$seeds/$s-$(basename "$f")"; done; done
cargo +nightly fuzz run -s none tls_pkcs12 corpus/tls_pkcs12 "$seeds" -- -max_len=4096 -timeout=10 -rss_limit_mb=2048 -max_total_time=300
```

The `parser`, `parsed_image` and `compiled_image` targets do not execute Rexx programs.
The first passes arbitrary source bytes through the scanner and parser, checking the arena of
any accepted program. The second exercises the checked reader of the parser's internal image:
it reads arbitrary bytes, truncates a valid image, or edits bytes of a valid image built from the
seed program at startup. The text fingerprint otherwise keeps almost every raw input out.
The third exercises `correxxt::compiled::restore`, the reader of the binary and base64 forms
written by `rexxc`. It also reparses the source of any accepted image. It reads arbitrary bytes,
adds the binary or encoded marker, truncates a valid binary image, edits either form of a valid
image, or edits the binary form and regenerates its digest so that malformed lengths can reach
the body reader.
The structured targets use their first byte to select the mode and three-byte commands
(two-byte little-endian offset and an XOR mask) to edit their seeds. They never invoke the
interpreter or load a library named in the source. These checks do not establish execution
safety or conformance. Number parsing, template matching and INTERPRET need separate
targets ([#1165](https://github.com/antiguru/correxxt/issues/1165)).

From the repository root, run the fixed-seed smoke on stable with
`cargo test --locked --manifest-path fuzz/Cargo.toml --lib`. Under the memory cap, longer
coverage-guided searches run from `fuzz/`:

```sh
mkdir -p corpus/parser
cargo +nightly fuzz run -s none parser corpus/parser seeds/parser -- -max_len=4096 -timeout=10 -rss_limit_mb=2048 -max_total_time=300
cargo +nightly fuzz run -s none parsed_image -- -max_len=4096 -timeout=10 -rss_limit_mb=2048 -max_total_time=300
cargo +nightly fuzz run -s none compiled_image -- -max_len=4096 -timeout=10 -rss_limit_mb=2048 -max_total_time=300
```

The `Fuzz program readers` workflow runs these three targets for 30 seconds each when
started by hand, in one job, rather than adding a nightly toolchain build to every PR.
Its uploaded artifacts include any failing input that libFuzzer saved.

A crash or hang a target finds is filed as a defect, with its input from `fuzz/artifacts/`.

## The specification checker

`tests/spec.rs` loads every page under `spec/src` through `correxxt-spec` and checks that each rule
(`r[id]`) has an example under it or a test citing it, that every citation names a rule, that
every example's `rexx` block prints exactly its `output` block with the stated exit code on
correxxt, that the Deviations a page lists match its rules and the Deviation register, and that
each `Deviation N` in a page's prose names an entry of the register, active outside the Deviations
chapter. The book links each such mention to its entry, so a mention is not linked by hand; one
inside a rule link names the Deviation that rule states. A test cites a rule with `spec:` and the
rule ID inside a comment in a tracked `.rs` or `.rex` file. With
`REXX_SPEC_ORACLE=1` the examples also run on ooRexx, except those under a Deviation rule.

## Environment switches

Unset, the gate switches below report and exit 0; set to `1`, a mismatch fails the run.

| variable | effect |
|---|---|
| `REXX_CORPUS_GATE` | the corpus differential and other oracle comparisons fail on a mismatch |
| `REXX_SUITE_GATE` | runs the ooTest suite gate |
| `REXX_SUITE_GROUPS` | restricts the suite to these comma-separated `dir/group` names |
| `REXX_SUITE_CRATE_FLOOR` | the least time bound, in seconds, for an correxxt group run |
| `REXX_ASSERTIONS_GATE`, `REXX_BIF_GATE`, `REXX_KEYWORD_GATE` | the extracted-assertion tables fail on a mismatch |
| `REXX_SPEC_ORACLE` | runs the specification's examples on ooRexx too |
| `REXX_SIM_SEEDS`, `REXX_SIM_POLICY`, `REXX_SIM_ONLY`, `REXX_SIM_JOBS`, `REXX_SIM_REPORT` | the simulation gate's seed count, policy, single replayed run, parallelism and report path |
| `REXX_SIM_ORACLE_REFRESH`, `REXX_SIM_CALIBRATION` | grow the committed ooRexx outcome sets; write the calibration rows |
| `REXX_WHOLE_GROUPS_ONLY` | runs only the named group files |
| `REXX_METHOD_BODIES_REFRESH`, `REXX_REFUSAL_SITES_REFRESH` | regenerate those committed tables |
| `REXX_HEADERS_REFRESH` | writes the generated sections of the C headers in `include/` from the Rust definitions |
| `REXX_TEST_THREAD_SANITIZER` | adapts tests to a ThreadSanitizer build |
| `REXX_SWITCH_MODE` | read by `rexx`: the switch mode, including `sim:...`; empty is the same as unset |
| `REXX_HEAP_LIMIT` | decimal digits, optionally followed by `K`, `M` or `G`, bounding the memory a run's objects may hold (`r[env.invocation.heap-limit]`); empty is the same as unset, which leaves it unbounded. `rexx` refuses any other value, and an embedded run warns of it on standard error and runs unbounded. The in-process corpus runs set their own bound through the invocation |
| `REXX_HASH_SEED` | decimal digits, with no sign, naming a number below 2**64, which fix the seed of the keyed string hash; otherwise the seed is drawn for each run, or in the simulation mode from the simulation seed. Empty is the same as unset. `rexx` refuses any other value, and an embedded run warns of it on standard error and draws the seed |
| `REXX_API_DIR`, `XDG_RUNTIME_DIR` | set by `.cargo/config.toml` so tests reach private API services, correxxt's and ooRexx's, never the user's |
| `REXX_UPSTREAM`, `REXX_ORACLE_ROOT` | set by `.cargo/config.toml`: the ooRexx source tree and its build |
