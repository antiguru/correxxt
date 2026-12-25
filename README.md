# correxxt

An interpreter for Open Object Rexx (ooRexx) programs, written in Rust. The
[language specification](https://antiguru.github.io/correxxt/spec/main/) defines
its behaviour. The goal is that a program's output and exit status match the
C++ ooRexx interpreter's byte for byte, except where the specification lists a
Deviation ([`spec/src/deviations.md`](spec/src/deviations.md)) or leaves the
difference unspecified, as it does for the text of error messages.

That is a goal, not a measured result. The reference is ooRexx at SVN revision
14230 of its trunk, run on Linux. How far correxxt reaches it is measured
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

### Windows and macOS installs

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

### Debian package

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

- [User guide](docs/user-guide.md): installing and running correxxt.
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
- [Developing correxxt](docs/developing.md) for setup, tests and checks,
  [Contributing](CONTRIBUTING.md) for a first test run that needs no setup and
  for pull requests, and
  [`docs/design/`](docs/design) for how it is built and why.

## License

MIT OR Apache-2.0. See `NOTICE` for how correxxt relates to ooRexx's code, which
built binaries do not contain.

The release archives and the Debian package also hold `THIRD-PARTY-NOTICES.txt`,
the licences of the Rust crates and the Rust standard library built into them.
