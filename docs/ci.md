# CI

CI runs the [checks](developing.md#checks) a contributor runs, and the ones that take too long or
need another platform. This page names the workflows in `.github/workflows/` and what starts each.
Every job builds with `RUSTFLAGS=-D warnings` and `RUSTDOCFLAGS=-D warnings`, set at the top of each
workflow. A warning therefore fails the job on every toolchain it uses, the declared MSRV's
included.

| Workflow | Runs on a pull request | Also runs |
|---|---|---|
| `test.yml` | always | on every push to `main`, by hand |
| `licenses.yml` | always | on every push to `main`, by hand |
| `gate.yml` | with the label `gate`, or when it changes the pinned ooRexx or `scripts/setup-third-party.sh` | nightly, on such a push to `main`, by hand |
| `compare-engines.yml` | when it changes this workflow, its script or its lists | nightly, by hand |
| `macos-nightly.yml` | with the label `macos`, or when it changes this workflow | nightly, by hand |
| `loom.yml` | when it changes a source of the models, the models or this workflow | nightly, by hand |
| `windows-check.yml` | when it changes the sources, the headers, the manifests, the toolchain, the pinned ooRexx or the Windows checks | by hand |
| `coverage.yml` | never | weekly, by hand |
| `parser-nightly.yml` | when it changes the parser, its programs or this workflow | nightly, by hand |
| `oosqlite-nightly.yml` | when it changes this workflow, its script or its lists | nightly, by hand |
| `sparrac-nightly.yml` | when it changes this workflow, the external-program runner, fixtures or pins | nightly, by hand |
| `fuzz-nightly.yml` | when it changes the fuzz targets, their script or this workflow | nightly, by hand |
| `release.yml` | as a dry run, when it changes what shapes a release | see [Releasing](releasing.md#how-the-release-workflow-starts) |
| `release-plz.yml` | never | on every push to `main` |
| `deploy-spec.yml` | never | on every push to `main` and every `v*` tag, by hand |

The nightly runs are on `main`. The gate, macOS and loom workflows skip a night when their last
successful nightly tested the same commit.

A push to a pull request cancels the older runs of `test.yml`, `licenses.yml` and
`windows-check.yml` for that pull request. Runs on `main` and runs started by hand never cancel each
other in these workflows. A cancelled run leaves the required check `cargo test` cancelled on its
own commit, which does not satisfy the branch protection. A stack's pull requests each keep their
own runs.

## The test suite

`test.yml` compiles one archive of the tests, from the [nightly
build](developing.md#the-nightly-build), and splits it by [tier](design/testing.md#test-tiers). The
table lists the main jobs. [Test tiers](design/testing.md#test-tiers) describes the `jit`,
`jit-eager`, `spec-oracle` and `pinning` jobs, and [The BSF4ooRexx
suite](design/testing.md#the-bsf4oorexx-suite) the `bsf4oorexx` job.

| Job | Runs |
|---|---|
| `build` | compiles the test archive, checks the filter of the `standalone` profile, and compiles `rexx.h` and `oorexxapi.h` with clang as C and as C++ under `-Wall -Wextra -Werror -Wextern-c-compat` |
| `shard`, six of them | the `standalone` profile over that archive |
| `upstream-tier` | the complement, `--ignore-default-filter -E 'not default()'`, with the submodule and the oracle build |
| `upstream-interface` | the [generated tables](generated-files.md) and `include/` against the pinned sources |
| `doctest` | the doc tests, and the Rust and C API documentation |
| `clippy` | clippy on every target, and the build with `--cfg sendable_refs`, which fails where [the copy that interpreters start from](design/architecture.md#concurrency) holds an `Rc`; also checks that `fuzz/Cargo.lock` is current |
| `msrv-standalone` | every target's build, the `standalone` profile's unit tests (`--lib`), the native Rust package smoke test and the doc tests, on the toolchain that `rust-version` declares |
| `i686-check` | `cargo check` of every target for 32-bit x86 |
| `i686` | the `standalone` profile with Rust's i686 Linux toolchain as the host: on a pull request the unit tests and the native API and integration binaries its filter names, on `main` and by hand the whole profile; the ordinary suite retains the shipped non-JIT layout; a separate feature-on library test checks the 32-bit JIT fallback |
| `wasm` | the specification's highlighter and [the interpreter's module](developing.md#webassembly), built for WebAssembly, linted and tried in Node, the [JavaScript package](../js/README.md) checked in Node and Chrome, and [the tutorial](design/tutorial.md) |
| `packaging` | `cargo publish --workspace --dry-run` and the [licence files of each package](releasing.md#crates) |

### Jobs without the submodule

A regular build and the regular tests must not read `third_party/`, and CI proves it by leaving the
tree out. `build`, `shard`, `doctest`, `clippy` and `jit` run on a checkout with no submodule, no
`third_party/` directory and no `build` link, and each asserts that before it starts.
`msrv-standalone` and `i686` have no submodule either. A build script or a test that reads the tree
therefore fails there.

A cargo cache saved by a job that had the submodule could hide such a read. `build`, `doctest`,
`clippy`, `jit` and `msrv-standalone` therefore keep caches that no job with the submodule saved,
and `shard` keeps none. The tests that do read the tree are held out by the `default-filter` of the
`standalone` profile in `.config/nextest.toml`. The `build` job checks every name in that filter
against the test archive (`scripts/check_standalone_filter.rex`), so a renamed test cannot leave the
filter unnoticed.

The six Linux shards are planned by estimated test cost, not by count. The archive build uses
the actual selected non-ignored standalone list and the compact historical costs in
`ci/nextest-shard-costs.txt`; unknown tests receive the same small positive default. It checks
each exact mask with nextest itself, then verifies that their effective lists are disjoint and
cover the selected list. The root-only test step is unchanged.

The Test Suite's APT setup action caches downloaded `.deb` files, not installed
packages or indexes. Its key includes the distribution, runner image, architecture,
package request and week; compatible earlier caches can seed a new one. The
installer still updates APT's indexes normally and only reuses archives whose
identity and SHA-256 match those indexes. A cache miss, unavailable cache, or
obsolete package falls back to APT downloading that package.

On Linux, a nextest setup script compiles the attached-thread extension once for the tests that
use it. Each test still copies the extension to its own fixture directory. Plain `cargo test`
compiles it as before; the setup uses the same compiler on `PATH`, including the i686 wrappers.

On pull requests, `scripts/test-i686.sh` selects the Cargo test targets from the same package
and binary names as its nextest execution filter. A future test in the named API packages is
included automatically; a new tested example or benchmark in those packages asks for an explicit
selection decision. Main and manual runs still build and run the full standalone selection.

### Tests that need root

Some tests give a file or a program to one user and run a program as another, which only root can
do. They are in modules named `needs_root` of the package `correxxt` and marked ignored, so a run
that does not ask for them reports them as skipped. Each one fails where it runs without root. The
first `shard` job on Linux and the `standalone` job on macOS ask for those modules and run their
test binaries with `sudo`, and the step fails where it finds no such test. A root test anywhere else
fails `src/core/tests/ignored_tests.rs`, which knows every [reason to ignore a
test](developing.md#rules-for-new-tests). To run the root tests on a machine that you can throw
away, name `sudo` as the runner of your target, here for Linux on x86-64:

```sh
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER='sudo env TMPDIR=/var/tmp' \
    cargo nextest run --workspace --run-ignored only -E 'package(correxxt) & test(/(^|::)needs_root::/)'
```

## The gate

`gate.yml` runs the workspace in [gate mode](developing.md#gate-mode), with `cargo test` in a debug
build. A push cancels the run of the same branch, so collect fixes and push them together. A green
`decide` job does not mean that the gate ran, because the job `workspace in gate mode` may have been
skipped. The same workflow runs
[the ooTest suite gate](design/testing.md#the-ootest-suite-gate). On a pull request that one runs
only for a change to `gate.yml` or to what pins the ooRexx and ooTest trees, whatever the label.

## macOS

`macos-nightly.yml` builds, lints and tests on macOS. A pull request takes no macOS runner unless
it carries the label `macos`, changes that workflow, or changes what the release workflow builds
from. The label runs the build and clippy, as for a change to code under a macOS `cfg`. A failure
there shows on the pull request and does not block its merge. To run the tests on a branch too,
start the workflow on it from the Actions tab.

## Loom and Miri

`loom.yml` runs [the thread models](developing.md#threads). Its `loom` job runs those of the baton,
the inbox and the timer. Its `miri` job runs the ones under Miri, with both borrow models.

## Licences

`licenses.yml` keeps ooRexx's licence and source names out of the repository, and checks the
licences of the dependencies. It has three jobs:

* `scripts/check-licence-text.sh` fails when a tracked file names the ooRexx licence, apart from the
  files that the script lists.
* `scripts/check-oorexx-citations.sh` fails when a tracked file cites an ooRexx source file by name.
  The script lists what it searches and the files it allows.
* `cargo deny check licenses`, with and without the `correxxt/jit` feature, fails when a
  dependency's licence is not one that `deny.toml` allows. The job also writes the third-party
  notices of each release platform, which fails when a dependency's package holds no licence text.
