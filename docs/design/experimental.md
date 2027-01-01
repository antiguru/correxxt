# Experimental language features and nightly-only packages

A package opts into an experimental language feature with `::OPTIONS EXPERIMENTAL name`. Only a
nightly build of correxxt accepts the option; the stable build, which is what releases and the
`.deb` ship, refuses it. The model is Rust's `#![feature]` on the nightly channel and Python's
`from __future__`: a feature can be shipped in pieces and changed between versions, and a program
that does not opt in is never affected by it.

The nightly channel also carries packages that only a nightly build ships, with their native
libraries ([Nightly-only packages](#nightly-only-packages)). The rules below for the channel, the
one gate and the tests hold for them as for the features.

The first user is UTF-8 support. Its design has no oracle to be compared against, and its shape is
expected to change as it is used, which a stable language cannot allow. The first feature is the
codepoint literal `"1F3B7"U` (below), which proves the mechanism end to end. The character
semantics (counting units on the BIFs, a per-package counting mode, how methods such as `s~length`
take part) get their own design.

## Goals

* A program without `::OPTIONS EXPERIMENTAL` means the same on both builds, and on both means
  what it means today.
* A program that uses an experimental feature fails at read time on the stable build exactly as
  it does on ooRexx, with 25.924 (checked against the oracle: `::options feature unicode` is
  25.924 and the body does not run). It never runs with a different meaning anywhere.
* CI builds no binary it does not build today.

## Non-goals

* JIT. It is not a language feature: a program cannot observe it, since compiled code must answer
  byte for byte what interpreted code answers. It stays its own Cargo feature, and `nightly` does
  not turn it on.
* Stability promises for experimental features. A feature may change or be removed between any
  two versions.
* A way to enable experimental features on a stable build, by environment variable, command-line
  flag, the C API or the Rust API. Rust's `RUSTC_BOOTSTRAP` has no counterpart.

## Anti-goals

* An experimental feature that changes the meaning of a package that did not opt in, through a
  package it requires, a routine it calls or code it `INTERPRET`s from a string it did not write.
* The stable and nightly builds drifting apart in code that CI only tests on one of them.

## Approaches considered

**How the stable build refuses.** A runtime flag on one binary was rejected: a stable build that
can be switched to nightly does not refuse anything. A Cargo feature, `nightly`, was chosen. The
default build is stable.

**What CI builds.** CI builds one configuration per run. Two options:

* *A, chosen.* CI's build is nightly. Every pull request exercises the experimental features; the
  stable refusal is tested at the parser, which takes the channel as a parameter, and the shipped
  configuration is run end to end by the CI jobs that already build the default (Testing, below).
  The gap this leaves is small because of the next rule.
* *B.* CI's build is stable and nightly is built only by a scheduled workflow. Rejected: a change
  could break an experimental feature without any pull request noticing.

**Only the gate differs between the builds.** The code of every experimental feature is compiled
into both builds. The one `cfg(feature = "nightly")` site decides the channel; every other site
asks the parser's feature set, which holds what the package enabled. Rust's standard library is
built the same way: unstable features are compiled into stable, and only the gate refuses them.
A `cfg` anywhere else would put code on the stable build that CI never compiles.

## The channel

`correxxt-parse` has a `nightly` feature, and `correxxt`'s `nightly` feature turns it on. No
crate in the workspace enables either feature for another, in normal or dev dependencies: with
Cargo's feature unification, one such edge would make a plain `cargo build --release` nightly.
Only a command line enables it, and only CI's test build passes it.

The parser reads the channel from one constant derived from the feature. The function that checks
`EXPERIMENTAL` takes the channel as an argument, so a unit test can check the stable refusal on
the nightly build. That argument stays internal to `correxxt-parse`: it is not part of the Rust
API or the C API.

`rexx -v` and the banner name the channel on a nightly build. `PARSE VERSION` and `.RexxInfo` do
not change, so they stay comparable with the oracle on the build CI tests (my call; a program has
no other use for the channel, since a feature it uses either parses or does not).

## The directive

This example needs a [nightly build](../developing.md#the-nightly-build).
The directive enables Unicode literals throughout the file, including the line above it.
The program prints the saxophone character, U+1F3B7.
The stable build used by the playground rejects the directive.

```rexx
say "1F3B7"U
::options experimental unicode_literals
```

* `EXPERIMENTAL` is one more `::OPTIONS` option, taking one name, a symbol, in any case. A package
  enables several features with several options; naming one twice is not an error. This follows
  the existing rule that an option is a keyword followed by its value.
* The features a package enables apply to the whole package, whatever the position of the
  directive in the text: the code before the directives is read with them. The lexer and parser
  therefore know the package's feature set before they give meaning to any construct a feature
  changes. Whether that is a pre-scan of the directives or keeping the raw token adjacency and
  resolving it later is left to the builder.
* Code a package `INTERPRET`s is read with that package's features. A package does not pass its
  features to a package it requires, to its callers, or to code built from a string by
  `.Routine~new` or `.Method~new`, which is read with only the features its own source enables.
* There is no instruction form. A counting unit that could change at run time is the hazard the
  Unicode research rules out, and NUMERIC's dynamic scoping is the counter-example: precision that
  changes is benign, a meaning that changes is not.

### Errors

Each is raised when the program is read, so a program file with one writes nothing.

Every fault is `SYNTAX 25.924`, the code ooRexx raises for an unknown `::OPTIONS` keyword, with
the offending word as its insert (ruled 2026-11-28, open to revision). correxxt has no error
codes of its own: `errors.tsv` is generated from the pinned ooRexx, and a mechanism for codes
that ooRexx does not have waits until a feature needs one.

* On the stable build, `EXPERIMENTAL` itself is the unknown keyword, whatever follows it, so the
  stable build raises exactly the error it raises for any other unknown `::OPTIONS` keyword:
  code 25.924, the same insert, return code and traceback. The message does not mention the
  nightly build; `rexx -v` does.
* On the nightly build, a name that is not a feature is the insert. So is `EXPERIMENTAL` when no
  name follows it, and a value that is not a symbol.
* A stabilised name (below) is accepted on both builds.

## Lifecycle of a feature

* Each feature has a name, a page in the spec and an issue that tracks it. Its rules are written
  like every other rule in the spec, under a chapter for experimental features, and each page says
  the feature is experimental and names it.
* One standing Deviation covers the whole chapter: on the nightly build, `::OPTIONS
  EXPERIMENTAL` with a feature's name is accepted where ooRexx raises 25.924, and the package
  means what the feature's page says. The spec's oracle comparison skips the chapter's examples,
  which run on the nightly build only. If ooRexx adopts an equivalent feature, correxxt follows
  ooRexx's form of it and the feature leaves the Deviation (ruled 2026-11-28).
* A feature is stabilised by a decision in `decisions.md`. Its rules move to their normal place in
  the spec, and the nightly build stops being required for it. What else changes depends on the
  feature (my call):
  * A feature that only gives meaning to text that is an error today, or adds names, becomes the
    default. Its name stays accepted as a no-op, so a program that opted in runs on the stable
    build unchanged.
  * A feature that changes what valid text means, as `UNICODE_LITERALS` does with `"41"U`, keeps
    its opt-in after stabilisation. Its name keeps working on the stable build and still governs
    the package. Making it the default would change programs that never opted in, which the first
    goal rules out. This is the role editions play in Rust.

  So the per-package feature set is a permanent part of the language, not scaffolding that is
  removed once the first features are stable.
* A feature is removed by deleting it; its name becomes an unknown name.

## The first feature: `UNICODE_LITERALS`

Today a string immediately followed by the symbol `U` is two terms joined by abuttal: on the
oracle, `say "41"U` prints `41U`, and with `U=7` it prints `417`. In a package that enables
`UNICODE_LITERALS`, the same text is a literal string written as codepoints, the third kind beside
`X` and `B` literals:

* The `U` is recognised where an `X` or a `B` would be, in either case, and under the same rule
  for what may follow it.
* The content is codepoints separated by blanks (spaces or tabs): each group of one to six
  hexadecimal digits is one codepoint, so `"41 1F3B7"U` is two. The value is the UTF-8 encoding
  of each codepoint in turn, and `""U` is the null string. Strings stay byte strings ([D14](architecture.md#d14-byte-strings)): the
  literal is a way to write bytes, not a new kind of value. The `X` literal's pairing rule does not
  apply, since a group is a number, not a run of bytes.
* The faults are the `X` literal's where they mean the same thing: a blank at the start or end is
  15.1, a character that is not a hexadecimal digit or blank is 15.3. A group of more than six
  digits, a codepoint above `10FFFF`, or one in the surrogate range `D800`–`DFFF` is error 15 with
  no subcode ("Invalid hexadecimal or binary string"), which ooRexx defines, so no new code is
  needed. Each is raised when the program is read.
* Named codepoints, `"(SAXOPHONE)"U` in TUTOR's notation, need a Unicode name table and are not
  part of this feature.

## Testing

* The test suite passes on both builds. A test of an experimental feature reads the channel
  constant at run time and expects the feature's behaviour on nightly and the stable refusal on
  stable; tests carry no `cfg(feature = "nightly")`, which keeps the one-`cfg`-site rule. So the
  commands in `docs/developing.md` stay as they are and run the stable build, and a developer
  adds `--features nightly` to run the features themselves (my call).
* In `test.yml`, the job that builds the nextest archive passes `--features nightly`. The
  shards, the spec-against-oracle job and the stress runs reuse that archive, so they run nightly
  too. Every other job (doctests, clippy, `jit`, `pinning`, MSRV, the
  BSF4ooRexx release build, and the other workflows) keeps the default build, so the stable build
  is still compiled and tested on every pull request (my call). These jobs also build nightly,
  where a nightly-only package would otherwise lose a run or a check: the ooTest suite gate in `gate.yml`,
  the macOS standalone tests in `macos-nightly.yml`, the i686 check, the i686 test run, and
  `jit-eager` (below).
* The stable refusal is a unit test of the parser with the stable channel passed explicitly. A
  test of that kind fails without the gate only if it asserts the refusal's error, not just that
  parsing fails.
* The BSF4ooRexx job's release build is a default build that runs on every pull request. One
  step there runs a program using `EXPERIMENTAL` and checks for the stable refusal, so the
  shipped configuration's gate is checked end to end without a new build (my call; it replaces a
  scheduled workflow, which would check only once a night).
* Cases go in datadriven tables, as other parser cases do.

## Nightly-only packages

A package correxxt ships may be nightly-only: a nightly build ships it and its native library, and
the stable build ships neither. The first is ooSockets, `oosockets.cls` and the library
`oosockets`, which ooRexx is moving to its incubator (`decisions.md`, 2026-12-20).

* **Only the gate differs.** The package's source and its natives are compiled into both builds.
  The shipped-package table (`src/correxxt/src/packages.rs`) and the table of the libraries run
  in Rust (`src/correxxt/src/extensions.rs`) mark the entry nightly-only, and their lookups read
  the channel from `correxxt_parse::NIGHTLY`; no other `cfg` decides it. Each lookup takes the
  channel as an internal parameter, so a unit test checks the stable answer on a nightly build.
  Every load of the package (`::REQUIRES`, `Package~new`, `loadPackage`, the C API) goes through
  the first lookup, and every load of the library (`::REQUIRES ... LIBRARY`, `EXTERNAL`,
  `RxFuncAdd`, `loadLibrary`, `loadExternalRoutine`, the C API) through the second.
* **On the stable build the package is absent, not refused.** A `::REQUIRES` of it searches as
  for any file: a file of that name on the search path is loaded, and where there is none the
  error is 43.901, as for any missing file. The library is looked for as any shared library, and
  a native bound from it is 98.903 where there is none. No message mentions the nightly build.
* **Requiring the package is the opt-in.** Unlike a feature, the package needs no `::OPTIONS
  EXPERIMENTAL`, and a program that does not require it means the same on both builds.
* **Tests.** A test that runs the package reads the channel constant and passes on the stable
  build without running, as a feature's tests do. The package's chapter of the spec runs its
  examples on a nightly build only and, like the experimental chapter's, does not compare them
  with the oracle, which does not have the package. The pinned ooTest suite has no groups for it. A unit test and a step of the BSF4ooRexx job,
  which runs the stable release build, check the stable build's answer.
* **CI.** The archive of `test.yml` is nightly, so the package's tests run on every pull request.
  The macOS standalone tests build nightly, since no other job runs the package's tests on macOS,
  so macOS runs the nightly build only: the stable path differs in the gate alone, and Linux and
  Windows cover the stable build. The i686 check
  and the i686 test run build nightly, so the package's tests compile and run on 32-bit, where
  size, descriptor and length conversions break, and `jit-eager` builds nightly, so the chapter's
  examples run with every loop compiled. The other default-build jobs skip the package's tests;
  MSRV and `pinning` therefore run them on no build.
* **Stabilising.** A nightly-only package ships on the stable build once a decision in
  `decisions.md` removes its mark.

## Left to the builder

* How the package's feature set reaches the lexer before the body is given meaning.
