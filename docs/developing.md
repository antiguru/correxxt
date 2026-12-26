# Developing correxxt

Design notes are in `docs/design/`; the language specification is `spec/`. The standing decisions
and the reasons for them are in `docs/design/decisions.md`; read it before proposing to change one.

## Setup

A regular build uses the files in this repository. The `standalone` nextest profile additionally
needs the ooTest and language reference checkouts. From the repository root,
`scripts/setup-third-party.sh --standalone` fetches the pinned revisions into `ootest/` and
`oodocs/rexxref/` without building ooRexx or initializing the submodule.
`python3 scripts/test_preflight.py --standalone` checks those inputs and their revisions, and
looks for `svn`, `cc`, `c++`, and `g++` on `PATH`. The tests call `cc` by name even when a Cargo
build uses `CC`. With `-- COMMAND`, the preflight runs the command only when its checks pass.

The submodule and the oracle are needed only for the upstream tier of the tests and for the oracle
comparisons (`docs/design/testing.md`). `scripts/setup-third-party.sh` checks out the pinned
`third_party/ooRexx` submodule, builds it as `third_party/oracle` (CMake `Release`), and checks out
ooTest and the documentation at a fixed revision. The script links the oracle into `build/`.
`python3 scripts/test_preflight.py` checks the tools and checkouts, plus the oracle
libraries it finds in `build/lib/`. CMake is needed for the setup step, and `clang` and
`clang++` are needed for the separate interface checks below.

Setup reuses existing checkouts at their current revisions, and fetching them needs `svn`. Some
Linux tests also need `/usr/bin/time` and a non-root user. On a fresh clone, the regular tests
run like this, and the upstream tier and the oracle comparisons with the `ci` profile after
`scripts/setup-third-party.sh` (see [Checks](#checks); on macOS, use `scripts/rss-cap.sh 8388608`
in place of the `systemd-run` prefix):

```sh
scripts/setup-third-party.sh --standalone
python3 scripts/test_preflight.py --standalone
systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 cargo nextest run --workspace --profile standalone
systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 cargo test --workspace --doc
```

Install nextest with `cargo install cargo-nextest --locked` or from a prebuilt binary
(<https://nexte.st>). `cargo test --workspace` has no filter, so on a checkout without the
submodule it also runs the upstream tier, which fails there.

Two tables are generated from the pinned sources and checked in: `errors.tsv` and
`builtins.txt`, in the `data/` directory of `correxxt-inventory`. A regular build reads these files, never the pinned sources. After bumping the `third_party/ooRexx` submodule, regenerate them and commit the result:

```sh
REXX_UPSTREAM=$PWD/third_party/ooRexx cargo run -p correxxt-upstream -- write
```

`cargo run -p correxxt-upstream -- check` regenerates in memory and exits non-zero, printing the
differing rows, when a checked-in file differs. The `upstream interface` CI job runs it, so a
bump without regeneration and a hand-edited row both fail.

`errors.tsv` ends with correxxt's own messages, codes the pinned catalogue does not have. Each is
listed in `OWN_MESSAGES` in `src/upstream/src/errors.rs`, has message number 0, and is not found
by `RexxGetErrorMessage` or `SysGetMessage`. A new one is added there and the table regenerated.

The table of the built-in classes, `src/classes/data/builtin-classes.tsv`, is edited by hand. It
holds what ooRexx's classes answer when a program asks them for their methods, and which class's
function a method runs. After a bump of ooRexx, three programs of `corpus/differential.txt` show
where the classes answer differently: `builtin_class_names.rex`, `builtin_class_own_methods.rex` and
`builtin_class_object_methods.rex`. Change the rows until they agree. A new method also needs its
function in the list in `src/correxxt/src/dispatch.rs`. The last line of the first program names all
classes in `.environment`, so a new class shows there. Add it to `builtin` in the three programs too.

A third derived file, `corpus/docs/directive-options.txt`, is derived from `oodocs` and from the
submodule's `parser/DirectiveParser.cpp`: `cargo run -p correxxt-extract --bin rexx-extract-docs`
reads that source, so regenerating it needs the submodule. A regular build and test run do not.

The same job compares `include/` with the pinned `api/` headers. The ABI dump of
`src/api/tests/abi_dump.rs` is compiled against `api/` (`REXX_UPSTREAM` set, tests
`..._upstream_headers_...`), and `src/api/tests/names_diff.rs` (`REXX_UPSTREAM` set) diffs every
declared name both ways. Each header of both trees is read twice, as C++17 and as C11, so what sits
under `#ifndef __cplusplus` is compared too. Macros come from the preprocessor with their expansion
(a changed value or body differs, two spellings of one value do not); types, fields, functions and
C++ methods come from clang's syntax tree, a function with its full signature, storage class,
`inline` and default arguments, a member of an anonymous record with the position of that record.
The list of headers is diffed as well. A difference fails unless `exceptions` in the test lists
it with its reason. Types are compared with typedef names resolved, so a typedef swapped at a use
site is caught by the ABI dump, not by the diff. The test needs `clang` and `clang++`, which the
CI image has.

The text of each error message is in `src/inventory/messages/<major>.tsv`, written
to the style sheet `STYLE.md` beside them. The build requires a text for every row of `errors.tsv`
and only the inserts the row renders, so a regenerated table that gains a message fails to build
until the message has its text.

These trees are read-only and under their own licences: never modify them. **Clean room:** the API
service, `rxqueue`, `rxsubcom`, `librexxapi` and the extension libraries are written from behaviour
descriptions, public headers (`api/`), `oodocs`, ooTest and running ooRexx, never from reading
ooRexx's `rexxapi/`, `utilities/` or `extensions/` sources, and ooRexx is never traced or
disassembled. To our knowledge, nothing in correxxt is copied or translated from ooRexx's source or
documentation text, apart from the REXXCPS benchmark in `bench/rexxcps/`. New code is written from
the specification in `spec/`, which says what a program sees. Error message texts are correxxt's own
data, written to the rules in `src/inventory/messages/STYLE.md`. A text is written fresh unless it
is ANSI's text for the code, one of the canonical phrases with only names filled in, or the plain
statement anyone given only the meaning of the code would write nearly word for word: a subject,
then `must`, `must not`, `is` or `expected`, then an object, with no adverb, no parenthetical
remark, no second clause and no turn of phrase peculiar to ooRexx.

No other text under ooRexx's licence enters the repository, recorded runs included
(`scripts/check-licence-text.sh` lists the files that may name it): a recorded oracle run keeps the
code of an error line, not the text after it. No tool in the repository compares texts with
ooRexx's. The check was run once, by hand, with a throwaway script, and the method is recorded here
for whoever repeats it. The script read ooRexx's message catalogue (each text, explanation and user
action, with the inserts as `&k`) and the comments of the pinned `api/` headers, normalised
whitespace, case, quote glyphs and comment markers so that hard-wrapped prose rejoins, and searched
every tracked file outside `third_party/`, `ootest/` and `oodocs/`, fixtures and recorded runs
included. A catalogue text was found by each literal piece of 12 or more characters and by its whole
template with the inserts as wildcards; a header comment was found by sentence. Catalogue texts
identical to our own were skipped, and every hit outside the message files was read by hand, because
short pieces match generic phrases. The limit: a text with no literal piece of 12 characters cannot
be found, and neither can a text that was reworded, or quoted in fragments shorter than that. The
scan did not read oodocs prose, so sentences quoted from the documentation were found by reading. To
repeat it, write the script again against the catalogue of the pinned revision.

`include/` is not hand-maintained where it is generated. After a change to the Rust definitions
in `correxxt-api` (`layout.rs`, `constants.rs`, `exports.rs`), rewrite the generated sections of
the headers and read the diff:

```sh
REXX_HEADERS_REFRESH=1 cargo test -p correxxt-api --test headers
```

Without the switch the same test fails when a header differs from what the definitions render. The
`build` CI job also compiles `rexx.h` and `oorexxapi.h` with clang as C and as C++ under
`-Wall -Wextra -Werror -Wextern-c-compat`.

## Updating the ooRexx pin

Check open PRs and active worktrees for an existing bump. Use one owning branch.
Record the starting pins. Verify the runtime mirror commit and its SVN revision,
then verify the ooTest and oodocs revisions independently. Explain
why the selected revisions belong together. After updating the pins, follow
[Setup](#setup) to verify the checkouts, regenerate the inventories and documentation
fixtures, and compare the public interface.

The pins live in several places, and a bump moves all of them in one commit.

Regenerate `corpus/suite-groups.txt` from the **remote pinned ooTest revision** (the
canonical paths beneath `test/trunk/ooRexx`, without the `.testGroup` suffix):

```sh
revision=$(cat corpus/suite-revision.txt)
{
    printf '# ootest revision %s\n' "$revision"
    svn list -R -r "$revision" "https://svn.code.sf.net/p/oorexx/code-0/test/trunk/ooRexx" \
        | sed -n 's/\.testGroup$//p' | LC_ALL=C sort
} > corpus/suite-groups.txt
```

Review the census diff and commit it with the pin. The suite gate compares its local
discovery with these paths before applying any group selection. Both the Rust
whole-group reconciliation and the conformance summary require the complete set
of judged paths before accepting a record marked as a full run. Do not generate
the inventory from the checkout whose completeness is being checked.

Commit the new `third_party/ooRexx` gitlink before running
`scripts/setup-third-party.sh`, because its `git submodule update` resets an
uncommitted gitlink. Build the oracle in the bump's own worktree, and link that
`third_party/oracle`, `ootest` and `oodocs` into every follow-up worktree. The
oracle build starts an `rxapi` daemon in the shared runtime directory, so stop it
by PID once the build ends. After the bump merges, run setup again in each
checkout that kept the old pins.

* `scripts/setup-third-party.sh`: `OOTEST_REVISION` and `OODOCS_REVISION`.
* `corpus/suite-revision.txt`, and the `OOTEST_REVISION` constant in
  `src/correxxt/tests/bif_assertions.rs`, `keyword_assertions.rs`,
  `src/extract/tests/extract_bif.rs` and `extract_keyword.rs`.
* The remote group inventory and revision stamp in `corpus/suite-groups.txt`.
* The `# ootest revision N` stamp of `corpus/suite-licences.txt`,
  `corpus/suite-not-run.txt`, `corpus/keyword-groups.txt`,
  `corpus/bif-exempt.txt` and `corpus/keyword-exempt.txt`.

The regenerated sources pull further changes after them. A new error code needs a
text in `src/inventory/messages/<major>.tsv`, a macro in
`include/oorexxerrors.h` and the message count in `src/inventory/tests/errors.rs`;
the concurrency fixtures cannot be derived until the texts exist. Regenerate
`corpus/docs` with
`cargo run -p correxxt-extract --bin rexx-extract-docs -- --oodocs oodocs --interpreter third_party/ooRexx/interpreter --out corpus/docs`,
and update the count tables of `extract_bif.rs` and `extract_keyword.rs`. Build
with `cargo build --workspace` before the tests, so `rexx` has its library and
`rxapi` beside it.

New and changed ooTest groups need rows of their own:

* A new RexxUtil or extension group goes in `corpus/suite-rexxutil-groups.txt`.
* A Windows-only test gets its derived `NotRun` row, and a group that tests a
  feature correxxt does not implement yet gets an `Excluded` row naming the
  issue that tracks the feature.
* An `Unspecified` row names assertion lines by number, so check each one in a
  changed group against the same text at its new line.
* A group in the simulation gate gets its `corpus/sim-gate.tsv` rows, its
  calibration and its grown oracle sets (see [Simulation](design/testing.md#simulation)).
* The `classic_api` group counts follow the oracle's own counts for the group.

When ooTest changes, regenerate the two concurrency fixtures. From the repository
root, run the following commands one at a time under the [memory cap](../AGENTS.md).
The override selects the directory to scan. In this mode the test prints both
sections and returns before checking the committed files. Use `--nocapture` so
the rows appear even when the test passes.

```sh
REXX_CONCURRENCY_ROOT="$PWD/ootest/ooRexx" cargo test -p correxxt --test concurrency_tests the_derived_list_is_the_committed_one -- --exact --nocapture
```

In the output, copy the rows between `derived:` and `excluded:` into
[`derived-list.txt`](../src/correxxt/tests/concurrency_tests/derived-list.txt).
Copy the rows after `excluded:` into
[`exclusions.txt`](../src/correxxt/tests/concurrency_tests/exclusions.txt).
Drop both labels and the test harness output, including the trailing test status
and summary. Review the two diffs. Then run the assertion with the override unset.

```sh
env -u REXX_CONCURRENCY_ROOT cargo test -p correxxt --test concurrency_tests the_derived_list_is_the_committed_one -- --exact
```

Both commands must report one test passed. For changed outcomes, run the same
small program with the correxxt interpreter and the pinned ooRexx oracle under
equivalent conditions. Compare stdout, stderr, exit status, and relevant condition
codes or SIGL separately. Check the affected suite harness too. Preserve the
[standing decisions](design/decisions.md), move matching witnesses into ordinary
oracle-checked coverage, and take unruled differences to the owner with both
results. Keep fixture allowances specific to the measured differences.

Post the owner's rulings on the bump PR as a comment, dated and marked as the owner's, when
they were given elsewhere: the reviewer reads the PR, not the conversation the rulings came
from. A test that skips where its host lacks something adds no coverage there, so check that
each new host-dependent test ran on CI, by its duration or its output in the shard logs. A test
that cannot run on a CI host fails naming the reason, as `tests/udp_send_timeout.rs` does, or
is marked ignored with the reason.

Follow the [testing guide](design/testing.md) for focused checks. On the exact
intended bump PR head, inspect the [Gate workflow](../.github/workflows/gate.yml).
A push cancels the Gate run of the same branch, so collect fixes and push them
together.
Reuse an existing run for that SHA. Verify that **workspace in gate mode** ran
with `REXX_CORPUS_GATE=1` and passed. A green decision job can leave the workspace
job skipped. Report the three pins, tested SHA, run link, pass/fail/ignored
counts, and outstanding differences.

## What correct means

The specification is normative; ooRexx is evidence. A program's stdout, stderr and exit status
match ooRexx's byte for byte unless a Deviation in `spec/src/deviations.md` says otherwise, or the
specification leaves the difference unspecified: for an error, only the code and the subcode are
specified, not the message text or the items of `ADDITIONAL`. See `docs/design/testing.md`.

## Running ooRexx and correxxt

Build the CLI and its companion libraries together from the repository root:

```sh
cargo build --locked -p correxxt -p correxxt-capi -p correxxt-capi-rxapi --lib --bin rexx
```

Keep the executable and libraries in the same directory, or the sibling `bin/` and
`lib/` directories of a Unix installation.

Run both interpreters only under a memory cap; a runaway program takes the machine with it.

```sh
systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 COMMAND
```

`ulimit -v` also works, but it caps address space, not memory used: correxxt reserves a 192 MiB
interpreter stack before running anything, so under the same `ulimit -v` it has 192 MiB less to
allocate than ooRexx, and as much less again for each thread of its pool.

macOS has neither: there is no `systemd-run`, and it refuses a `ulimit -v` below what a process
has already reserved. There, `scripts/rss-cap.sh` stands in for the cap: it runs a command, sums
the resident sets of the command and every process below it twice a second, and kills them all
once the sum passes the bound, exiting 137.

```sh
scripts/rss-cap.sh 8388608 COMMAND
```

It is a watchdog, not a limit: a process that allocates faster than it polls can pass the bound
by up to half a second's allocation before it is killed. Running the `standalone` profile under it
with `--test-threads 4` stays within 8 GiB. correxxt's own bound, `REXX_HEAP_LIMIT`, bounds
what a program's objects hold, not the process, so it does not replace the cap. macOS also
limits a socket path to 104 bytes, and tests bind sockets under the target directory, so from a
deep worktree set `CARGO_TARGET_DIR` to a shorter path. The `REXX_API_DIR` that
`.cargo/config.toml` sets lies under the checkout's own `target`, whatever `CARGO_TARGET_DIR`
says: a checkout deep enough to put its socket path past the limit gets no API service, and
`tests_reach_only_private_services` in `tests/rxapi.rs` fails naming the path; move the
checkout to a shorter path.

The ooSockets tests run on a nightly build only, as the stable build does not ship the package:
add `--features correxxt/nightly` (`--features nightly` with `-p correxxt`) to run them. Without
it they pass without running, the spec's ooSockets examples are not run, and the suite gate
leaves out the `extensions/sockets` groups.

The ooSockets datagram tests need a host where `localhost` resolves to both `::1` and
`127.0.0.1`, and on Linux also where `127.0.0.2` is a local address and IPv4 multicast works on
the loopback interface `lo`, as on a stock Linux system. Without them those tests fail, printing
the addresses or datagrams they got; they do not skip. On Linux, `tests/udp_send_timeout.rs`
also needs `unshare` and `ip`, and a system that lets an unprivileged user make a network
namespace, and fails naming the reason where it cannot. Ubuntu refuses one while
`kernel.apparmor_restrict_unprivileged_userns` is 1: `scripts/allow-network-namespaces.sh` sets
it to 0, as the CI jobs that run the test do.

On Linux, `tests/refused_position.rs` needs the target directory on a file system that refuses a
position at 16 TiB, such as ext4, and fails naming the reason elsewhere, such as on XFS, btrfs or
tmpfs.

* Probe from a fresh empty directory, with absolute paths: the current directory is on the external
  routine search path, and a stray `.rex` there runs instead of a typo'd name.
* Give each ooRexx run its own `XDG_RUNTIME_DIR`, so its `rxapi` daemon is private, and each
  correxxt run its own `REXX_API_DIR`. ooRexx is
  `LD_LIBRARY_PATH=third_party/oracle/lib third_party/oracle/bin/rexx`; correxxt is
  `target/release/rexx`.
* Capture stdout, stderr and the exit status separately, never `2>&1`.
* ooRexx can give a program with more than one activity different results from run to run, so
  one run that matches it does not show agreement. correxxt's simulation mode makes a schedule
  reproducible from its seed; its gate compares against the set of outcomes recorded from ooRexx
  (`docs/design/testing.md`).
* Never `.Package~new` a file in the repository outside the source-line procedure below: it runs
  that file's prolog.
* Do not run a program in `corpus/oracle-crashes.txt` on ooRexx.
* Do not set `NUMERIC DIGITS` above 1000, and check that a controlled `DO` ends at the precision it
  sets: a step that rounds away at that `DIGITS` loops forever.
* A symbol `x` or `b` right before a quoted string makes a hex or binary literal: `say '['x']'` is
  error 15.3. Use other names.

## Checks

From the repository root, under the memory cap:

* `cargo fmt --all -- --check --config error_on_line_overflow=true` and
  `cargo clippy --workspace --all-targets -- -D warnings`.
* Every CI job builds with `RUSTFLAGS=-D warnings` and `RUSTDOCFLAGS=-D warnings`, set at the top
  of each workflow, so a warning fails the job on every toolchain it uses, the declared MSRV's
  included. Set both to see a job's build as CI does.
* `cargo nextest run --workspace --profile standalone` runs the regular tier, the tests that need
  nothing of `third_party/`. The profile's `default-filter` in `.config/nextest.toml` holds the
  upstream tier out, and the comments above the profile give each entry's tier and the path it
  needs. A test that needs `third_party/` fails loudly when the tree is absent and does not skip
  itself; the filter keeps it out of this profile. The tests that compare against the oracle only in
  gate mode, those of `input_oracle.rs`, `oracle_deadline.rs` and `parse_version_oracle.rs`, print
  `*** SKIPPED` and return when `REXX_CORPUS_GATE` is unset, and stay in the profile, as the comment
  above its filter in `.config/nextest.toml` says. A new test that reads the submodule or runs the
  oracle is added to the filter with its tier and reason. The `build` CI job checks every name in
  the filter against the test archive (`scripts/check_standalone_filter.rex`), so a renamed test
  cannot leave the filter unnoticed. The `build`, `shard`, `doctest`, `clippy` and `jit` CI jobs run
  on a checkout with no submodule, no `third_party/` directory and no `build` link, each asserting
  that before it starts, and `build`, `doctest`, `clippy`, `jit` and `msrv-standalone` keep a cargo
  cache of their own that no job with the submodule saved, where `shard` keeps none. So a build
  script or test that reads the tree fails there. The six shards run this profile over the archive
  that `build` made without the submodule; the `upstream-tier` job runs the complement,
  `--ignore-default-filter -E 'not default()'`, on a checkout with the submodule and the oracle
  build. The `msrv-standalone` job builds every target, runs this profile's unit tests (`--lib`) and
  the doc tests on the toolchain `rust-version` declares, on a checkout with no submodule.
* The `i686` CI job builds every target with Rust's i686 Linux toolchain as the host and runs the
  `standalone` profile with it: on a pull request the unit tests and the native API and
  integration binaries its filter names, and on `main` and by hand the whole profile. To run it
  locally on x86-64 Linux, install the 32-bit C and C++ libraries and zlib (`gcc-multilib`,
  `g++-multilib`, `zlib1g:i386`) and the toolchain (`rustup toolchain install
  stable-i686-unknown-linux-gnu --force-non-host`), then, from the repository root, run
  `RUSTUP_TOOLCHAIN=stable-i686-unknown-linux-gnu PATH=$PWD/ci/m32:$PATH cargo nextest run
  --workspace --profile standalone`: the wrappers in `ci/m32` make what the build and the tests
  compile 32-bit. Tests that need a non-root user and `/usr/bin/time` fail without them, as on any
  host. `cargo clippy --workspace --all-targets --target i686-unknown-linux-gnu -- -D warnings`
  checks the 32-bit `cfg` arms from a 64-bit toolchain. A size pin (`assert!(size_of::<T>() == N)`) holds
  for 64-bit targets only, under `#[cfg(target_pointer_width = "64")]`. A test whose outcome
  depends on how many bytes objects take, such as one that crosses `REXX_HEAP_LIMIT`, must hold
  at both pointer widths: grow the heap step by step until it crosses, rather than sizing one
  request to cross.
* `cargo nextest run --workspace --profile ci`, then `cargo test --workspace --doc` (nextest does
  not run doc tests). Install nextest with `cargo install cargo-nextest --locked`. Run the gate
  with `REXX_CORPUS_GATE=1 cargo test --workspace --no-fail-fast` in a debug build, not under
  nextest: the group runner's quiet-machine and row bounds hold within one process. Release
  compiles out `debug_assert`, which carries some of the interpreter's invariants. CI runs the
  gate this way in `.github/workflows/gate.yml`: nightly on main unless the last successful
  nightly tested the same commit, on a change to the pinned ooRexx or
  `scripts/setup-third-party.sh`, on a pull request labelled `gate`, and by hand.
* CI builds, lints and tests on macOS in `.github/workflows/macos-nightly.yml`: nightly on main
  unless the last successful nightly tested the same commit, and by hand. A pull request takes no
  macOS runner unless it changes that workflow or what the release workflow builds from. Label it
  `macos` to run the macOS build and clippy on it, as for a change to code under a macOS `cfg`; a
  failure there shows on the pull request and does not block its merge. To run the tests on a
  branch too, start the workflow on it from the Actions tab.
* `--features nightly` on `cargo nextest run -p correxxt` (or `cargo test`) builds the nightly
  channel, which accepts `::OPTIONS EXPERIMENTAL` and so runs the experimental features and the
  examples of `spec/src/experimental/`. Without it the build is stable, which refuses the option
  and skips those examples. Tests branch on `correxxt::NIGHTLY` at run time, so they pass on both.
* `cargo test --workspace --no-fail-fast` runs the same tests, one binary after another, and
  stays supported. `cargo nextest run -p correxxt --test NAME` or `-E 'test(NAME)'` runs a
  subset; `cargo nextest list` shows what a filter matches.
* `REXX_SPEC_ORACLE=1 cargo test -p correxxt --test spec` after changing `spec/`.
  `REXX_SPEC_REXX=PATH` runs the examples with the `rexx` at that path, such as an unpacked release
  archive's, in place of the test's own interpreter.
  `REXX_SPEC_ONLY=native/` runs only the examples of the pages under that path of `spec/src`,
  and a path with the `.md` suffix (`REXX_SPEC_ONLY=rexxutil/syseventsem.md`) those of one page;
  the other checks still cover every page. The native chapter's examples load fixture libraries
  that `scripts/build-spec-fixture.sh` compiles from `spec/fixture/` against `include/`, so no
  example is skipped.
* ThreadSanitizer runs take `TSAN_OPTIONS=suppressions=ci/tsan.supp`, which hides the dynamic
  linker's `dl_close` race that two interpreters in one process show.
* `RUSTFLAGS="--cfg loom" cargo test --release -p correxxt --test loom` runs the `loom` models of
  the baton, the inbox and the timer (`src/correxxt/tests/loom.rs`), which compile `baton.rs`,
  `sync.rs` and `timer.rs` on their own, with stand-ins in the test for what else of the crate
  they name. A new reference from those files to another module breaks that build. The
  `loom` CI workflow runs them on a pull request that changes one of those files or the models,
  and nightly on `main`. A change to the baton's protocol adds a model of it there.
* `cargo +nightly miri test -p correxxt --lib -- baton::tests island::tests` runs the baton's unit
  tests, and the model of two threads that take turns with the interpreter, under Miri's Stacked
  Borrows, and with `MIRIFLAGS=-Zmiri-tree-borrows` under Tree Borrows. It needs the nightly
  toolchain with the `miri` and `rust-src` components. The `miri` job of the `Loom` CI workflow runs
  both, when the workflow runs the models.
* Mutation runs build with `--profile mutation`, so a mutant never overwrites the release binary.
* Fuzz targets live in `fuzz/` and run on a nightly toolchain; [Fuzzing](design/testing.md#fuzzing)
  says how.
* `cargo test NAME` exits 0 when nothing matches; check the count of tests that ran.
* The `licenses` CI workflow runs `scripts/check-licence-text.sh`, which fails when a tracked file
  names the ooRexx licence; `scripts/check-oorexx-citations.sh`, which fails when a tracked file
  cites an ooRexx source file by name; and `cargo deny check licenses` from the repository root,
  with and without `--features correxxt/jit`, which fails when a dependency's licence is not one
  that `deny.toml` allows. It also writes the third-party notices of each release platform, which
  fails when a dependency's package holds no licence text.

Editing a `corpus/lang/*.rex` program requires regenerating its recorded source lines; the
module comment of `src/parse/tests/sourceline_oracle.rs` has the procedure.

## Code conventions

* `unsafe_code = "deny"`. The granted modules are pinned by
  `src/core/tests/unsafe_sites.rs`. A new site needs the owner's approval and must
  clear the bar: the unsafety sits in one module behind a safe interface, its invariant is stated
  there and checkable from that module alone, a safe alternative was measured, and a test fails if
  the invariant breaks.
* `as_conversions = "deny"`. A numeric conversion is written by what it keeps: `From`/`TryFrom`
  where `std` has them, and otherwise `correxxt-cast`'s `CastFrom` (exact), `CastLossy` (to a
  float), `CastTruncate` (the low bits) or `TryCastFrom` (a float toward zero, `None` out of
  range). That crate writes its conversions with `as`. Elsewhere `as` turns only a function
  into an address or a raw pointer, which nothing else does, under a local
  `#[expect(clippy::as_conversions, reason = ...)]`. A `CastFrom` pair involving `usize` or
  `isize` exists only on the pointer widths where it is exact, so code that needs `u64` to `usize`
  does not build for a 32-bit target until it says what a value that does not fit does.
* Macros only for small mechanical code; prefer an `#[inline(always)]` function.
* Tests that are a table of inputs and expected outputs are datadriven files, not cases written
  out in Rust: a new case is a few lines of data, and a rewrite switch re-records the expectations.
* Comments state the contract and properties the code does not show: no history, no task or phase
  references, no counts of a set in prose. A property that matters is asserted in a test.
* Representation is never observable: a fast path or side table that a program can tell apart
  from a full object is a defect.

## Releases

* `.github/workflows/release-plz.yml` runs release-plz on every push to `main`. It keeps a release
  pull request open with the next version and the changelog, and publishes only when the commit on
  `main` is that pull request merged (`release_always = false` in `release-plz.toml`). The release
  is one `vX.Y.Z` tag and one GitHub release; every crate shares the workspace version.
* release-plz opens the release pull request with `GITHUB_TOKEN`, whose events start no
  workflows, so its required checks do not run by themselves. Before merging, run `test.yml` on
  its branch from the Actions tab, or close and reopen it.
* `.github/workflows/release.yml` builds the release's binaries and attaches them to its GitHub
  release with a `SHA256SUMS` file: an archive for each supported platform (Linux on x86-64 and
  32-bit x86, macOS 15 on Apple silicon, Windows x64), packed by `scripts/stage-release.sh` on
  Linux and macOS, and the Debian runtime, development (`correxxt-dev`) and debug symbols
  packages. The Linux builds run on Ubuntu 24.04, older than CI's 26.04, so that they need glibc
  2.39 at most (the floor the user guide gives); `scripts/check-glibc-floor.sh` fails the build if
  they need more. release-plz's own tag starts no workflow, so `release-plz.yml` calls it once a
  release is made. A tag pushed by a person starts it too, and makes a draft release when the tag
  has none. Immutable releases are on for this repository, so the assets go to a draft:
  release-plz makes its release as one (`git_release_draft`), and the release stays a draft until
  the owner publishes it, once that run's "Attach to the release" job has passed: a published
  release takes no more assets. Run by hand for an existing tag, the workflow replaces that tag's
  assets only while its release is a draft; for a published release it stops before building
  anything. The run that the tag itself starts replaces nothing: it fails at "Attach to the
  release" when the draft has assets already. A pull request that changes the workflow, its
  scripts, the release-plz setup or a manifest that shapes the builds (the workspace's and those
  of `src/correxxt`, `src/capi` and `src/capi-rxapi`) runs them as a dry run, without a tag or a
  release. Its `spec` job runs the specification's examples with the x86-64 archive's `rexx`. Run
  by hand with no tag, the workflow is a dry run of the chosen branch.
* Releases are ordinary builds. Laying them out by a recorded run (profile-guided optimization) is
  opt-in: tick `recorded` when you run `release.yml` by hand for the tag, while its release is a
  draft. `scripts/record-profile.sh` then builds the interpreter with counters and runs the
  programs of `bench/programs` with it, and the build after it inlines and places code by those
  counts. A job that can't record, or whose build doesn't match the recording, fails. Publish the
  release once **that** run's "Attach to the release" job has passed. The run that the tag itself
  starts may end first, and its ordinary builds are then replaced, or last, and it then fails and
  leaves the recorded ones.
  * It wins: most benchmarks take 5 to 25% less time, `rexxcps` 15% (Linux x86-64). Work of a kind
    that no recorded program does can get slower, so add a program for it.
  * It costs: about twice the time for each build job, and the exact rebuild. Two ordinary builds
    of a commit in one directory are the same with `SOURCE_DATE_EPOCH` set. The counts differ a little
    from run to run, so a recorded build comes out the same only with the same recording, which the
    workflow doesn't keep.
  * Locally, run `rustup component add llvm-tools`, then `scripts/record-profile.sh
    target/recorded.profdata -p correxxt -p correxxt-capi` and
    `RUSTFLAGS="-Cprofile-use=$PWD/target/recorded.profdata" cargo build --release --locked -p correxxt
    -p correxxt-capi --lib --bins`, both with the same packages and environment: the script's header
    says why, and how `--check` tells that the build matched. Compare benchmarks on ordinary builds,
    which don't change with what was recorded.
  * A pull request's dry run makes ordinary builds. After a change to `scripts/record-profile.sh` or to
    how the workflow uses it, run the workflow by hand on the branch, with no tag and with `recorded`.
* Before claiming macOS browser-install support, download the final tagged archive and
  `SHA256SUMS` on Apple silicon through a browser, verify the archive, extract it and
  test the [download quickstart](../README.md#linux-and-macos-archives), including the
  documented per-executable approval path if Gatekeeper refuses an unsigned/unnotarized
  executable. Do not remove quarantine marks or disable Gatekeeper. The CI acceptance job
  downloads an Actions artifact, not a quarantined browser download.
* Every archive and the Debian package hold `THIRD-PARTY-NOTICES.txt`, which
  `scripts/third_party_notices.py` writes during the build: the crates `Cargo.lock` resolves for the
  shipped packages on that platform, with the licence, copyright and notice files each crate's
  package holds, and the standard library's copyright file from the toolchain that built it. It is
  never committed, so it cannot fall behind `Cargo.lock`. A release package added to the build
  command also goes in `PACKAGES` there.
* The version in the release pull request is a proposal. release-plz reads only the crates' API
  and the commits under their directories, so a change of behaviour recorded only in `spec/` or the
  user guide needs the version and `CHANGELOG.md` edited by hand.
* Publishing uses crates.io trusted publishing: the workflow holds no registry token. Trusted
  publishing cannot create a crate, so a new publishable crate needs its name published by hand
  first and a trusted publisher entry on crates.io naming this repository and `release-plz.yml`.
* Every crate without `publish = false` must build from its packaged tarball: no file read from
  outside its directory, and a dev-dependency on a crate that depends on it is path-only, without
  a version, so packaging drops it. `cargo publish --workspace --dry-run` checks this without the
  `third_party/` submodule; the `packaged crates build` CI job runs it.
* Each of these crates also holds `LICENSE-MIT`, `LICENSE-APACHE` and a `NOTICE` of its own, since
  its package is published without the files of the root. The two licences are symbolic links to the
  root's, and packaging puts the texts in their place: publish from Linux, as `release-plz.yml` does,
  since a Windows checkout can hold the path of a link in place of the text. Code or data adapted
  from elsewhere is named in the crate's `NOTICE` and in the root's, with the licence text it needs
  under `third-party/` in the crate. The same CI job runs `scripts/crate_licences.py`, which builds
  the packages and fails when one lacks a file, holds a licence that isn't the root's text, or has a
  `NOTICE` that names a path the package doesn't hold.
