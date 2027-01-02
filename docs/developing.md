# Developing correxxt

Start with a program that shows the behaviour you want to change.
The [language specification](../spec/src/introduction.md) defines what the program should do.
A run on the pinned ooRexx gives you [evidence about that rule](#what-correct-means).
Read the [clean-room rule](#clean-room-rule) before investigating and the
[design decisions](design/decisions.md) before proposing a change to one of them.

## Trace a difference to a test

Suppose the [two-file greeting](running.md#a-program-in-two-files) calls the wrong routine.
Put a copy of `greet.rex` beside `main.rex` and another in the working directory.
Give each copy a different greeting so the output identifies the file that ran.
The [search rule](../spec/src/environment/search.md#the-places) says the file beside the
caller wins over one in the working directory. The
[package tests](../src/correxxt/tests/package_requires.rs) exercise that choice by putting
a different file in each directory and checking which answer both interpreters give.

After [setting up ooRexx](#add-oorexx), run the test under the [memory cap](#memory-cap).
The command below selects the test by name. Check that the runner reports one test.
If the case you found needs a new test, run it before and after the fix and verify that it
fails for the reason you expected on the old code.

```sh
cargo nextest run -p correxxt --test package_requires --profile ci \
  -E 'test(the_earliest_route_wins_when_every_one_of_them_holds_a_copy)'
```

## Choose the checks

| Task | Start here |
| --- | --- |
| Make a first change without an ooRexx build | [Regular tests](#run-the-regular-tests) and [code conventions](#code-conventions) |
| Reproduce a report | [Compare the two interpreters](#compare-the-two) and [choose a test](design/testing.md) |
| Locate the implementation | [Follow a program through the interpreter](design/architecture.md) or [look up a crate](design/architecture.md#crates) |
| Check an optimisation | [Measure the change](design/performance.md) |
| Edit this book | [Build and check the documentation](#check-the-documentation) |
| Prepare a pull request | [Required checks](#for-every-pull-request), [additional checks](#what-else-to-run-for-your-change) and [CI jobs](ci.md) |
| Maintain the distribution | [Generated files](generated-files.md), [upstream revisions](updating-oorexx.md) and [releases](releasing.md) |

## Setup

correxxt builds from the files in this repository alone, and its tests need more. Some also read
ooRexx's test suite and its language reference, two checkouts that a script fetches. Others run
ooRexx or read its source, so they need ooRexx itself. Start with the regular tests, and add
ooRexx when you compare the two interpreters.

### Run the regular tests

The regular tests are those of the `standalone` profile. They run under
[nextest](https://nexte.st), which you install as a prebuilt binary or with
`cargo install cargo-nextest --locked`. They also need `git`, `cc`, `c++` and `g++` on `PATH`, and
they call `cc` by name even when a Cargo build uses `CC`. A few need more of the machine, which
[What some tests need](#what-some-tests-need) lists.

1. Fetch the pinned ooTest and language reference into `ootest/` and `oodocs/rexxref/`. This neither
   builds ooRexx nor initializes the submodule.

   ```sh
   scripts/setup-third-party.sh --standalone
   ```

2. Check the checkouts, their revisions and the tools. With `-- COMMAND` at the end, the script
   runs the command only when its checks pass.

   ```sh
   python3 scripts/test_preflight.py --standalone
   ```

3. Run the tests under the [memory cap](#memory-cap). On macOS, put
   `scripts/rss-cap.sh 8388608` in place of the `systemd-run` prefix.

   ```sh
   systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 cargo nextest run --workspace --profile standalone
   systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 cargo test --workspace --doc
   ```

### Add ooRexx

The pinned ooRexx serves as the *oracle*: the tests compare correxxt's behaviour with it. Only the
[upstream tier](design/testing.md#test-tiers) of the tests and the comparisons need it. Building it
takes CMake, and the comparison of the C headers takes `clang` and `clang++`. Two commands set it up
and check it:

```sh
scripts/setup-third-party.sh
python3 scripts/test_preflight.py
```

The setup script checks out the `third_party/ooRexx` submodule, builds it as `third_party/oracle`
(CMake `Release`) and links `build` to that. It also checks out ooTest and the documentation at a
fixed revision, from ooRexx's GitHub mirrors. When the pins have moved, run setup again: it moves
these two checkouts to the new revisions. It leaves a linked one alone, and stops at one with local
changes. The preflight checks the tools, the checkouts and the oracle libraries in `build/lib/`.
After that, the `ci` profile runs [every test](#run-all-tests).

## Running ooRexx and correxxt

The `rexx` command loads its companion interpreter library at run time, so build them together from
the repository root:

```sh
cargo build --locked -p correxxt -p correxxt-capi -p correxxt-capi-rxapi --lib --bin rexx
```

Keep the executable and the libraries in the same directory, or in the sibling `bin/` and `lib/`
directories of a Unix installation.

### Memory cap

Run both interpreters, and the tests, only under a memory cap; a runaway program takes the machine
with it. On Linux, `systemd-run` sets the cap. On macOS, `scripts/rss-cap.sh` stands in for it:

```sh
systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 COMMAND
scripts/rss-cap.sh 8388608 COMMAND
```

`ulimit -v` also works on Linux, but it caps address space, not memory used. correxxt reserves a
192 MiB interpreter stack before running anything, and 64 MiB for each thread of its pool.
Under the same `ulimit -v` it therefore has that much less to allocate than ooRexx. correxxt's own
bound, `REXX_HEAP_LIMIT`, does not replace the cap either: it bounds what a program's objects hold,
not the process.

macOS needs the script because it has no `systemd-run` and refuses a `ulimit -v` below what a
process has already reserved. Twice a second, the script sums the resident sets of the command and
every process below it. It kills them all once the sum passes the bound, and exits 137. It is a
watchdog, not a limit: a process that allocates faster than it polls can pass the bound by up to
half a second's allocation. The `standalone` profile stays within 8 GiB under it with
`--test-threads 4`.

### Compare the two

A comparison runs the same program on both interpreters and compares what each prints. ooRexx is
`LD_LIBRARY_PATH=third_party/oracle/lib third_party/oracle/bin/rexx`, and correxxt is
`target/release/rexx` after a build with `--release`. The two runs must share nothing that either
can change:

* Start in a fresh empty directory and use absolute paths. The current directory is on the external
  routine search path, and a stray `.rex` there runs instead of a name you mistyped.
* Give each ooRexx run its own `XDG_RUNTIME_DIR`, so its `rxapi` daemon is private, and each
  correxxt run its own `REXX_API_DIR`.
* Capture stdout, stderr and the exit status separately, never `2>&1`.

One matching run does not show agreement for a program with more than one activity, because ooRexx
can give it different results from run to run. correxxt's simulation mode makes a schedule
reproducible from its seed. Its gate compares against the set of outcomes recorded from ooRexx, as
[Simulation](design/testing.md#simulation) describes. Four more traps concern the program itself:

* Do not run a program in `corpus/oracle-crashes.txt` on ooRexx.
* Never `.Package~new` a file in the repository: it runs that file's prolog. The one exception is
  the procedure for the [recorded source lines](generated-files.md#recorded-source-lines).
* Do not set `NUMERIC DIGITS` above 1000, and check that a controlled `DO` ends at the precision it
  sets: a step that rounds away at that `DIGITS` loops forever.
* A symbol `x` or `b` right before a quoted string makes a hex or binary literal: `say '['x']'` is
  error 15.3. Use other names.

## Checks

Every pull request passes the four commands below, and some changes need more. Run them all from the
repository root, under the [memory cap](#memory-cap). CI runs more checks than these, and it
compiles most of its tests from the [nightly build](#the-nightly-build). [CI](ci.md) says what runs
and when.

### For every pull request

```sh
cargo fmt --all -- --check --config error_on_line_overflow=true
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --profile standalone
cargo test --workspace --doc
```

The last command runs the doc tests, which nextest does not run. CI sets
`RUSTFLAGS="-D warnings"` and `RUSTDOCFLAGS="-D warnings"`, so a warning fails a job there. Set both
to see a job's build as CI does.

### Run one test or a few

The first command runs one test file, and the second the tests whose name holds `NAME`:

```sh
cargo nextest run -p correxxt --test NAME
cargo nextest run -p correxxt -E 'test(NAME)'
```

`cargo nextest list` shows what a filter matches. `cargo test NAME` exits 0 when nothing matches, so
check the count of tests that ran.

### Run all tests

| Command | Runs | Needs |
|---|---|---|
| `cargo nextest run --workspace --profile standalone` | the regular tier: every test that needs nothing of `third_party/` | [the regular setup](#run-the-regular-tests) |
| `cargo nextest run --workspace --profile ci` | every test | [ooRexx](#add-oorexx) |
| `cargo test --workspace --no-fail-fast` | every test, one binary after another, and the doc tests | [ooRexx](#add-oorexx) |

The project supports the last command beside nextest. It has no filter, so without the submodule it
also runs the upstream tier, which fails there.

### Gate mode

In gate mode, a difference from ooRexx fails the tests that compare with it. It needs
[ooRexx](#add-oorexx). Run it in a debug build, because a release build compiles out `debug_assert`,
which carries some of the interpreter's invariants. Run it with `cargo test`, not nextest, because
the group runner's quiet-machine and row bounds hold within one process. The label `gate` makes CI
run it on a pull request.

```sh
REXX_CORPUS_GATE=1 cargo test --workspace --no-fail-fast
```

### What else to run for your change

| You changed | Also do this |
|---|---|
| `spec/` | [run the specification's examples on ooRexx](#the-specifications-examples) |
| an experimental feature or ooSockets | [test the nightly build](#the-nightly-build) |
| code that depends on the pointer width | [test on 32-bit x86](#32-bit-x86) |
| code that names an operating system or a `cfg` for one | [build the WebAssembly module](#webassembly) |
| code under a macOS `cfg` | add the label `macos` to the pull request ([CI](ci.md#macos)) |
| `baton.rs`, `island.rs`, `sync.rs` or `timer.rs` in `src/correxxt/src/` | [run the thread models](#threads) |
| a program in `corpus/lang/` | [record its source lines again](generated-files.md#recorded-source-lines) |
| a definition in `correxxt-api`, an error code, or a class's methods | [update the generated files](generated-files.md) |
| a dependency | run `cargo deny check licenses` and `cargo deny --features correxxt/jit check licenses` ([CI](ci.md#licences)) |
| a published crate's manifest or files | [check its package](releasing.md#crates) |

### The specification's examples

Each example in the specification is a program with its expected output, and a test runs them all.
With `REXX_SPEC_ORACLE=1` it runs them on [ooRexx](#add-oorexx) too:

```sh
REXX_SPEC_ORACLE=1 cargo test -p correxxt --test spec
```

`REXX_SPEC_ONLY=native/` runs only the examples of the pages under that path of `spec/src`, and a
path with the `.md` suffix (`REXX_SPEC_ONLY=rexxutil/syseventsem.md`) those of one page. The other
checks still cover every page. `REXX_SPEC_REXX=PATH` runs the examples with the `rexx` at that path,
such as an unpacked release archive's, in place of the test's own interpreter. The native chapter's
examples load fixture libraries, which `scripts/build-spec-fixture.sh` compiles from `spec/fixture/`
against `include/`, so no example is skipped.

### The nightly build

The Cargo feature `nightly` builds correxxt's nightly channel. That build accepts
`::OPTIONS EXPERIMENTAL`, so it runs the experimental features and the examples of
`spec/src/experimental/`. It also ships the ooSockets package. It does not need a nightly Rust
toolchain. The feature is named `correxxt/nightly` when you build the whole workspace:

```sh
cargo nextest run -p correxxt --features nightly
cargo nextest run --workspace --profile standalone --features correxxt/nightly
```

Without the feature you get the stable build, which refuses the option and skips those examples. The
ooSockets tests then pass without running, and the specification's ooSockets examples are not run.
Tests branch on `correxxt::NIGHTLY` at run time, so they pass on both builds.

### 32-bit x86

You can run the regular tests 32-bit on x86-64 Linux. Install the 32-bit C and C++ libraries and
zlib (`gcc-multilib`, `g++-multilib`, `zlib1g:i386`) first. The wrappers in `ci/m32` then make what
the build and the tests compile 32-bit:

```sh
rustup toolchain install stable-i686-unknown-linux-gnu --force-non-host
RUSTUP_TOOLCHAIN=stable-i686-unknown-linux-gnu PATH=$PWD/ci/m32:$PATH cargo nextest run --workspace --profile standalone
```

To check only the 32-bit `cfg` arms, a 64-bit toolchain is enough:

```sh
cargo clippy --workspace --all-targets --target i686-unknown-linux-gnu -- -D warnings
```

### WebAssembly

The interpreter also builds as a [WebAssembly module](design/architecture.md#webassembly). It has no
Unix and no Windows underneath, so a `cfg(unix)` item without its counterpart breaks that build. Add
the target once, then lint, build and check the module:

```sh
rustup target add wasm32-wasip1
cargo clippy -p correxxt-browser --target wasm32-wasip1 -- -D warnings
cargo build --profile wasm -p correxxt-browser --target wasm32-wasip1
node scripts/check-wasm-module.mjs target/wasm32-wasip1/wasm/correxxt-browser.wasm
```

### Threads

Three tools check how correxxt uses threads. The `loom` models
in `src/correxxt/tests/loom.rs` cover the baton, the inbox and the timer. They compile `baton.rs`,
`sync.rs` and `timer.rs` on their own, with stand-ins in the test for what else of the crate those
files name. A new reference from those files to another module therefore breaks that build. When you
change the baton's protocol, add a model of the change there.

```sh
RUSTFLAGS="--cfg loom" cargo test --release -p correxxt --test loom
```

Miri runs the baton's unit tests, and the model of two threads that take turns with the interpreter.
The first command checks them under Stacked Borrows, and the second under Tree Borrows. Both need
the nightly toolchain with the `miri` and `rust-src` components.

```sh
cargo +nightly miri test -p correxxt --lib -- baton::tests island::tests
MIRIFLAGS=-Zmiri-tree-borrows cargo +nightly miri test -p correxxt --lib -- baton::tests island::tests
```

ThreadSanitizer runs take `TSAN_OPTIONS=suppressions=ci/tsan.supp`. That hides the dynamic linker's
`dl_close` race, which two interpreters in one process show.

### Mutation runs and fuzzing

Mutation runs build with `--profile mutation`, so a mutant never overwrites the release binary. Fuzz
targets live in `fuzz/`, and `scripts/fuzz.sh` runs them on a nightly toolchain;
[Fuzzing](design/testing.md#fuzzing) says how.

### What some tests need

These tests fail where the machine lacks what they need; they do not skip.

| Tests | Need |
|---|---|
| some Linux tests | `/usr/bin/time` and a user other than root |
| ooSockets datagram tests, in the [nightly build](#the-nightly-build) only | `localhost` resolving to both `::1` and `127.0.0.1`. On Linux also `127.0.0.2` as a local address, and IPv4 multicast on the loopback interface `lo`, as on a stock Linux system |
| `tests/udp_send_timeout.rs` (Linux), in the nightly build only | `unshare`, `ip`, and a system that lets an unprivileged user make a network namespace |
| `tests/refused_position.rs` (Linux) | the target directory on a file system that refuses a position at 16 TiB, such as ext4, not XFS, btrfs or tmpfs |
| tests that bind a socket (macOS) | a short path to the checkout and the target directory |

Ubuntu refuses the network namespace while `kernel.apparmor_restrict_unprivileged_userns` is 1.
`scripts/allow-network-namespaces.sh` sets it to 0, as the CI jobs that run the test do.

macOS limits a socket path to 104 bytes, and tests bind sockets under the target directory. In a
deep worktree, set `CARGO_TARGET_DIR` to a shorter path. That does not move the API service: the
`REXX_API_DIR` that `.cargo/config.toml` sets lies under the checkout's own `target`. In a checkout
too deep for that path there is no API service, and `tests_reach_only_private_services` in
`tests/rxapi.rs` fails naming the path. Move the checkout to a shorter path then.

### Rules for new tests

A new test must run somewhere, and it must fail where it cannot run. These rules keep a missing
tree, a host's limits or a pointer width from hiding a failure:

* A test that needs `third_party/` fails loudly when the tree is absent and does not skip itself.
  Add it to the `default-filter` of the `standalone` profile in `.config/nextest.toml`, and give its
  tier, the path it needs and the reason in the comments above the profile.
* A test that compares with ooRexx only in gate mode stays in the `standalone` profile. When
  `REXX_CORPUS_GATE` is unset it prints `*** SKIPPED` and returns, as those of `input_oracle.rs`,
  `oracle_deadline.rs` and `parse_version_oracle.rs` do.
* A test that cannot run on a CI host fails naming the reason, as `tests/udp_send_timeout.rs` does,
  or is marked ignored with the reason. A test that skips where its host lacks something adds no
  coverage there.
* An ignored test runs only where somebody asks for it, so its reason says who does, or why nothing
  has to. `src/core/tests/ignored_tests.rs` lists how the reasons start and fails for any other. A
  new kind takes a line there.
* A test that needs root goes into a module named `needs_root` of the package `correxxt`, is marked
  ignored and asserts that it has root. CI runs those modules with `sudo`
  ([CI](ci.md#tests-that-need-root)).
* A size pin (`assert!(size_of::<T>() == N)`) holds for 64-bit targets only, under
  `#[cfg(target_pointer_width = "64")]`.
* A test whose outcome depends on how many bytes objects take, such as one that crosses
  `REXX_HEAP_LIMIT`, must hold at both pointer widths. Grow the heap step by step until it crosses,
  rather than sizing one request to cross.
* A table of inputs and expected outputs is a datadriven file, not cases written out in Rust: a new
  case is a few lines of data, and a rewrite switch re-records the expectations.

## Check the documentation

The site publishes this guide and the specification as two mdBook books.
Add each new page to `docs/SUMMARY.md` once and use relative links to
repository files. The preprocessor sends links to the specification to the matching version
of that book and other repository links to GitHub. For the API references, tutorial and
playground, use the site's unversioned URLs in Markdown so they work on GitHub.
For the tutorial's interpreter, WASI helper and notices, use URLs under `tutorial/main/`.
The published guide turns them into relative links to the same version as the guide.

Install mdBook 0.4.40 and run these commands from the repository root under the
[memory cap](#memory-cap).

```sh
cargo test --locked -p correxxt-spec --test docs
cargo test --locked -p correxxt --test sdk_example
cargo test --locked -p correxxt-doctests --doc
cargo test --locked -p correxxt --test classic_api the_guides_cpp_host
cargo build --locked -p correxxt-spec --bin mdbook-rexx-spec --bin mdbook-repo-docs
export PATH="$PWD/target/debug:$PATH"
mdbook build spec -d "$PWD/target/site/spec/main"
mdbook build docs -d "$PWD/target/site/docs/main"
```

Open `target/site/docs/main/index.html` and follow the links you changed.
The first test checks the chapter list, files and headings. The second checks the
[C host](embedding.md#the-sdk-example) against the files the release workflow builds.
The C++ host test compiles the guide's host against the libraries from the
[workspace build](#run-the-regular-tests) and checks its output.

The unpublished `correxxt-doctests` crate tests Rust examples in the README and every
chapter under `docs/` against the public host API. It generates one private module per
page, with a name derived from the page path for diagnostics. New chapters are included
automatically. Mark illustrative, incomplete Rust snippets with `rust,ignore`, and
label non-Rust fences with their language (or `text`). The workspace doc-test job in CI
also runs these tests.

For a runnable Rexx example, use **Copy link** in the
[playground](https://antiguru.github.io/correxxt/playground/). Add its expected output
in page order to the guide examples in [the Chrome test](../tutorial/test-page.mjs).
After [building the tutorial](design/tutorial.md#building-testing-and-publishing), run
`node tutorial/test-page.mjs` to check the links and the HTML command host.
[Build the JavaScript package](embedding.md#javascript) and run `node js/test.mjs target/npm`
for the Node examples and `JS_PACKAGE=target/npm node tutorial/test-page.mjs` for the form.
On Linux, `scripts/check-rust-package.sh --correxxt-only` builds and runs the
[native counter example](embedding.md#export-methods-for-a-rexx-class).

## What correct means

The specification is normative; ooRexx is evidence. A program's stdout, stderr and exit status match
ooRexx's byte for byte, with two exceptions. A Deviation in `spec/src/deviations.md` may say
otherwise, or the specification may leave the difference unspecified. For an error, only the code
and the subcode are specified, not the message text or the items of `ADDITIONAL`.
[Testing](design/testing.md#what-correct-means) describes how the tests apply this.

## Clean-room rule

`third_party/` holds ooRexx's source, its build and the program corpus. `ootest/` holds ooRexx's
tests, and `oodocs/` its documentation. These trees are read-only and under their own licences:
never modify them.

**Clean room:** the API service, `rxqueue`, `rxsubcom`, `librexxapi` and the extension libraries are
written from behaviour descriptions, public headers (`api/`), `oodocs`, ooTest and running ooRexx,
never from reading ooRexx's `rexxapi/`, `utilities/` or `extensions/` sources, and ooRexx is never
traced or disassembled.

To our knowledge, nothing in correxxt is copied or translated from ooRexx's source or documentation
text, apart from the REXXCPS benchmark in `bench/rexxcps/`. New code is written from the
specification in `spec/`, which says what a program sees.

### Error message texts

Error message texts are correxxt's own data, written to the rules in
`src/inventory/messages/STYLE.md`. A text is written fresh unless it is ANSI's text for the code,
one of the canonical phrases with only names filled in, or the plain statement anyone given only the
meaning of the code would write nearly word for word: a subject, then `must`, `must not`, `is` or
`expected`, then an object, with no adverb, no parenthetical remark, no second clause and no turn of
phrase peculiar to ooRexx.

### No text under ooRexx's licence

No other text under ooRexx's licence enters the repository, recorded runs included
(`scripts/check-licence-text.sh` lists the files that may name it): a recorded oracle run keeps the
code of an error line, not the text after it.

### The one-time comparison of texts

No tool in the repository compares texts with ooRexx's. The check was run once, by hand, with a
throwaway script, and the method is recorded here for whoever repeats it.

The script read ooRexx's message catalogue (each text, explanation and user action, with the inserts
as `&k`) and the comments of the pinned `api/` headers, normalised whitespace, case, quote glyphs
and comment markers so that hard-wrapped prose rejoins, and searched every tracked file outside
`third_party/`, `ootest/` and `oodocs/`, fixtures and recorded runs included. A catalogue text was
found by each literal piece of 12 or more characters and by its whole template with the inserts as
wildcards; a header comment was found by sentence. Catalogue texts identical to our own were
skipped, and every hit outside the message files was read by hand, because short pieces match
generic phrases.

The limit: a text with no literal piece of 12 characters cannot be found, and neither can a text
that was reworded, or quoted in fragments shorter than that. The scan did not read oodocs prose, so
sentences quoted from the documentation were found by reading. To repeat it, write the script again
against the catalogue of the pinned revision.

## Code conventions

<a id="unsafe-code"></a>

### D-U1. Unsafe code

The workspace denies `unsafe` code by default.
Each exception requires the project owner's approval and must stay inside the module
that received it. The [workspace test](../src/core/tests/unsafe_sites.rs) checks both the
modules that opt in and the files that use `unsafe`. For example, the [native loader](../src/api/src/load.rs)
uses `libloading` and keeps the checks for opening a library and calling its entry points
at that boundary.

A new site must meet all four conditions.

* The unsafety sits in one module behind a safe interface.
* Its invariant is stated there and checkable from that module alone.
* A safe alternative was measured.
* A test fails if the invariant breaks.

### Numeric conversions

The workspace also denies `as` (`as_conversions = "deny"`), because a numeric conversion must say
what it keeps. Use `From` or `TryFrom` where `std` has them, and otherwise a trait of
`correxxt-cast`:

| Trait | Result |
|---|---|
| `CastFrom` | the exact value |
| `CastLossy` | a float |
| `CastTruncate` | the low bits |
| `TryCastFrom` | an integer from a float, rounded toward zero, or `None` out of range |

That crate writes its conversions with `as`. Elsewhere `as` turns only a function into an address or
a raw pointer, which nothing else does, under a local
`#[expect(clippy::as_conversions, reason = ...)]`. A `CastFrom` pair involving `usize` or `isize`
exists only on the pointer widths where it is exact. Code that needs `u64` to `usize` therefore does
not build for a 32-bit target until it says what a value that does not fit does.

### Statics and threads

A host may fork while its other threads run programs, and the child has only the thread that forked.
So a lock or a once-made value in a `static` is of a type of `correxxt-forks`, which a fork leaves
usable. `clippy.toml` refuses `Mutex::new`, `RwLock::new`, `OnceLock::new`, `LazyLock::new` and
`Once::new` of `std`'s, the ways to make one in a `static`. A `static` condition variable is `std`'s
`Condvar`: in repeated forks on Linux and on macOS, while threads waited on one, no thread that the
child started missed a wake-up. Everywhere else use `std`'s types, made with `from` or `default`.
Start a thread of the interpreter's with `correxxt_forks::thread`, and one that runs no Rexx with
`crate::threads`, which blocks the halting signals in it from its start. Clippy checks neither.

### Macros, comments and representation

* Macros are only for small mechanical code; prefer an `#[inline(always)]` function.
* Comments state the contract and the properties the code does not show: no history, no task or
  phase references, no counts of a set in prose. A property that matters is asserted in a test.
* Representation is never observable: a fast path or side table that a program can tell apart from a
  full object is a defect.

## Releases

release-plz keeps a release pull request open. Its required checks start only once someone closes
and reopens it, or runs `test.yml` on its branch by hand. [Releasing](releasing.md) has the steps.
