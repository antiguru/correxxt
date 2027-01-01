# Implementation limits

The [specification](../spec/src/introduction.md) leaves some limits and times open: it says that a
limit exists and what happens there, and calls its value *not specified*. This page lists the values
that correxxt uses today. They are tuned for speed and memory, so any release may change them, and
[what stays the same between releases](user-guide.md#what-stays-the-same-between-releases) does not
cover them. A limit that the specification gives as a number, such as the 65,535 arguments of a
call, is a promise and is not listed here.

## Threads and their stacks

| What | Value |
|---|---|
| time an activity runs before another gets its turn (the scheduling slice) | 24 ms |
| stack of the interpreter's own thread | 192 MiB, of which 32 MiB are kept free |
| stack of each further thread | 64 MiB, of which 2 MiB are kept free |
| stack of a host's thread that runs a program through `RexxStart` or calls the interpreter | the host's own, of which a quarter is kept free |

Each blocked call into a native library takes one of the further threads, and so does each thread
that runs the other activities meanwhile. The stacks take address space, not memory, until they are
used. Under `ulimit -v`, or on a 32-bit platform, they decide how many calls can block at once:
under `ulimit -v 8000000` on x86-64 Linux, 110 calls did and 120 did not, where some raised
`SYNTAX 48.1`.

## Waits and callbacks

| What | 64-bit | 32-bit | Specified in |
|---|---|---|---|
| waits inside a nested construct that get a thread at a time | 256 | 4 | [Deviation 14](../spec/src/deviations.md#14-a-nested-wait-once-no-thread-is-left-for-the-others) |
| callbacks of native calls under way at a time | 128 | 2 | [Deviation 235](../spec/src/deviations.md#235-a-blocked-native-call-runs-the-others-after-a-slice-and-a-callbacks-may-return-late) |
| callbacks under way beyond which a call made by a callback is served by the thread that waits for the callback | 256 | 4 | Deviation 235 |

On Linux a limit on the address space lowers all three. The waits then get the threads whose stacks
fit in a quarter of it, one for each 256 MiB, and half as many callbacks are under way, about one for
each 512 MiB.

| What | Value | Specified in |
|---|---|---|
| time after which a callback that is held back begins though none under way has returned | 1 second | Deviation 235 |
| time a wait that another process may end goes on, with nothing else left to run, before a line on standard error says so | 5 seconds | Deviation 14 |
| time the delivery of a trace line that holds a guard keeps ready activities from running before it is refused | 250 scheduling slices, 6 seconds | [Locks](../spec/src/concurrency/locks.md) |

## Output and memory

| What | Value | Specified in |
|---|---|---|
| time a write to the program's own standard output or standard error waits for room before the other activities run | 10 to 20 ms | [Deviation 16](../spec/src/deviations.md#16-blocking-operations-hold-every-activity) |
| output to a pipe or a file that is buffered before it is handed over | 64 KiB | [Deviation 40](../spec/src/deviations.md#40-buffered-standard-output) |
| step by which a run may pass `REXX_HEAP_LIMIT` before `SYNTAX 5.0` is raised | a sixteenth of the limit, at least 64 KiB | [Invocation](../spec/src/environment/invocation.md) |
