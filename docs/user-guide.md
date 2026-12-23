# Using correxxt

## Install

The source build needs Cargo and Rust 1.95 or later. On Debian, use
`cargo-deb` to build an installable package.

```sh
git clone https://github.com/antiguru/correxxt.git
cd correxxt
cargo install cargo-deb --locked
python3 scripts/third_party_notices.py
cargo deb -p correxxt
sudo apt install ./target/debian/correxxt_*.deb
```

The package replaces an installed `oorexx` package because both install
`rexx`, `rexxc` and shared libraries under the same names. If you want to
keep both interpreters, build from source and invoke each by its full path.
The README lists the package contents. [Debian package](../README.md#debian-package)

For a source build, run this from the repository root.

```sh
cargo build --release --locked
./target/release/rexx -v
```

The commands are in `target/release` from the repository root. On
Windows, run `.\target\release\rexx.exe -v` from the repository root. For the examples
below, put that binary directory on your `PATH` or use full paths to the
correxxt commands.

### The JIT (unstable)

The `jit` feature compiles loops that run many passes to machine code with
Cranelift. It is off by default and unstable: like anything a non-default
feature adds, it can change or go in any release. It changes only speed: a
program does and prints the same with it as without it.
Loops are compiled only after thousands of passes, so most programs run at
about the same speed. The feature needs Rust 1.97 or later.

```sh
cargo build --release --locked --features correxxt/jit
```

It compiles loops on Linux x86-64, macOS on Apple silicon and Windows x64.
Cranelift has no backend for 32-bit x86, so there the feature builds but
compiles nothing, and every loop runs as it does without it.

## Run a program

Run a short command with `-e`.

```sh
rexx -e "say 2 + 2"
```

Save the following as `hello.rex` in your working directory.

```rexx
parse arg name
say 'Hello,' name
```

Run it from source, check that it translates, or compile it to an image and
run that image.

```sh
rexx hello.rex Ada
rexxc hello.rex
rexxc hello.rex hello.rxo
rexx hello.rxo Ada
```

`rexxc` replaces an existing output file, so use a distinct output path.
correxxt and ooRexx refuse each other's compiled images. Keep the source
and compile it with the interpreter you will use to run it.
[Invocation](../spec/src/environment/invocation.md#programs-without-source)

## Output, memory and the shared service

- Standard output going to a file or pipe is normally buffered. When you merge
  stdout and stderr, earlier output can appear after an error report. Use
  `rexx -u hello.rex Ada` or set `REXX_UNBUFFERED=1` to get unbuffered
  output on both streams. [Deviation 40](../spec/src/deviations.md#40-buffered-standard-output)
- Set `REXX_HEAP_LIMIT`, for example `64M`, to bound memory held by program
  objects. Crossing the limit can raise `SYNTAX 5.0`. The limit covers strings,
  buffers and collection slots. Interpreter stacks, translated programs and
  other process allocations are outside this limit.
  [Invocation](../spec/src/environment/invocation.md#the-forms-and-the-option-words)
- The `rxapi` service starts on demand for shared queues, registrations and
  the macrospace. Set `REXX_API_DIR` to use a separate service; an empty
  value counts as unset. On Unix, use a directory you own that grants no
  access to other users, such as one with mode `0700`, and whose path is short
  enough to hold a socket. A directory
  that is not is refused, and programs get no service. Programs sharing a
  service must use the same directory. Run `rxapi --stop` with that same
  environment to stop it.
  [Deviation 86](../spec/src/deviations.md#86-the-api-daemon)

## Differences to check when moving from ooRexx

- Hash collections iterate in insertion order. Replacing an item keeps its
  position, and removing it and adding it again puts it last.
  [Deviation 33](../spec/src/deviations.md#33-hash-iteration-order)
- Existing objects see later method changes to their class, including
  `define` and `delete`.
  [Deviation 110](../spec/src/deviations.md#110-instances-follow-every-change-to-their-class)
- If you embed more than one interpreter, each instance has its own
  `.environment` and objects. Keep native object handles with the instance
  that returned them.
  [Deviation 85](../spec/src/deviations.md#85-environment-per-interpreter)
- Use numeric error codes and subcodes in checks. The wording of error
  messages can differ.
  [Errors and results](../spec/src/conventions.md#errors-and-results)
- `rexx -v` identifies the implementation. `PARSE VERSION` still uses the
  ooRexx-style format and reports language level 6.07.
  [Deviation 96](../spec/src/deviations.md#96-version-and-library-banners)

## What stays the same between releases

Releases follow [semantic versioning](https://semver.org), and this section
names what its compatibility covers. Before 1.0, a change to the minor number
counts as a major one, as Cargo reads it.

- **Behaviour** is what the specification and its deviation list say at the
  release's tag.
- **The C API** keeps ooRexx's promise and adds none of its own. The headers
  in `include/` declare the names that the pinned ooRexx's headers declare.
  An extension built against the headers of an earlier release loads and
  runs on a later one. When correxxt follows a newer ooRexx, the interface
  versions may rise, and the members that an earlier interface version has
  stay where they are. The libraries keep the names `librexx.so.4` and
  `librexxapi.so.4` until ooRexx changes them.
- **The Rust crates**: the items that the `correxxt` crate's
  [API documentation](https://antiguru.github.io/correxxt/api/) shows when
  built with the default features, except its `sim` module. `correxxt` is the
  crate to embed. Items hidden from its documentation, the `sim` module, what
  a non-default feature adds, and the other crates, which are its parts, can
  change in any release.
- **The command line and environment.** The `rexx` and `rexxc` forms that the
  specification describes, `-u` among them, and the environment variables it
  defines, `REXX_PATH` among them, are behaviour. The environment variables
  `REXX_UNBUFFERED`, `REXX_HEAP_LIMIT` and `REXX_API_DIR` keep their
  meaning. The variables below are unstable: any release may change or
  remove them.
  - `REXX_HASH_SEED`, decimal digits naming a number below 2**64, sets the
    seed of string hash codes, so that the `hashCode` values of one run can
    be had again.
  - `REXX_SWITCH_MODE` selects a deterministic thread switching mode for
    tests.
  - `REXX_API_DAEMON`, on Windows, names the `rxapi` program to start.
  - `REXX_API_IDLE_MS`, a number of milliseconds, replaces the time `rxapi`
    waits for a first connection before it stops.

  Other `REXX_` variables that correxxt sets or reads, and that neither the
  specification nor this page names, are internal.
- **Compiled images** are not promised to work across releases. Any release
  may refuse an image that another release wrote, with `SYNTAX 3.903`. Keep
  the source and compile it again after an upgrade.

## Known limits

- Deeply nested calls raise `SYNTAX 11.1`. The implementation caps live call
  activations at a hundred thousand, and available control-stack space can
  cause the condition earlier.
  [Nesting](../spec/src/expressions/index.md#nesting)
- The supported platforms are the ones CI tests: Linux on x86-64 and 32-bit
  x86, macOS 15 on Apple silicon, and Windows x64. They are not tested to the
  same depth: Linux x86-64 runs the project's whole test suite on every pull
  request, 32-bit x86 runs part of it there and all of it on `main`, macOS
  runs it nightly, and Windows runs the API libraries' tests and smoke runs of
  the interpreter. The comparison with ooRexx itself, which runs the ooTest
  suite and the corpus under both interpreters, runs nightly on Linux x86-64
  only, and its results are in the
  [conformance summary](https://antiguru.github.io/correxxt/conformance/). correxxt may build elsewhere, but nothing checks it there.
  Host-specific routines vary by platform. The Linux release archives and the
  Debian package are built on Ubuntu 24.04 and checked to need glibc 2.39 at
  most, so they run on Ubuntu 24.04 and newer and on Debian 13. Older systems,
  such as Debian 12, are not supported.
  [Test workflow](../.github/workflows/test.yml),
  [macOS tests](../.github/workflows/macos-nightly.yml),
  [Windows checks](../.github/workflows/windows-check.yml),
  [Release builds](../.github/workflows/release.yml)
- Some packages that ooRexx installs are not included, so `::requires` finds one
  of them only when a copy is on the search path: `parser.cls` and
  `ncurses.cls`. Neither are the commands `rexxtry.rex`, `rexxcheck.rex`,
  `highlight.rex` and `fencedcode.rex`, and, on Windows, `winsystm.cls`, the
  `OLEObject` class and ooDialog. The `rxsock` function library, the `hostemu`
  library and the `socket.cls`, `streamsocket.cls`, `mime.cls`, `smtp.cls`,
  `rxregexp.cls`, `logicalwrapper.cls`, `json.cls`, `yaml.cls`, `csvStream.cls`,
  `dateparser.cls`, `checksum.cls` and `rxftp.cls` packages are included. The files for the
  XML forms that `json.cls` and `yaml.cls` write (`json.dtd`, `json.xsd`,
  `xmlToJson.xsl`, `yaml.dtd`, `yaml.xsd` and `xmlToYaml.xsl`) are in
  `share/correxxt/` of an installation, not in its `bin`.
- The ooSockets extension (`oosockets.cls`: sockets as objects) is included only
  in a nightly build (`--features correxxt/nightly`). Releases do not include
  it, as ooRexx's 5.3.0 release will not, so there `::requires` finds it only
  when a copy is on the search path.

See the [language specification](https://antiguru.github.io/correxxt/spec/main/)
for the full reference and the [deviation list](../spec/src/deviations.md)
for other differences.
