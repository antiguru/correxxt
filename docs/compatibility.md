# Compatibility between releases

correxxt follows [semantic versioning](https://semver.org). Before 1.0 a change to the
minor version counts as a major change, as it does in Cargo.
Use the version selector to read the specification for the release you deploy.
The pages for `main` can describe changes that have yet to ship.

## Programs and commands

The [specification](../spec/src/introduction.md) and [deviation list](../spec/src/deviations.md)
at the release tag define the behaviour covered by the compatibility promise.
That includes the documented forms of `rexx` and `rexxc`, including `-u`, and the environment
variables that the specification defines, including `REXX_PATH`.
Details the specification leaves open can change in any release.
[Implementation limits](implementation-limits.md) gives the current values of those limits
and timings.

Keep your Rexx source when you distribute compiled images.
A release can reject an image that another release wrote with `SYNTAX 3.903`.
[Compile it again](running.md#check-or-compile-a-program) with the version that will run it.
Include this step when you test an upgrade.

## Environment variables

[`REXX_UNBUFFERED`, `REXX_HEAP_LIMIT` and `REXX_API_DIR`](runtime.md) keep their meaning
across compatible releases. The variables in the table can change or disappear in any release.
Other `REXX_` variables that neither this page nor the specification names are internal.
Use `rexx -h` to see the options and variables for your installed command.

| Unstable variable | Current meaning |
| --- | --- |
| `REXX_HASH_SEED` | Sets the seed for string hash codes to reproduce `hashCode` values across runs. Supply a decimal integer from 0 through 2⁶⁴ − 1. |
| `REXX_SWITCH_MODE` | Selects a deterministic thread switching mode for tests. |
| `REXX_API_DAEMON` | Names the `rxapi` program to start on Windows. |
| `REXX_API_IDLE_MS` | Sets how many milliseconds `rxapi` waits for its first connection before it stops. |

## Native extensions

The [C API](embedding.md#c-and-c) follows ooRexx's compatibility promise.
The [headers](../include) declare the names in the pinned ooRexx headers.
An extension built against an earlier release's headers loads and runs on a later release.
Following a newer ooRexx can raise the interface versions, but members of earlier versions
keep their positions. The libraries keep the names `librexx.so.4` and `librexxapi.so.4`
until ooRexx changes them.

## Rust applications

Use the `correxxt` crate to [embed the interpreter](embedding.md#rust).
The promise covers the documented host interface with default features:

* Run and translate source with `run_program`, `run_program_named`, `translate_program`
  and `translate_program_with_image`. Use `Invocation`, `ProgramInput`, `StartType`,
  `Sinks`, `join_command_line` and `parse_heap_limit` to supply inputs, output and
  resource limits. Read an `Outcome`'s exit code, result, error and output streams,
  or make an outcome for a run a host has ended itself. The documented deadline
  and loud-refusal exit codes, heap-limit and unbuffered environment settings
  keep their meaning.
* Install signal handlers or flush C output explicitly with `install_signal_handlers`
  and `flush_c_streams`.
* Use the synchronous `session::Session` interface, its values, object handles,
  conditions and documented Rust routine and method adapters. The
  [Rust embedding guide](embedding.md#rust) describes supported registration
  and native extension interfaces, including the Rust attributes that implement them.

See the [Rust API documentation](https://antiguru.github.io/correxxt/api/) for the types
and their operations. The separate C API compatibility promise above is unchanged.
An implementation item made public so a repository crate or binary can call it is not
by that fact part of the host interface. C and JavaScript implementation bridges,
raw image helpers, diagnostics, test and simulation interfaces, non-default feature
additions and interpreter implementation crates can change in any release.
