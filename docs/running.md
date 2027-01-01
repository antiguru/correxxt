# Install and run

Start by checking which interpreter you have. Both correxxt and ooRexx install a command
called `rexx`. If `rexx -v` already prints a banner that starts with `correxxt`, skip to
[Run a program](#run-a-program). Otherwise choose a build for your [system](platforms.md).

## Install

For a published version, download an archive and its `SHA256SUMS` from the same
[release](https://github.com/antiguru/correxxt/releases). Follow the instructions for
[Linux and macOS](downloads.md#linux-and-macos-archives) or
[Windows](downloads.md#windows-archive-powershell) to verify the checksum and unpack the archive.
Keep the directory intact because the executable loads the interpreter from a shared library.
If there is no release for your system, [build from source](#from-source).

On Debian and Ubuntu, the [runtime package](downloads.md#debian-package-download) installs the
command in `/usr/bin`. It **replaces an installed `oorexx` package** because the two packages use
the same command and library names. To [compare the interpreters](migration.md), use the archive
instead. You only need [the development package](embedding.md#debian-sdk) to compile a native
host or extension against a Debian installation.

## Run a program

Run only programs you trust. A local program has the permissions of the interpreter process,
so use [operating system isolation](../SECURITY.md) for untrusted code.
The examples use `rexx` for the executable you chose. Substitute its full path if you have more
than one installation.

```sh
rexx -v
rexx -e "say 2 + 2"
```

Check that the banner names correxxt.
[Run the expression in the playground](https://antiguru.github.io/correxxt/playground/#program=say%202%20%2B%202)
and check that both runs print `4`. With `-e`, the command takes the program itself as an
argument. To pass an argument to a program in a file, put it after the file name.
Save the following program as `hello.rex`.

```rexx
parse arg name
if name = '' then name = 'Ada'
say 'Hello,' name
```

[Run in the playground](https://antiguru.github.io/correxxt/playground/#program=parse%20arg%20name%0Aif%20name%20%3D%20%27%27%20then%20name%20%3D%20%27Ada%27%0Asay%20%27Hello%2C%27%20name)

The playground supplies no command-line argument, so the program uses its default, `Ada`.
On the command line you can supply a name yourself. Run the program once with `Ada`.
Then try it with `Ada Lovelace`.

```sh
rexx hello.rex Ada
rexx hello.rex Ada Lovelace
```

The first run prints `Hello, Ada`. The second prints `Hello, Ada Lovelace` because
`rexx` [joins the words](../spec/src/environment/invocation.md#the-arguments) with a space.
`PARSE ARG` assigns that whole string to `name`. Run `rexx -h` for the options and
environment variables.

## A program in two files

Move the greeting into a routine so other programs can call it. Create two directories,
`app` and `lib`, in your working directory. Save this program as `app/main.rex`.
The `::REQUIRES` directive goes after the executable clauses.

```rexx
parse arg name
say greeting(name)

::requires 'greet.rex'
```

Save the routine as `lib/greet.rex`. The word `public` makes it available to the program
that requires the file. The routine returns the greeting to its caller. The caller decides
whether to print it.

```rexx
::routine greeting public
  use arg name
  return 'Hello,' name
```

[Run the caller and routine together in the playground](https://antiguru.github.io/correxxt/playground/#program=say%20greeting%28%27Ada%27%29%0A%0A%3A%3Aroutine%20greeting%20public%0A%20%20use%20arg%20name%0A%20%20return%20%27Hello%2C%27%20name).
The link puts the routine in the same file and supplies `Ada` at the call site.
To test how `::REQUIRES` finds a separate file, use the two files on your machine.
Run the commands from the directory that contains `app` and `lib`.

On Linux or macOS, use the command below.
The assignment sets `REXX_PATH` for this run alone. In PowerShell, set
`$env:REXX_PATH = (Resolve-Path .\lib).Path` in a fresh session and run
`rexx .\app\main.rex Ada`. Both commands should give the same `Hello, Ada` as before.

```sh
REXX_PATH="$PWD/lib" rexx app/main.rex Ada
```

If you get error `43.901`, check the spelling of `greet.rex`, including its case.
For this name the interpreter searches `app`, the working directory, the directories in
`REXX_PATH` and finally those in `PATH`, in that order. Separate directories with
semicolons on Windows and colons on Unix. Moving `greet.rex` beside `main.rex` lets you omit `REXX_PATH`.

A name without a period in its last component changes the [search](../spec/src/environment/search.md#the-places).
The interpreter tries `.cls`, the requiring file's extension, `.REX`, `.rex` and finally the
name as written. It searches every directory for one ending before trying the next.
For example, `::requires 'greet'` finds `greet.cls` in `REXX_PATH` before a file named
`greet` beside the caller.

## Check or compile a program

The Unix archives and the Debian package include `rexxc`. The Windows ZIP omits both
`rexxc.exe` and `rexx-ir.exe`, so use source files there. The first command below checks
that `hello.rex` translates without running it. The second writes a compiled image and
**replaces any existing output file**, so choose a fresh name.

```sh
rexxc hello.rex
rexxc hello.rex hello.rxo
rexx hello.rxo Ada
```

The last command runs the image and prints `Hello, Ada`. Keep the source so you can
[compile it again](../spec/src/environment/invocation.md#programs-without-source) after an
upgrade. A new version may reject an older image with `SYNTAX 3.903`. correxxt and ooRexx
also reject each other's images.

## From source

You need Git, Cargo and Rust 1.95 or later. A regular build uses the files in the repository
alone. You can leave the ooRexx submodule uninitialised. Start with a fresh checkout.

```sh
git clone https://github.com/antiguru/correxxt.git
cd correxxt
```

On Linux or macOS, build the workspace and run the resulting command.

```sh
cargo build --release --locked
./target/release/rexx -v
```

On Windows, build the launcher, libraries and API service together in PowerShell.

```powershell
cargo build --locked --release -p correxxt -p correxxt-capi -p correxxt-capi-rxapi -p correxxt-rxapi --lib --bin rexx --bin rxapi
.\target\release\rexx.exe -v
```

Keep the commands and libraries together in `target/release`. Building only the launcher
with `cargo install correxxt` leaves it without the library it needs to run a program.
For a system installation, see the [macOS library names](#install-a-source-build)
or [build a Debian package](#debian-package).
To test the build, [run the greeting](#run-a-program) with the executable above.

### The JIT (unstable)

The optional just-in-time compiler uses Cranelift to translate frequently executed loops to
machine code. Compilation starts only after thousands of passes, so a short run may never use it.
The feature requires Rust 1.98 or later and can change in any release. To try it, rebuild on
Linux x86-64, macOS on Apple silicon or Windows x64 with `--features correxxt/jit` added to
the build command.

```sh
cargo build --release --locked --features correxxt/jit
```

On 32-bit x86 the feature builds but Cranelift has no backend for the target.
The interpreter runs the loops as it would with the feature off. On supported targets,
check that both builds give the same results before you [measure performance](design/performance.md).
A change in a program's specified output is a defect.

## Install a source build

On Windows, keep `rexx.exe`, `rexx.dll`, `rexxapi.dll` and `rxapi.exe` together.
On macOS, put `rexx` and `rxapi` in the installation's `bin/` directory.
Copy `librexx.dylib` and `librexxapi.dylib` into its `lib/` directory under the names
`librexx.4.dylib` and `librexxapi.4.dylib`.

For native extension development on macOS, add the install-name aliases in Cargo's
output directory. Use `target/debug` for a debug build.

```sh
cd target/release
ln -sf librexx.dylib librexx.4.dylib
ln -sf librexxapi.dylib librexxapi.4.dylib
```

### Debian package

[cargo-deb](https://github.com/kornelski/cargo-deb) builds a `.deb`. Installing it **replaces** the `oorexx` package.
Run these commands from the repository root.

```sh
cargo install cargo-deb --locked
python3 scripts/third_party_notices.py
cargo deb -p correxxt
scripts/split-debian-package.sh target/debian/correxxt_*.deb target/debian
sudo apt install ./target/debian/correxxt_*.deb
```

The [runtime package](downloads.md#debian-package-download) installs the commands under
`/usr/bin` and the libraries `librexx.so.4` and `librexxapi.so.4` under `/usr/lib`.
The `[package.metadata.deb]` table in [the manifest](../src/correxxt/Cargo.toml) lists
the files. The split script moves the stripped libraries to their versioned names and
puts the headers and linker symlinks in `correxxt-dev`. To build a native host, install
[the matching development package](embedding.md#debian-sdk).
