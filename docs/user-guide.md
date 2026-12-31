# Using correxxt

## Install

For a published release, follow the [download quickstart](../README.md#from-a-release-download)
for your platform: select an asset, check its SHA-256 sum, unpack it or install
the Debian package, and run a program. Downloads need no Rust toolchain.
Use an extracted archive and its full executable path to keep correxxt and
ooRexx side by side. The release archives on Unix include the compiler and SDK;
the Windows ZIP has the SDK but no `rexxc.exe` or `rexx-ir.exe`. The Debian
runtime package contains no SDK headers; install the optional matching
`correxxt-dev` package for [native C and C++ development](#debian-sdk).

### From source

The source build needs Cargo and Rust 1.95 or later. On Debian, use
`cargo-deb` to build an installable package.

```sh
git clone https://github.com/antiguru/correxxt.git
cd correxxt
cargo install cargo-deb --locked
python3 scripts/third_party_notices.py
cargo deb -p correxxt
scripts/split-debian-package.sh target/debian/correxxt_*.deb target/debian
sudo apt install ./target/debian/correxxt_*.deb
```

The package replaces an installed `oorexx` package because both install
`rexx`, `rexxc` and shared libraries under the same names. If you want to
keep both interpreters, use an archive or a source build and invoke each by its full path.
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
about the same speed. The feature needs Rust 1.98 or later.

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

Run it from source:

```sh
rexx hello.rex Ada
```

Expected output: `Hello, Ada`. Correxxt provides no sandbox; do not run
untrusted programs without operating-system isolation (see [Security](../SECURITY.md)).

`rexx -h` lists the option words and the environment variables that the
command reads.
[Invocation](../spec/src/environment/invocation.md#the-forms-and-the-option-words)

### A program in two files

A program can load routines and classes from another file with `::REQUIRES`.
Make two directories, `app` and `lib`, and save the following as
`app/main.rex`. The main program's clauses come first, and the directives
after them.

```rexx
say greeting('Ada')

::requires 'greet.rex'
```

Save the following as `lib/greet.rex`.

```rexx
::routine greeting public
  use arg name
  return 'Hello,' name
```

Run it with `lib` in `REXX_PATH`:

```sh
REXX_PATH=$PWD/lib rexx app/main.rex
```

Expected output: `Hello, Ada`. A required file is looked for in the
directory of the file that requires it, then in the current directory, then
in each directory of `REXX_PATH` and then of `PATH`, separated by colons.
Without `REXX_PATH` the run ends with error 43.901, `::REQUIRES file
"greet.rex" not found`. If you see that error, check that the name in the
directive matches the file's name, case included, and that its directory is
in one of those places. A name without a period in its last part is tried
with `.cls`, then the extension of the requiring file, then `.REX`, then
`.rex`, and last as written. Each ending is looked for in all of the places
before the next ending, so `greet.cls` in `REXX_PATH` is found before a file
`greet` beside the program.
[Search](../spec/src/environment/search.md#the-places)

If your installation includes `rexxc` (not the Windows ZIP), check that it
translates or compile it to an image and run that image:

```sh
rexxc hello.rex
rexxc hello.rex hello.rxo
rexx hello.rxo Ada
```

`rexxc` replaces an existing output file, so use a distinct output path.
correxxt and ooRexx refuse each other's compiled images. Keep the source
and compile it with the interpreter you will use to run it.
[Invocation](../spec/src/environment/invocation.md#programs-without-source)

## Debian SDK

The main Debian package (`correxxt_*_amd64.deb`) contains the interpreter,
commands and the ABI-versioned runtime libraries. To compile a native C or C++
host or extension, also download `correxxt-dev_*_amd64.deb` from the same
release. It contains the public API headers in `/usr/include` (including the
Unix platform headers) and the unversioned linker symlinks in `/usr/lib`.
The development package depends on the exact Debian package version of the
runtime. It replaces no independent ooRexx SDK package: the upstream ooRexx
Debian package already includes its headers and libraries, and the Correxxt
runtime replaces it. Removing the development package leaves already linked
programs and the runtime usable.

Verify the downloaded files against that release's `SHA256SUMS` as shown in
the [Debian download quickstart](../README.md#debian-package-download), then
install both packages with the same version. For example, for the planned first
release, in the directory containing the verified downloads:

```sh
sudo apt install ./correxxt_0.1.0-1_amd64.deb ./correxxt-dev_0.1.0-1_amd64.deb
sudo apt install gcc g++ libc6-dev
```

Substitute the actual version in both filenames. If you previously built an
unsplit Debian package from source before this split was introduced, reinstall
the matching new runtime package first (with `apt install --reinstall` and its
local filename) before installing the development package.

Save `host.c` and `host.rex` from [the SDK example](#the-sdk-example) in one
directory. Compile, link and run from that directory:

```sh
cc host.c -o host -lrexx -lrexxapi
./host
```

Expected output: `Hello, Ada`. A C++ host can include `<oorexxapi.h>` and
link with the same libraries using `c++`. No additional include or library
paths are needed on the supported Debian/Ubuntu installation.

## SDK from a release archive

The Linux and macOS archives and the Windows ZIP carry their own SDK, so a
host can be built against an unpacked archive without installing anything.
The headers, the platform's own among them, are in `include/`. On Linux and
macOS the shared libraries are in `lib/`. On Windows the DLLs are in `bin/` and
their MSVC import libraries in `lib/`.

### The SDK example

Save `host.c`:

```c
#include <stdio.h>
#include <rexx.h>

int main(void)
{
    CONSTRXSTRING arg = {3, "Ada"};
    RXSTRING result = {0, NULL};
    short rc = 0;
    int status = RexxStart(1, &arg, "host.rex", NULL, NULL, RXCOMMAND,
                           NULL, &rc, &result);
    if (status != 0 || result.strptr == NULL)
        return 1;
    printf("%.*s\n", (int)result.strlength, result.strptr);
    RexxFreeMemory(result.strptr);
    return 0;
}
```

Save `host.rex` beside it:

```rexx
parse arg name
return 'Hello,' name
```

Both files are also in [`docs/sdk/`](sdk), and the release checks build them
against each archive and package before it is published. The host passes
`Ada` to `host.rex`, which `RexxStart` finds in the current directory, and
prints what the program returns.

### Linux and macOS

Set `SDK` to the unpacked archive's top directory, then compile, link and run
from the directory of the two files:

```sh
SDK=$HOME/correxxt-v0.1.0-x86_64-unknown-linux-gnu
cc host.c -o host -I "$SDK/include" -L "$SDK/lib" -lrexx -lrexxapi \
    -Wl,-rpath,"$SDK/lib"
./host
```

Expected output: `Hello, Ada`. `-Wl,-rpath` records the archive's `lib/` in
the host, so it finds `librexx` there wherever it runs; without it, set
`LD_LIBRARY_PATH` on Linux or `DYLD_LIBRARY_PATH` on macOS to that directory
when you run the host. If the host is moved to another machine, record the
path it will have there instead.

An installed ooRexx has libraries of the same names as the archive's, such as
`librexx.so.4` on Linux, and a host may load those if its search path does not
name the archive's `lib/`. Check which library it loads with `ldd ./host` on Linux
or `DYLD_PRINT_LIBRARIES=1 ./host` on macOS. The archive's `bin/rexx -v` names correxxt and
its version, where ooRexx's banner names ooRexx.

### Windows

In a Developer Command Prompt for Visual Studio, set `SDK` to the unpacked
ZIP's top directory, then compile and link from the directory of the two
files:

```bat
set SDK=%USERPROFILE%\correxxt-v0.1.0-x86_64-pc-windows-msvc
cl /nologo host.c /I "%SDK%\include" "%SDK%\lib\rexx.lib" ^
    "%SDK%\lib\rexxapi.lib"
set PATH=%SDK%\bin;%PATH%
host.exe
```

Expected output: `Hello, Ada`. Windows finds `rexx.dll` in the host's own
directory or on `PATH`, so either copy the DLLs from `bin\` beside
`host.exe` or put `bin\` on `PATH` as above.

A host may fork while programs run on other threads of it, and run programs in
the child. The interpreter sees to its own threads only: a lock that one of the
host's threads holds at the fork, also one inside the C library, can stay held
in the child. Where the end of a program flushes a C stream and waits for the
process that reads it, a fork waits too, on Linux until that process reads.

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
- A program that runs set-user-id, set-group-id or with file capabilities uses
  no `rxapi` service, so registrations answer `1004`. It still finds external
  routines, `::REQUIRES` files and commands through its caller's `PATH`,
  `REXX_PATH` and current directory, as ooRexx does. A host that runs with
  raised rights sets those itself before it runs a program. On macOS, a host
  that root started and that dropped to another user, or a set-user-id host
  that set its real ids to its effective ones, does use a service, in
  `/tmp/correxxt-` and its user's number, started from its installation's
  `rxapi`. It ignores `REXX_API_DIR`, `XDG_RUNTIME_DIR`, `TMPDIR` and `PATH`,
  so it shares no queues with programs that use them.
  [Deviation 310](../spec/src/deviations.md#310-no-service-for-a-program-with-raised-rights)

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
  What they call not specified is not covered.
  [Implementation limits](implementation-limits.md) lists today's values of
  the limits and times they leave open.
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

- Deeply nested calls and `INTERPRET`s raise `SYNTAX 11.1`. The implementation
  caps live call activations and `INTERPRET` texts together at a hundred
  thousand, and available control-stack space can
  cause the condition earlier.
  [Nesting](../spec/src/expressions/index.md#nesting)
- The supported platforms are the ones CI tests: Linux on x86-64 and 32-bit
  x86, macOS 15 on Apple silicon, and Windows x64. They are not tested to the
  same depth: Linux x86-64 runs the project's whole test suite on every pull
  request, 32-bit x86 runs part of it there and all of it on `main`, macOS
  runs it nightly, and Windows runs the API libraries' tests and smoke runs of
  the interpreter. The comparison with ooRexx itself, which runs the ooTest
  suite and the corpus under both interpreters, runs nightly on Linux x86-64,
  and its results are in the
  [conformance summary](https://antiguru.github.io/correxxt/conformance/). On
  Windows and macOS the corpus alone runs under both, and the lists in `ci/`
  name the programs that still differ there. correxxt may build elsewhere, but nothing checks it there.
  Host-specific routines vary by platform. The Linux release archives and the
  Debian package are built on Ubuntu 24.04 and checked to need glibc 2.39 at
  most, so they run on Ubuntu 24.04 and newer and on Debian 13. Older systems,
  such as Debian 12, are not supported.
  [Test workflow](../.github/workflows/test.yml),
  [macOS tests](../.github/workflows/macos-nightly.yml),
  [Windows checks](../.github/workflows/windows-check.yml),
  [comparison on Windows and macOS](../.github/workflows/compare-engines.yml),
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
