# Release downloads

Choose a package from [Releases](https://github.com/antiguru/correxxt/releases).
If there is no release for your system, [build from source](running.md#from-source).
The table uses `vX.Y.Z` for the release tag. Download the checksums from the same
release and follow the instructions for [Linux or macOS](#linux-and-macos-archives),
[Windows](#windows-archive-powershell) or [Debian and Ubuntu](#debian-package-download).

| System | File to download |
| --- | --- |
| Linux x86-64 | `correxxt-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Linux 32-bit x86 | `correxxt-vX.Y.Z-i686-unknown-linux-gnu.tar.gz` |
| macOS on Apple silicon (tested on macOS 15) | `correxxt-vX.Y.Z-aarch64-apple-darwin.tar.gz` |
| Windows x64 | `correxxt-vX.Y.Z-x86_64-pc-windows-msvc.zip` |
| Debian/Ubuntu x86-64 (system install) | `correxxt_*_amd64.deb` |
| Debian/Ubuntu x86-64 (optional C/C++ SDK) | `correxxt-dev_*_amd64.deb` (in addition to the runtime above) |

Check the [system requirements](platforms.md#supported-systems) before downloading.
The archives can coexist with an ooRexx installation. Keep the whole directory together
and invoke the executable by its full path. The Debian package installs into system
directories and **replaces** an installed `oorexx` package.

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

Run trusted programs only. Local programs have the permissions of the interpreter process.
Use [operating system isolation](../SECURITY.md) for untrusted code. For separate queue
and registration services, set [`REXX_API_DIR`](runtime.md#shared-queues-and-registrations)
to a private directory per installation.

## Linux and macOS archives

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

The macOS release job tests an Actions artifact. It does not cover the quarantine
and approval steps for a download in a browser.

After verification, extract the archive and run the executable.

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

## Windows archive (PowerShell)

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

## Debian package download

In a new directory containing only the chosen `correxxt_*_amd64.deb` and its
release's `SHA256SUMS`, verify the download and install the main package.
This replaces ooRexx if it is installed.

```sh
sha256sum --ignore-missing -c SHA256SUMS && sudo apt install ./correxxt_*_amd64.deb
```

For native C or C++ development, also download `correxxt-dev_*_amd64.deb` from
the same release. The main package is sufficient to run Rexx programs; the
development package supplies the SDK and depends on the exact Debian package
version of the runtime. In a new directory containing both packages and the
release's `SHA256SUMS`, verify each file and install them together. Substitute
the full Debian package version from the filenames (including the package
revision, such as `-1`).

```sh
version=0.1.0-1
runtime="correxxt_${version}_amd64.deb"
dev="correxxt-dev_${version}_amd64.deb"
grep -F "  $runtime" SHA256SUMS | sha256sum -c - &&
    grep -F "  $dev" SHA256SUMS | sha256sum -c - &&
    sudo apt install "./$runtime" "./$dev"
```

See the [Debian SDK quickstart](embedding.md#debian-sdk) for a native host
example. You do not need the debug symbols package for the SDK.

Check the installed interpreter with the same greeting as in the archives.

```sh
/usr/bin/rexx -v
/usr/bin/rexx -e "say 2 + 2"
printf '%s\n' 'parse arg name' "say 'Hello,' name" > hello.rex
/usr/bin/rexx hello.rex Ada
```
