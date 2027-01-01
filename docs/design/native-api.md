# The native API

A [C host](../embedding.md#the-sdk-example) links the interpreter libraries so it can
start a Rexx program. An extension makes the opposite call across the same boundary.
The interpreter hands it a table of functions when it calls a routine or method, so the
extension can call back without linking the interpreter. This lets an extension built
against ooRexx's public headers load unchanged.

The [C and C++ reference](https://antiguru.github.io/correxxt/capi/) describes the calls
available to the host and the extension. Both use the declarations in [`include/`](../../include).
The same host source can compile against correxxt or the corresponding ooRexx headers.
The [compatibility promise](../compatibility.md#native-extensions) also covers extensions
built against earlier interface versions.

## D5. Native handles

correxxt must preserve the names, signatures and interface layouts of the pinned ooRexx
public API. A `RexxObjectPtr` is an opaque handle. The interpreter must keep the object
reachable while a native reference table holds it. Keeping a copy of the handle alone
does not keep the object alive after the table releases it.

A heap reference must resolve only to its original live object in the issuing interpreter.
Reusing a slot must not make the reference name a different object
([Deviation 95](../../spec/src/deviations.md#95-a-native-handle-used-after-its-object-is-collected)).
A handle that encodes a value directly carries that value across instances
([Deviation 85](../../spec/src/deviations.md#85-environment-per-interpreter)).
The [handle representation](#handles-and-lifetimes) depends on the target's pointer width.

**32-bit stale handles.** For a numbered handle on a 32-bit target, the isolation guarantees
apply while the issuing interpreter holds the handle's number. The process reserves each such number to one
interpreter at a time. A retained handle whose number is still held therefore cannot name
an object in another interpreter, as checked by
[`kept_alike.cpp`](../../src/correxxt/tests/classic_api/kept_alike.cpp) on both pointer widths.
After the issuer returns the number, for example on collection or interpreter termination,
another interpreter may acquire it. A stale handle can then name a different object.
Using such a stale numbered handle is outside the
native API contract.

## The headers

`include/` holds the header set an extension or embedder compiles against (`spec/src/native/header.md`
states what it declares). Each file is hand-written text around sections between `BEGIN GENERATED`
and `END GENERATED` lines, which `src/api/src/header.rs` renders from the `#[repr(C)]`
definitions in `src/api/src/layout.rs` and `src/abi/src/layout.rs`, the export declarations in
`src/abi/src/exports.rs`, and the constants, so a Rust definition changes the header. The headers of the platform sit under `include/platform/<platform>/`,
`unix` and `windows`. The `headers_are_current` test of `correxxt-api` checks every file, and
`REXX_HEADERS_REFRESH=1` writes the generated sections. The ABI dump (`tests/abi_dump.rs`) compiles
a program against the headers and measures each offset and size against the Rust layout. The tests
that compile this repository's own native code build against `include/`, not against ooRexx's
headers.

## Where it lives

* `src/api/src/ffi.rs`: the inbound boundary. The context interface tables and the conversion of
  a caller's pointer into a validated handle.
* `src/api/src/load.rs`: the outbound boundary. Opening a library (`libloading`), finding symbols,
  calling through them.
* `src/capi/src/exports.rs`, `src/capi/src/rexxapi_exports.rs`, `src/capi-rxapi/src/exports.rs`: the
  exported `extern "C"` names, each a shim over safe code in `correxxt`.

These modules, with the others listed in `src/core/tests/unsafe_sites.rs`, are the only ones
allowed `unsafe`. Everything past them operates on handles in safe Rust.

## Contexts

The public structs (`RexxInstance`, `RexxThreadContext`, `RexxMethodContext`, `RexxCallContext`,
the exit context) are each the first field of a private `#[repr(C)]` struct whose second field
points back to the owner, as in ooRexx; a cast recovers the owner. The interface tables are
statics of `unsafe extern "C" fn` slots.

* Each activity has its own thread context and native-handle stack; each native activation has its
  own method or call context.
* An interpreter has one `RexxInstance`, which every activity's thread context links: the main
  program's, one that `REPLY` or `start` makes, and an attached thread's. It sits in a block with
  its owner record and is never freed, so an extension may keep the pointer past `Terminate`. Its
  members act on the interpreter from any thread: `Halt` and `SetTrace` post a request for the whole
  interpreter through its inbox, and `GetApplicationData` reads the shared block.
* The thread context of the activity that loaded a library outlives that activity, because
  libraries keep it.
* An interpreter keeps some memory for the rest of the process, because an extension may call
  through its instance or a thread context after it has ended. Every interpreter keeps its
  `RexxInstance` and the owner beside it. Once the main activity has made a native call or run a
  package hook, the interpreter also keeps that activity's thread context and what the context
  holds: its copy of the thread interface table, the requester (a handle on the baton and on the
  inbox) and anything left in the inbox when the interpreter ended. Nothing is posted to the inbox
  after the end. Each thread context `AttachThread` builds is kept too, because an extension may
  still call through it after its thread detached or the interpreter ended. A detached context goes
  on the instance's free list for the next `AttachThread`, so an instance keeps no more of them
  than the most threads it had attached at once. Classic `RexxStart` makes an interpreter for each
  run, so a process that calls it again and again keeps an instance for each run, and a thread
  context with what it holds for each run whose program loads a native library and calls into it.
  That memory grows without bound in such a process.
* A callback from a thread other than the one running that activity's native call raises
  `Error_Execution_invalid_thread`.
* A callback made while the interpreter's baton is held elsewhere takes the baton, or is run on
  its behalf by a pinned holder (see `architecture.md`, Concurrency).

## Handles and lifetimes

* `RexxObjectPtr` is an opaque handle registered in the calling native activation's local
  reference table, not an address. The table is released when the activation ends.
* A local handle that outlives its activation names its object from any later callback on the
  same interpreter for as long as the object lives, as an ooRexx pointer does: extensions such
  as ooSQLite cache handles in their own structures and keep the object alive through an
  object variable. Registering a heap object as a local marks it lent (`Object::lent`, never
  cleared); a handle no table holds resolves by decoding its bits to the heap reference and
  answering the object if it is live and lent on this interpreter's heap. The flag costs no
  memory (`Object` is 88 bytes with and without it). Registering costs one slot lookup and write
  for each heap object, usually one just allocated: on a call-heavy benchmark (20,000 calls each
  handing out 9 heap objects) cachegrind measured 0.5% more instructions and 0.1% more L1 data
  misses than before handles outlived their call, where a side table of every lent handle cost
  2.8% and 84%. Heap slots carry a generation that moves on when a slot is reused, so a handle to a
  freed object is a lookup miss (Deviation 95) and never names the slot's next occupant. A handle that
  carries its value (a small integer, a string of at most 7 bytes, `.nil`) resolves by decoding
  its bits, which must be exactly those the value encodes to. The handle alone does not keep its
  object alive. The interpreter-owned directories returned by `GetLocalEnvironment` and
  `GetGlobalEnvironment` are recorded the same way and live as long as the interpreter.
* `True()` and `False()` are the handles of `.true` and `.false`. A result the API converts from
  `logical_t`, and the answer of a built-in method that the specification says answers true or
  false, is one of those two handles, so an extension may compare it to them by handle. A built-in
  that answers `1` or `0` as numbers (`RegularExpression~match`, say) and Rexx code that does
  `return 1` answer numbers, as on ooRexx.
* A handle is derived from the object reference, so the same object has the same handle in every
  table of one interpreter. On a 64-bit target the handle's address is the reference's bits,
  mixed with the interpreter's key for a heap object (below). On
  a 32-bit target a carried value whose reference fits in 31 bits is carried in the address, and
  every heap object, with every other value, is given a number from one numbering that every
  interpreter of the process shares (`handles::NUMBERING`, keyed by the handle space and the
  reference). A number is held while any table of the
  interpreter holds the reference, released handles included, or the interpreter keeps the
  handle for later callbacks, and is given back when the last holder lets it go; an interpreter
  that ends gives back every number it still holds. Each interpreter hands its numbers out in a
  turn of its own, which starts where its handle key puts it (below), wraps at 2^31 and skips
  the numbers any interpreter holds. The issuer does not reuse a returned number until its
  turn reaches that number again. Another interpreter can acquire it once its own turn reaches
  it, even before the issuer wraps. The space grows with the
  handles in use, not with the handles ever made. Two handles to one object agree while either
  resolves; one that no longer resolves may differ from a fresh handle to the object. A kept
  handle resolves on a 32-bit target as on a 64-bit one: a carried value by decoding it, and a
  heap object's number because registering a lent object holds its number in the
  interpreter's borrowed handles until a collection finds the object gone. A value carried in a
  handle never dies, so a kept handle to one whose
  bits a 32-bit address cannot carry (an integer that is negative or 2^29 or more, a string of 4
  to 7 bytes, or of 3 whose third byte is not ASCII) is not held: its number is given back with
  its call, and the kept handle misses unless the number is reused. While the issuing
  interpreter holds a heap object's number, a handle to it names nothing in another, even if
  their heaps are laid out alike (`kept_handles_of_instances_laid_out_alike_name_nothing_in_each_other`,
  which runs on both 32- and 64-bit targets). The price is paid on 32-bit targets only: each heap
  object handed to native code takes the process's lock and an entry in the numbering, and each
  lent one an entry in the interpreter's borrowed handles too, until a collection finds it gone.
* `RequestGlobalReference` holds an object in a separate table until `ReleaseGlobalReference`.
  Each request adds a hold and each release drops one, so an object requested twice stays held
  until it has been released twice.
* Memory lent to a native call (a `CSTRING` argument, `BufferData`, `MutableBufferData`) stays
  valid until that call completes. A buffer that grows during the call gets new storage, and the
  old stays alive until the call returns.
* On 64-bit targets the interpreter mixes a heap reference's bits with its own key
  (`handles::instance_key`, splitmix64 of a per-process random base and a counter, tag bits
  clear), so instances whose heaps are laid out alike still make different handles for their
  objects: another instance's handle decodes here to a random slot and a random 30-bit
  generation, which name a lent object only where the slot is in the heap and the generation is
  its own, a chance below one in 2^30 for each lookup. Under the simulation mode the key comes from the run's seed and
  an ordinal, and each simulated interpreter reserves its key while it runs (`sim::LiveKey`): no
  two simulated interpreters running in one process at once hold the same key. A run takes the
  least ordinal whose key is free and records it in the trace header (`ordinal=N`) when it is not
  0. A replay needs exactly its recording's key, of the recorded ordinal or else of 0; if a
  running simulated interpreter holds that key (the recording itself, or another replay of the
  same trace), the replay is refused before it starts (`rexx` status 2) rather than given
  another, so a replay that runs hands out its recording's handles. On a 32-bit target the key
  picks where the interpreter's turn of numbers starts, so a replay hands out its recording's
  handles where no other interpreter of the process holds those numbers. A child `rexx` takes a key of
  its own. A handle that carries its value is not keyed,
  and is the same value in every instance. Because carried values decode without a table, an
  address that is no handle can read as one (Deviation 95): an address that is 2 mod 4 reads as
  an integer, and one in 16 of 16-byte-aligned addresses (low byte `0x20`) as a 7-byte string.
  That is the price of keeping ooSQLite's cached small integers and short strings working. Each instance
  has its own `.environment` and `.local`.

## Calling a native method or routine

The `RexxMethodN` and `RexxRoutineN` macros generate a stub that correxxt calls twice: first with
no arguments, and the stub returns its signature (return type, then parameter types); then with an
argument array converted from Rexx values per that signature, the result written into element 0.
The signature call touches no argument. An absent required argument raises 88.901; one that does
not convert raises the conversion's 88.9xx error. A signature with a type code the table does not
know raises 93.968 (40.918 for a routine).

Raising and throwing differ, as in ooRexx:

* `RaiseException*` and `RaiseCondition` record the condition and return to the extension, which
  runs on; the condition is raised when the native call returns, and the call's result is still
  delivered. `ThrowObject` records its condition and returns in the same way; the condition is
  thrown when the call returns.
* `ThrowException*`, `ThrowCondition` and `Throw` unwind out of the extension's frames (running
  its destructors), as `LoadLibrary` and `RegisterLibrary` do when a package hook they run
  throws. These slots, `ThrowObject` and the call into an extension are `extern "C-unwind"`, and
  the call boundary catches only that unwind. An extension linked with a static `libgcc`, or one
  that swallows the unwind in `catch (...)`, aborts where ooRexx's would continue (a Deviation).
* Every other slot is `extern "C"`, so a Rust panic there aborts.

## Loading libraries

* A library name becomes the host's file name for it (`lib<name>.so`, `lib<name>.dylib` on macOS,
  `<name>.dll` on Windows), tried in this order (`dlopen_by_name` in `src/api/src/load.rs`): in
  each directory `LD_LIBRARY_PATH` named when the interpreter started, as the bare name the loader
  resolves, in the interpreter's current directory, and on Unix under `/usr/lib`. So a copy in the
  current directory loads where the loader finds none.
* The package entry is the exported `RexxGetPackage`. A `requiredVersion` above the interpreter's
  raises 98.982. Routines and methods are registered from its tables; its `loader` hook runs after
  registration, and `unloader` hooks run at termination in the order of
  `place_at_end`, which is ooRexx's with up to 16 libraries.
* A library is loaded for the process: the instances live at one time share one load of each
  file, its `loader` runs at the first, and the last instance to be terminated runs each
  library's `unloader` and closes it. A library whose `loader` another thread still runs when
  that walk reaches it is left to the instance it loads for, and that termination neither
  unloads nor closes it. An instance created after that
  runs the `loader` again (`r[native.loading.shared]`, `r[native.loading.unload]`,
  `r[native.loading.again]`).
* `libraries.rs` keeps that round process-wide. A load of a library whose `loader` another thread
  is running waits for it, with the interpreter's baton vacated as for an external call, so that
  loader may call into the waiting instance. A load of another library does not wait. An instance
  is created only once the last round's unloaders have returned, and the last instance counts as
  live until then, so an instance an unloader creates shares its libraries. Libraries an unloader
  loads are walked in the same termination. A thread never waits for a hook running on itself or
  on a thread that created its instance (`RexxCreateInterpreter` hands the new instance's thread
  that lineage), so a hook that creates an instance or loads a library does not wait for itself.
  Each wait is recorded with the thread's lineage, and a wait that would close a cycle of such
  waits is not made: the load finds the library loaded, or the instance joins the round being
  unloaded, as ooRexx, which makes neither wait, behaves.
* A `loader` or `unloader` runs with its instance's baton vacated, as an external call does
  (`r[native.loading.reentrant]`). A thread the hook waits for may then call into that instance,
  and so may a loader that another of the hook's loads waits for, so a wait between instances
  never runs through a baton a hook holds. A load through the instance whose `loader` another
  thread runs waits for it as a load through another instance does. The loader's guard is
  released before the baton is taken back, because such a load may hold a lend above the
  vacancy.
* A closed library is never unmapped: an attached thread, or a thread the library started, may still
  be returning into its code when the last instance ends (`r[native.loading.static]`). A later load
  by name finds the copy already mapped. A thread inside a native call is counted in its library
  until the call returns.
* A `::REQUIRES ... LIBRARY` naming a missing library is 98.903 before the first clause; an
  `EXTERNAL` naming a missing entry is 90.998 for a method and 90.999 for a routine;
  `Package~loadLibrary` answers 1 or 0; a missing library through `.Object~package~loadLibrary`
  is 98.984.
* `rxmath`, `rxregexp`, `rxunixsys` and `rxsock` are answered by Rust internal packages before any
  `dlopen` (see `extensions.md`).
* The classic registration API (`RexxRegisterFunctionDll` and friends) goes through the API
  service (see `rxapi.md`); classic handlers are resolved through it and kept once found.

## Embedding

* `librexx.so.4` exports the interpreter's entry points (`RexxCreateInterpreter`, `RexxStart`,
  `RexxTranslateProgram`, `RexxVariablePool`, `RexxSetHalt`, `RexxSetTrace` and the rest of
  `rexx.h`'s) and also the classic API's names. It owns all API client state.
* `librexxapi.so.4` exports the classic queue, registration, macrospace and memory names and
  forwards each to `librexx.so.4`, which it names as `NEEDED` and finds through a `$ORIGIN` rpath.
* On macOS the two are `librexx.4.dylib` and `librexxapi.4.dylib`, with install names under
  `@rpath`; `librexxapi` records `@loader_path/librexx.4.dylib` as a load command and opens it by
  that path. `src/names/src/lib.rs` holds the names of each host.
* On Windows, `rexxapi.dll` forwards to `rexx.dll` in its own directory.
* The `rexx` executable loads its companion interpreter library and calls a private,
  versioned CLI entry. A native extension's C API calls then share the CLI's process-local
  registrations and interpreter state. The launcher looks beside itself and, on Unix,
  also supports the installed `bin/` and `lib/` layout. The launcher verifies the build identity
  before loading a companion. Cargo's unversioned library name works for running the CLI.
  On macOS, create the versioned aliases before using extensions linked against the development
  libraries (`README.md`). In-process Rust test hosts still export their own
  C entry points for tests that invoke the interpreter directly.
* `RexxStart` runs a program with the classic system exits on the calling thread
  (`run_program_here`). Its main activity stays there: it runs as a pinned one, so its waits have a
  pool thread run the other activities, and none of them holds the host's thread with a call that
  blocks. The program has the host's stack, less a quarter's reserve, where a program of the `rexx`
  command has a thread with `INTERPRETER_STACK_BYTES`. Rexx calls and `INTERPRET` take no part of
  that stack, but sort comparators, conversions such as `makeString`, operator methods and callbacks
  do: on 8 MiB, a sort called again from its own compare method raises 11.1 after about 850 levels.
  Other threads can halt or trace the run. `RexxCreateInterpreter` makes an instance; several may
  exist in one process, each isolated. `AttachThread` joins a foreign thread to an instance (see
  Attached threads), and `AddCommandEnvironment` registers a command handler for it.
  On Unix, continuation of the interpreter after a fork is supported only through the
  interpreter's own SysFork, subject to its restrictions. After a host fork, the child makes
  its own instance; inherited live instance and context behavior is unspecified. As a
  defensive implementation measure, explicit embedding contexts are bound to the creating
  process and inherited entry is refused. CLI SysFork native contexts are not bound to
  the parent's generation.
* An embedding instance's root owns a native base frame, not a Rexx program or activation.
  The context and its local references remain valid between the host's callbacks; a guest
  routine/program runs above that frame and owns its own outermost stream table. The root has
  no clause to halt or trace and contributes no Rexx level to a condition's traceback.
  On the instance's waiting thread, that native frame's vacancy remains in flight until
  Terminate. Each host API member opens a lexical native entry (a Room) for the base. An
  independently owned root admission token retains its C string and buffer copies and its
  recorded conditions between those entries. The room borrows those fields under the baton;
  its entry, activation and pool borrow end before its baton and admission count are given up.
  A lone recall of the idle root can claim the vacancy on the host's thread; other recalls and
  started activities use the existing vacancy server. Terminate closes callback admission,
  waits for the last full Room to leave, then takes back the vacancy and clears the root's
  copies once. It ends the native base and reports any outstanding refusal. Neither references
  nor copies of this frame are released before the admitted callbacks have finished.
* A program run through `RexxStart` or `RexxCreateInterpreter` is marked as run by an outside host,
  which turns off the refusal of waits nothing can end (see `architecture.md`, Concurrency). The
  `rexx` executable and the in-process test harnesses do not set the mark.
* `hostemu` and `orxncurses` are built unmodified against these two libraries by
  `scripts/build-extensions.sh` and run without ooRexx's libraries on the search path. The name
  `hostemu` is that of correxxt's own library, so the tests load the built one under another name.

## Attached threads

`AttachThread` answers a thread that runs a native call of the interpreter with that call's context,
and a thread already attached with its context again, counted. Any other thread gets an attached
activity of its own. Its context is built without the baton and put on the instance's pending list,
and the interpreter files the activity, a scheduler slot with a base native frame for local
references, at the first callback through the context. So an attach answers even while the only
activity runs a native call that waits for the attaching thread.

Each callback through an attached context opens an entry on the attached thread's stack for the
length of the member, and the Rexx code it reaches runs there as the running activity, with its own
`.context~thread` number. The last `DetachThread` from the attaching thread ends the activity: its
references, strings and buffers are released, its number is freed, and its context goes on the
instance's free list, which the next `AttachThread` takes from before it builds one. A detach made
inside a callback through the context ends the activity once that callback returns. `DetachThread`,
`HaltThread` and `SetThreadTrace` through the context from another thread return at once and do
nothing (Deviation 177).

An idle attached activity does not hold the program's end, and one running a message does. After
`Terminate`, a callback through an attached context is refused with the member's failure value
(Deviation 176), as is one after the thread detached (Deviation 19). How a callback shares the
interpreter with the other activities is in `architecture.md`, Concurrency.
