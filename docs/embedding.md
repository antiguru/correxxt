# Embedding correxxt

A host program can run Rexx and use the result directly. In the
[command-line example](running.md#run-a-program), `SAY` writes the greeting to standard output.
Here `RETURN` gives the greeting to the host, which decides what to print.
Choose the [Rust crate](#rust) for a Rust application or the [native API](#c-and-c)
for a C or C++ host that uses the ooRexx interface.

## Rust

Use the `correxxt` crate's `run_program` to run source text on a fresh interpreter.
An `Invocation` supplies the argument, input and working directory.
The `Outcome` keeps the return value, output streams, exit code and error separate.
The [Rust API reference](https://antiguru.github.io/correxxt/api/) includes a runnable
example that checks both what the program prints and what it returns.

## C and C++

The SDK supplies the headers and libraries for a native host.
You can [use an unpacked archive](#sdk-from-a-release-archive) or
[install the Debian development package](#debian-sdk).
Both routes use the same pair of files from [`docs/sdk/`](sdk).
The release checks build the example against each distribution.

### The SDK example

Save the following as `host.c`. The host calls `RexxStart` with one argument, the three
bytes of `Ada`. It checks the status and result pointer before printing the returned bytes.
The host then frees the result with `RexxFreeMemory`.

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

Save `host.rex` beside it.

```rexx
parse arg name
return 'Hello,' name
```

[Run the Rexx part in the playground](https://antiguru.github.io/correxxt/playground/#program=say%20hello%28%27Ada%27%29%0Aexit%0A%0Ahello%3A%0A%20%20parse%20arg%20name%0A%20%20return%20%27Hello%2C%27%20name).
The playground uses a Rexx caller to pass `Ada` and print the result.
Try changing `RETURN` to return a different greeting. To exercise `RexxStart` itself,
compile the C host locally.

Build and run the host from the directory containing both files so that `RexxStart` finds
`host.rex`. Each set of commands below should print `Hello, Ada`.
A C++ host can include `<oorexxapi.h>` and link the same libraries with a C++ compiler.
The [C and C++ reference](https://antiguru.github.io/correxxt/capi/) documents both interfaces.

## SDK from a release archive

Set `SDK` to the absolute path of the unpacked archive, replacing the example paths below.
The headers live in `include/` on every platform. Linux and macOS load shared libraries
from `lib/`. On Windows, the linker uses the MSVC import libraries in `lib/` and the
running program needs the DLLs in `bin/`.

### Linux and macOS

```sh
SDK=$HOME/correxxt-v0.1.0-x86_64-unknown-linux-gnu
cc host.c -o host -I "$SDK/include" -L "$SDK/lib" -lrexx -lrexxapi \
    -Wl,-rpath,"$SDK/lib"
./host
```

The linker records the archive's library directory in the executable.
If you move the host to another machine, use the path the libraries will have there.
Without `-Wl,-rpath`, set `LD_LIBRARY_PATH` on Linux or `DYLD_LIBRARY_PATH` on macOS
to that directory when you run the host.
An installed ooRexx can supply libraries with the same names, such as `librexx.so.4`,
so check the paths with `ldd ./host` on Linux or `DYLD_PRINT_LIBRARIES=1 ./host` on macOS.

### Windows

In a Developer Command Prompt for Visual Studio, build the host with `cl`.
Put the archive's `bin` directory first on `PATH` for that session.
Windows also searches beside `host.exe`, so check for stale DLLs there.
To distribute the host with its libraries, copy the DLLs from `bin` beside the executable.

```bat
set SDK=%USERPROFILE%\correxxt-v0.1.0-x86_64-pc-windows-msvc
cl /nologo host.c /I "%SDK%\include" "%SDK%\lib\rexx.lib" ^
    "%SDK%\lib\rexxapi.lib"
set PATH=%SDK%\bin;%PATH%
host.exe
```

## Debian SDK

Download `correxxt` and `correxxt-dev` from the same release and follow the
[checksum and installation instructions](../README.md#debian-package-download).
The runtime **replaces the `oorexx` package**, which includes its own SDK.
The development package requires the exact Debian version of the runtime, including its
package revision. If you built an older, unsplit package locally, first reinstall the new
runtime with `apt install --reinstall` and its local filename.

The runtime contains the versioned shared libraries. The development package adds the
headers under `/usr/include` and the linker symlinks in `/usr/lib`.
Removing it leaves the runtime and already linked programs usable.
With both packages installed, build the [example](#the-sdk-example) without any additional
search paths.

```sh
sudo apt install gcc g++ libc6-dev
cc host.c -o host -lrexx -lrexxapi
./host
```

## More than one interpreter

Each interpreter owns its objects and its `.environment`.
Keep a native handle with the instance that created it.
The [handle lifetime rules](design/native-api.md#handles-and-lifetimes) also limit how long
a reference survives within an instance. If your host calls Rexx from several threads, see
[attached threads](design/native-api.md#attached-threads).

On Unix a host can fork while other threads run Rexx and run programs in the child.
The interpreter manages its own threads, but a lock held by a host thread at the fork can
stay locked in the child, including a lock inside the C library.
A fork can also wait while a program finishes flushing a C stream.
On Linux, if the pipe is full, the fork can wait until the reader consumes data.
