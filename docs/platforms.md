# Platforms and packages

The [download list](downloads.md) names the archive for each
operating system and processor. Pick the build that matches the machine where you will run
the program. Then check the dependencies below, especially if you use packages that came
with an ooRexx installation. A program can depend on a file even when it never calls a
routine from it, since `::REQUIRES` loads the file at startup.

## Supported systems

| System and download | What the project tests |
| --- | --- |
| Linux x86-64 archive or Debian package | The full project suite on pull requests. The nightly comparison runs ooTest and the program corpus on both interpreters. |
| Linux 32-bit x86 archive | Selected tests on pull requests and the full standalone profile on `main`. |
| macOS archive for Apple silicon | Nightly tests on macOS 15 and a comparison of the program corpus with ooRexx. |
| Windows x64 ZIP | API library tests, interpreter smoke tests and a comparison of the program corpus with ooRexx. |

The [release workflow](../.github/workflows/release.yml) builds the Linux binaries on
Ubuntu 24.04 and checks that they require at most glibc 2.39. Ubuntu 24.04 and Debian 13
or newer meet that requirement. Debian 12 falls outside the supported range.
The 32-bit archive needs a 32-bit user space or compatible libraries.
Intel macOS and 32-bit Windows are not release targets. macOS versions before 15
are not tested.
On macOS, read the [download notes](downloads.md#linux-and-macos-archives) on Gatekeeper
before running the unsigned archive.

The [conformance summary](https://antiguru.github.io/correxxt/conformance/) reports results
for Linux x86-64. For [macOS](../ci/compare-engines-macos.txt) and
[Windows](../ci/compare-engines-windows.txt), the comparison lists record which programs
may differ and why. Host routines can also vary between systems.
[Continuous integration](ci.md) lists the checks that run on each platform.

## Packages

Check the name in the `::REQUIRES` directive first. For example, a release includes
`socket.cls` and the `rxsock` library, while `oosockets.cls` needs the
[nightly build](developing.md#the-nightly-build).
A file on the search path can take precedence over a [built-in package](design/extensions.md).
Check which copy the program finds before comparing the results.

| Status | Libraries, packages and commands |
| --- | --- |
| Included libraries | `rxmath`, `rxregexp`, `rxsock`, `hostemu` and, on Unix, `rxunixsys` |
| Included network packages | `socket.cls`, `streamsocket.cls`, `mime.cls`, `smtp.cls`, `rxftp.cls` |
| Other included packages | `rxregexp.cls`, `logicalwrapper.cls`, `json.cls`, `yaml.cls`, `csvStream.cls`, `dateparser.cls`, `checksum.cls` |
| [Nightly only](design/experimental.md#nightly-only-packages) | `oosockets` and `oosockets.cls` |
| Install separately | `parser.cls`, `ncurses.cls` |
| Omitted commands | `rexxtry.rex`, `rexxcheck.rex`, `highlight.rex`, `fencedcode.rex` |
| Omitted on Windows | `winsystm.cls`, the `OLEObject` class and ooDialog |

The XML files for `json.cls` and `yaml.cls` live in `share/correxxt/` under the installation
directory. For JSON, look for `json.dtd`, `json.xsd` and `xmlToJson.xsl`.
For YAML, look for `yaml.dtd`, `yaml.xsd` and `xmlToYaml.xsl`.
Programs that look beside the executable in `bin/` need to use the data directory instead.
