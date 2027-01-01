# Output, memory and shared queues

## Output

When a program writes to a file or a pipe, correxxt normally buffers standard output.
An error can therefore appear before an earlier greeting in a combined log.
Run `rexx -u hello.rex Ada` or set `REXX_UNBUFFERED=1` to disable buffering on both streams.
For a [comparison with ooRexx](migration.md#compare-the-two-runs), capture the two streams
separately so that [buffering](../spec/src/deviations.md#40-buffered-standard-output)
does not affect the result.

## Memory and nesting

Set `REXX_HEAP_LIMIT` to bound the memory that program objects hold.
For example, `64M` sets a limit of 64 MiB for strings, buffers, collection slots and other
object storage. An allocation that takes the program over the limit can raise `SYNTAX 5.0`.
Interpreter stacks, translated programs and other process allocations fall outside this
[limit](../spec/src/environment/invocation.md#the-forms-and-the-option-words), so use an
[operating system limit](developing.md#memory-cap) to bound the whole process.

A deeply nested program can reach a separate limit even when its objects take little space.
correxxt counts active calls and nested `INTERPRET` texts together.
It raises [`SYNTAX 11.1`](../spec/src/expressions/index.md#nesting) at a depth limit of
100,000 or earlier if it runs out of control stack space.
[Implementation limits](implementation-limits.md) gives the current stack sizes and the
amount by which a program can exceed the heap limit before the check.

## Shared queues and registrations

The first request for a shared queue, registration or macro starts the `rxapi` service on
demand. Programs that use the same service can exchange data through a named queue.
The service uses its own protocol, so a correxxt program cannot read a queue from ooRexx's
daemon. If two correxxt programs cannot see the same queue, check the service directory
and the [protocol version](design/rxapi.md#the-service-process) on both sides.

Set `REXX_API_DIR` to give a group of programs a private service. On Unix, choose a short
path so the socket name fits, and use a directory that you own and that grants no access
to anyone else. In a fresh Unix shell, use `mktemp` to create a directory with mode `0700`.
Use the same value in every process that should share the test's queues.

```sh
REXX_API_DIR=$(mktemp -d) && export REXX_API_DIR
```

If `mktemp` fails, stop here because an empty value selects the default service directory. If you supply an unusable directory,
correxxt [refuses it](../spec/src/deviations.md#86-the-api-daemon) and the first request
reports the reason on standard error. It makes no second attempt in a different directory.
After the test, run `rxapi --stop` with the same setting to stop that service before
removing the directory and unsetting `REXX_API_DIR`.

### Hosts with raised privileges

On Unix, a program running with raised privileges cannot use a service chosen by its
caller. On Linux this includes set-user-ID and set-group-ID programs and programs with
file capabilities. Registrations return `1004` when the service is unavailable.
The host must still set a trusted working directory, `PATH` and `REXX_PATH` before running
Rexx, since those locations control the search for commands, routines and required files.

On macOS, a process whose real and effective IDs differ gets no service.
A host that root started and that dropped to another user can use a service once its IDs
match, as can a set-user-ID host that set its real IDs to its effective ones.
In these cases the interpreter starts its installation's `rxapi` in a fixed service directory
named `/tmp/correxxt-` followed by the user number.
[Deviation 310](../spec/src/deviations.md#310-no-service-for-a-program-with-raised-rights)
explains why it ignores `REXX_API_DIR`, `XDG_RUNTIME_DIR`, `TMPDIR` and `PATH` for that choice.
