# correxxt

An interpreter for Open Object Rexx (ooRexx) programs, written in Rust. The
[language specification](https://antiguru.github.io/correxxt/spec/main/) defines
its behaviour. The goal is that a program's output and exit status match the
C++ ooRexx interpreter's byte for byte, except where the specification lists a
Deviation ([`spec/src/deviations.md`](spec/src/deviations.md)) or leaves the
difference unspecified, as it does for the text of error messages.

That is a goal, not a measured result. The reference is ooRexx at SVN revision
14476 of its 5.3.0 release branch, run on Linux. How far correxxt reaches it is measured
nightly against that revision on Linux x86-64, with the ooTest suite and a
corpus of programs run by both interpreters, and the
[conformance summary](https://antiguru.github.io/correxxt/conformance/) shows
the result: what passes, what does not yet, and what is left out and why. The
other platforms are tested less deeply, as the
[user guide](docs/user-guide.md#known-limits) says, and a program that uses
what no test covers may still differ from ooRexx.

It keeps ooRexx's dynamic object model and replaces the execution model: a register IR, stackless activities under a scheduler, and value representations a program cannot observe.

This is an independent project, not affiliated with the Rexx Language Association or the ooRexx project.

## Install

### From a release download

When a stable version is published, start at [Releases](https://github.com/antiguru/correxxt/releases).
No Rust toolchain is needed for the downloads. If there is no published release
yet, use [the source build](#build-from-source) below. Choose the package for
your operating system and architecture; the following are the release build
targets (`vX.Y.Z` stands for the release tag).

| System | File to download |
| --- | --- |
| Linux x86-64 | `correxxt-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Linux 32-bit x86 | `correxxt-vX.Y.Z-i686-unknown-linux-gnu.tar.gz` |
| macOS on Apple silicon (tested on macOS 15) | `correxxt-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows x64 | `correxxt-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Debian/Ubuntu x86-64 (system install) | `correxxt_*_amd64.deb` |
| Debian/Ubuntu x86-64 (optional C/C++ SDK) | `correxxt-dev_*_amd64.deb` (in addition to the runtime above) |

The Linux archives and Debian package target glibc 2.39 or newer (Ubuntu 24.04,
Debian 13 or newer); the 32-bit archive needs a 32-bit userspace or compatible
32-bit libraries. The release acceptance test on Apple silicon runs on macOS 15;
older macOS versions are not tested. Intel macOS and 32-bit Windows are not
release targets.
See the [user guide](docs/user-guide.md#known-limits) for the extent of testing
on each platform.

The archives keep their files together and can coexist with an ooRexx installation.
Keep the entire extracted directory, including its libraries; do not copy just
`rexx` into a directory on `PATH`. Invoke its executable by full path to avoid
running a different interpreter. The Debian package installs into system
directories and **replaces** an installed `oorexx` package; it does not coexist
with it. Choose the archive for side-by-side use.

| Download | Included commands | Native SDK |
| --- | --- | --- |
| Linux/macOS archive | `rexx`, `rexxc`, `rexx-ir`, `rxapi`, `rxqueue`, `rxsubcom` | Headers in `include/`, shared libraries in `lib/` |
| Windows ZIP | `rexx.exe`, `rxapi.exe`, `rxqueue.exe`, `rxsubcom.exe` | Headers in `include/`, DLLs in `bin/`, MSVC import libraries in `lib/` |
| Debian runtime package | `rexx`, `rexxc`, `rexx-ir`, `rxapi`, `rxqueue`, `rxsubcom` | Runtime libraries only; no headers |
| Debian development package (`correxxt-dev`) | None; requires the matching runtime | Headers in `/usr/include`, unversioned linker symlinks in `/usr/lib` |

The separate Debian `correxxt-dbgsym_*.ddeb` contains debugging symbols and is
not needed to run a program. Stable release builds have the JIT off and do not
ship the experimental `oosockets.cls` package; `rxsock` and `rxftp.cls` are
included.

The downloaded packages include this README but not the source documentation
tree, so its relative links to repository files do not resolve in an extracted
archive or installed package. For the guide matching your installed version,
open the [Releases page](https://github.com/antiguru/correxxt/releases), select
that release and follow its tag link to the tagged source tree; open
`docs/user-guide.md` there. Its versioned URL has the form
`https://github.com/antiguru/correxxt/blob/<tag>/docs/user-guide.md` (replace
`<tag>` with the published tag). The guide's relative links then work against
that release's source, specification and deviation list. For development builds, see
the [current user guide on main](https://github.com/antiguru/correxxt/blob/main/docs/user-guide.md)
instead; it may describe changes not in a release.

**Run trusted programs only.** Correxxt provides no sandbox; a program runs with
the interpreter process's operating-system permissions. Use OS isolation for
untrusted code. For separate shared queue and registration services, set
`REXX_API_DIR` to a private directory per installation; see
[Output, memory and the shared service](docs/user-guide.md#output-memory-and-the-shared-service).

#### Linux and macOS archives

Download the chosen archive and `SHA256SUMS` from the same release into a new
directory. Verify the selected file before extracting it. Here the example is
the Linux x86-64 archive for tag `v0.1.0`; substitute the tag and
target of the file you actually downloaded.

```sh
name=correxxt-v0.1.0-x86_64-unknown-linux-gnu
asset="$name.tar.gz"
# Linux:
grep -F "  $asset" SHA256SUMS | sha256sum -c -
# On macOS use this instead:
# grep -F "  $asset" SHA256SUMS | shasum -a 256 -c -
```

If the command does not report that the chosen file is OK, stop.

The macOS release workflow does not Developer ID-sign or notarize the archive's
executables and libraries. A browser download may carry a quarantine mark, so
Gatekeeper may refuse to run `bin/rexx` or load its libraries. Only if you trust
the release's source and the archive passed the checksum check, and the alert
is about an unidentified developer or unavailable notarization, you can choose
to approve that specific executable following
[Apple's instructions](https://support.apple.com/en-us/102445): after trying to
run it, use **System Settings → Privacy & Security → Open Anyway** if offered,
confirm the exception, and retry. A checksum does not establish that the
software is safe. Do not override warnings that files are damaged or malicious,
remove quarantine marks, or disable Gatekeeper. If the exception is unavailable
or the libraries still cannot be loaded, use the source build instead.

The macOS release acceptance job exercises an Actions artifact, not a
browser-downloaded archive; the quarantine and approval path has not yet been
tested on a real Mac.

Otherwise extract and try the executable:

```sh
tar -xzf "$asset"
rexx="$(pwd)/$name/bin/rexx"
"$rexx" -v
"$rexx" -e "say 2 + 2"
printf '%s\n' 'parse arg name' "say 'Hello,' name" > hello.rex
"$rexx" hello.rex Ada
```

The first line of the banner starts with `correxxt 0.1.0` for tag `v0.1.0`
(the version should match your tag). The expression prints `4`, and the saved
program prints `Hello, Ada`.

#### Windows archive (PowerShell)

Download the ZIP and `SHA256SUMS` from the same release into a new directory.
Substitute the tag of your download if it differs from this example.

```powershell
$name = 'correxxt-v0.1.0-x86_64-pc-windows-msvc'
$asset = "$name.zip"
$lines = @(Get-Content SHA256SUMS | Where-Object { $_.EndsWith("  $asset") })
$actual = (Get-FileHash -Algorithm SHA256 $asset).Hash
if ($lines.Count -ne 1 -or $actual -ne ($lines[0] -split ' +', 2)[0]) {
    throw 'SHA-256 verification failed'
}
Expand-Archive -Path $asset -DestinationPath .
$rexx = (Resolve-Path ".\$name\bin\rexx.exe").Path
& $rexx -v
& $rexx -e 'say 2 + 2'
Set-Content -Encoding ascii hello.rex -Value 'parse arg name', "say 'Hello,' name"
& $rexx hello.rex Ada
```

Check the same banner and output as on Unix. The Windows ZIP does not include
`rexxc.exe` or `rexx-ir.exe`; use source programs with this bundle.

#### Debian package download

In a new directory containing only the chosen `correxxt_*_amd64.deb` and its
release's `SHA256SUMS`, verify the download and install the main package
(replacing ooRexx if installed):

```sh
sha256sum --ignore-missing -c SHA256SUMS && sudo apt install ./correxxt_*_amd64.deb
```

For native C or C++ development, also download `correxxt-dev_*_amd64.deb` from
the same release. The main package is sufficient to run Rexx programs; the
development package supplies the SDK and depends on the exact Debian package
version of the runtime. In a new directory containing both packages and the
release's `SHA256SUMS`, verify each file and install them together. Substitute
the full Debian package version from the filenames (including the package
revision, such as `-1`):

```sh
version=0.1.0-1
runtime="correxxt_${version}_amd64.deb"
dev="correxxt-dev_${version}_amd64.deb"
grep -F "  $runtime" SHA256SUMS | sha256sum -c - &&
    grep -F "  $dev" SHA256SUMS | sha256sum -c - &&
    sudo apt install "./$runtime" "./$dev"
```

See the [Debian SDK quickstart](docs/user-guide.md#debian-sdk) for a native host
example. You do not need the debug symbols package for the SDK.

After a successful runtime-only or SDK install:

```sh
/usr/bin/rexx -v
/usr/bin/rexx -e "say 2 + 2"
printf '%s\n' 'parse arg name' "say 'Hello,' name" > hello.rex
/usr/bin/rexx hello.rex Ada
```

### Build from source

On Linux and macOS, build the workspace with Cargo and Rust 1.95 or later. The
Windows command is below.

```sh
git clone https://github.com/antiguru/correxxt
cd correxxt
cargo build --release --locked
```

The build needs no submodule. The commands are in `target/release`: `rexx`,
`rexxc`, `rexx-ir`, and the `rxapi` service with its `rxqueue` and `rxsubcom`
clients. Beside them are the `librexx` and `librexxapi` libraries. `rexx` loads
`librexx` from its own directory when it starts and runs nothing without it, so
copy the commands and the libraries together; building only the `rexx` binary,
or `cargo install correxxt`, gives a `rexx` that does not run.

#### Windows and macOS source installs

On Windows, build the launcher, SDK DLLs, and RXAPI daemon from the repository root.

```powershell
cargo build --locked --release -p correxxt -p correxxt-capi -p correxxt-capi-rxapi -p correxxt-rxapi --lib --bin rexx --bin rxapi
```

Keep `rexx.exe`, `rexx.dll`, `rexxapi.dll`, and `rxapi.exe` together from
`target/release/`.

On macOS, use the workspace build above. Put `rexx` and `rxapi` in the installation's
`bin/` directory. Copy `librexx.dylib` and `librexxapi.dylib` into its `lib/` directory
under the names `librexx.4.dylib` and `librexxapi.4.dylib`.

For native extension development on macOS, add the install-name aliases in Cargo's
output directory. Use `target/debug` for a debug build.

```sh
cd target/release
ln -sf librexx.dylib librexx.4.dylib
ln -sf librexxapi.dylib librexxapi.4.dylib
```

#### Debian package

[cargo-deb](https://github.com/kornelski/cargo-deb) builds a `.deb`. From the repository root:

```sh
cargo install cargo-deb --locked
python3 scripts/third_party_notices.py
cargo deb -p correxxt
scripts/split-debian-package.sh target/debian/correxxt_*.deb target/debian
sudo apt install ./target/debian/correxxt_*.deb
```

The package installs `rexx`, `rexxc`, `rexx-ir`, `rxapi`, `rxqueue` and `rxsubcom` into `/usr/bin` and the ABI-versioned libraries `librexx.so.4` and `librexxapi.so.4` into `/usr/lib`. Debug symbols go into a separate `correxxt-dbgsym_*.ddeb` package beside it. It replaces an installed `oorexx` package, whose commands and library names it shares. The `[package.metadata.deb]` table in `src/correxxt/Cargo.toml` lists the build's assets; the split script moves the stripped libraries to their SONAMEs and creates the optional `correxxt-dev_*_amd64.deb` with headers and unversioned linker symlinks. Native C and C++ users install that package as well, at the same Debian package version as the runtime. See the [Debian SDK quickstart](docs/user-guide.md#debian-sdk).

## Run a program

With the commands on your `PATH`:

```sh
rexx -e "say 2 + 2"
rexx hello.rex
```

The [user guide](docs/user-guide.md) covers running and compiling programs, the
differences to check when moving from ooRexx, what stays the same between
releases, and the known limits, supported platforms among them.

## Documentation

- [User guide](docs/user-guide.md): installing and running correxxt. The
  [site](https://antiguru.github.io/correxxt/docs/) has it for each version,
  with the pages for developers.
- [Tutorial](https://antiguru.github.io/correxxt/tutorial/): Rexx in 27 short
  lessons, which run in the browser.
- [Playground](https://antiguru.github.io/correxxt/playground/): any Rexx
  program, run in the browser.
- [Language specification](https://antiguru.github.io/correxxt/spec/main/)
  (source in [`spec/src`](spec/src/introduction.md)), with its
  [deviation list](spec/src/deviations.md).
- [Conformance summary](https://antiguru.github.io/correxxt/conformance/)
  against the pinned ooRexx: the ooTest results by area, the differential
  corpus results, and the recorded exclusions with their reasons, generated
  by the nightly gate.
- [API documentation](https://antiguru.github.io/correxxt/api/main/) for
  embedding correxxt from Rust. C and C++ hosts and native extensions use the
  ooRexx API, whose headers are in [`include/`](include).
- [Developing correxxt](docs/developing.md) for setup, tests, checks and releases,
  [Contributing](CONTRIBUTING.md) for a first test run that needs no setup and
  for pull requests, and
  [`docs/design/`](docs/design) for how it is built and why.

## License

MIT OR Apache-2.0, apart from the REXXCPS benchmark in `bench/rexxcps/`, which
has its own licence beside it and is in no binary or package. To our knowledge,
correxxt contains no ooRexx code apart from that benchmark. `NOTICE` says which
facts it takes from ooRexx, such as class names, error numbers and the C
interface.

The release archives and the Debian package also hold `THIRD-PARTY-NOTICES.txt`,
the licences of the Rust crates and the Rust standard library built into them.
