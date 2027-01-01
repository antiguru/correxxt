# Architecture

Consider the [greeting routine](https://antiguru.github.io/correxxt/playground/#program=say%20greeting%28%27Ada%27%29%0A%0A%3A%3Aroutine%20greeting%20public%0A%20%20use%20arg%20name%0A%20%20return%20%27Hello%2C%27%20name)
in the playground. Open **IR** to see the instructions for the caller and the routine.
The parser turns each body into a syntax tree, and the compiler translates it into an
intermediate representation (IR) that names the registers holding the values.
The [IR view](#the-ir-view) shows which instructions belong to each Rexx clause.

When the caller evaluates `greeting('Ada')`, the driver saves where the result belongs and
starts a frame for the routine. `RETURN` puts the greeting in a register in the caller's
frame. The driver resumes the caller, which [writes the result](#streams-and-platform)
with `SAY`. Keeping these frames in the [activity](#concurrency) lets the same driver
run a chain of Rexx calls without adding a Rust stack frame for each call.

The [object model](#values-and-the-object-model) constrains what the compiler can do with
those registers. For example, it can store a small integer directly in a handle, but a
program can still send that value a message. The interpreter has to preserve the behaviour
the program can observe, including any side effects of a method call. The
[crate list](#crates) locates the code responsible for each step.

## Parsing

The scanner reads source bytes and reports tokens, including blanks. A blank can change
the parse of an expression, as in `f(x)` and `f (x)`. The first calls a function and the
second concatenates values with a blank. The parser also decides from the position of a
word whether it acts as a keyword, since Rexx has no reserved words.

The clause splitter finds clause boundaries at semicolons and line ends, accounting for
continuations. The parser builds an abstract syntax tree (AST) with a stack of open blocks
for instructions and operator precedence for expressions. These passes work iteratively,
so nesting does not consume a native stack frame per level. The parser enforces its own
[nesting limit](../../spec/src/expressions/index.md#nesting) and raises `11.1` beyond it.

The AST consists of ordinary Rust data. Neither the language nor the C API exposes code
below Method, Routine and Package, and programs see source only as text.
Each body stores its [expressions](expressions.md) in a single arena in post-order.
The nodes of a subtree occupy a contiguous range, so a pass can walk the range in a loop.

## The IR and executor

The first time the interpreter enters a body, it compiles the body into a `Chunk`.
Each chunk holds an immutable stream of 16-byte operations (`Op`s) over a register file.
The interpreter caches chunks by body and trace setting.
A change to the trace setting causes the interpreter to recompile the body.

The compiled form uses fixed-width indices. If the body's operations, instructions,
constants, arithmetic sites or send sites exceed those widths, the interpreter raises
`SYNTAX 5` on entry. If a clause needs too many live registers, arguments to one call or
entries in one `PARSE` template, the interpreter [raises the error when the clause runs](expressions.md#where-error-5-is-raised).
An operation that names a register outside its chunk indicates a compiler defect, as does
a body shape that the parser never produces and the image decoder rejects.

* **Variables.** A per-body plan maps each upcased name to a slot, built by one walk of the body
  and cached on the interpreter. Retained parses can share immutable plan shapes and validated
  code, not interpreter-local objects or memo state (see
  [Reusing immutable compiler artifacts](expressions.md#reusing-immutable-compiler-artifacts)).
  Names a body acquires at run time (`INTERPRET`, `DROP (v)`,
  exposed names) are resolved after the plan.
* **Registers** live in a frame carved from the activity's frame arena (`src/core/src/frame.rs`),
  read with frame-local bounds checks under that module's invariants.
* **Clauses.** The driver runs clause by clause; a clause op opens each clause, and the clause
  boundary is where line numbers are set, queued `CALL ON` traps are delivered, the slice countdown
  is checked and requests are applied. Consecutive clauses that can neither find nor cause such
  work, simple assignments, small-integer arithmetic and conditions on small integers, share one
  check (`src/correxxt/src/ir/drive/plain.rs`).
* **Trace is explicit ops.** Trace echoes and intermediate values are ops in the stream, so an
  untraced chunk carries none of them and `TRACE I` output survives promotion.
* **Quickening.** A side table of hints lets arithmetic and call sites remember a fast path. A hint
  never removes a precondition check; the fast path re-validates and falls through.
* **Calls are stackless.** A Rexx-to-Rexx call or send pushes the callee's frame and continues in
  the same driver loop; `RETURN` delivers into the caller's register. A depth cap raises Error 11.
* **INTERPRET** compiles its fragment to a chunk of its own, resolved against the enclosing frame,
  and runs it as a level of the driver loop on the activation of its clause, so nested ones take no
  native stack; they count against the depth cap. Only a line typed at an interactive trace stop
  runs on a driver of its own.
* **PARSE templates compile to a walk.** Every `PARSE`, `ARG` and `PULL` opens with
  `ParseBegin`, which carries what the compiler knows about how to take it: the template
  engine whole (`PARSE VAR` into words alone, none a message term), or the walk over a
  value, a simple variable, a stem or compound, the arguments, or a line read or built by
  the interpreter. The walk
  goes up to the first operand the stream computes; each such operand's ops are followed by
  a `ParseRun` that walks on to the next. Literals and simple variables are read where the
  walk reaches them. Between two ops the parse string and cursor live in the clause's
  registers. The walk traces the lines the engine would, and the operands' ops carry the
  echoes a clause that may trace owes; only literal pieces the plan prepared go back to the
  engine where a line will be traced, and their operands are all read in place. A parse
  string that is not its own string value is asked for it where the walk takes it up, at
  `ParseBegin` or at a comma of `PARSE ARG`, which can run `makeString`; one rendered from a
  number is kept in a buffer, as is a line and a string the clause's fold changed. A walk
  filed for a `ParseRun` makes a line a string of its own, and files the others as the
  value they came from, which each op renders or folds again. The walk also stops at each
  message-term target and files the piece it holds; the target's parts are ops of the clause,
  a `Send` of the form `Target` sends its setter, and a `ParseRun` goes on from the target after
  it, so a call in a target and a setter written in Rexx run in the driver loop like any other.
  `AssignTarget` sends the setter instead, on the Rust stack, where results are traced or the term
  has a `:scope`. `USE ARG` holds the argument (or
  computes its default) and assigns a message-term target with the same ops.

## Values and the object model

A handle (`ObjRef`) is 64 bits with a 2-bit tag: a heap slot with a 30-bit generation, a small
integer, `.nil`, or a string of up to 7 bytes held inline. The heap is a vector of slots; a freed
slot's generation moves on, so a stale handle misses instead of naming a new object. A byte beside
each slot says whether its object can reach others and whether it owns memory of its own, so that a
collection marks and sweeps most strings without reading them; the slot of a string swept this way
keeps its generation until it is used again, and `Heap::peek` is the lookup that a handle nothing
kept alive goes through. Collection is
mark-and-sweep, triggered at allocation by slot count and by bytes allocated; every allocation is a
potential collection point, and values in flight are held in rooted registers or temps. A Rust local
or a Rust collection is not a root: an object held only there is swept by the next allocation, so a
freshly allocated object is rooted before anything else allocates. Tracing is one exhaustive match
over the `Body` enum.

**Representation is never observable.** Every value behaves as an object of its class: identity,
`objectName`, object variables, methods, `copy`, collection. Inline strings, small integers and any
fast path that assumes a plain kind are optimisations, and each must be able to become a full
object the moment a program asks something only an object can answer. A difference only the
representation explains is a defect unless a Deviation licenses it. The licensed rule: plain
String values (numbers, `.true` and `.false` included) are value-based. Whether two equal ones are
one object is unspecified, they carry no per-object state (`objectName=` refuses), and the
`identityHash` of a held value is stable. Subclass and enhanced strings are full objects.

* **Numbers.** A string is bytes, never UTF-8 text; every index and length is a byte offset. A
  number's rendering is fixed when it is created, under the `DIGITS` and `FORM` then in force. Text
  values cache their parse; the cache is exact and rounding belongs to each operation.
* **Stems** are objects with a default and a tail map; a dropped tail is a tombstone, not an absent
  key. `stem. = x` and `DROP stem.` replace the object; a tail assignment mutates it. Iteration
  order over a stem's tails is unspecified (a Deviation).
* **Dispatch** follows ooRexx's documented search order, including `UNKNOWN` and NOMETHOD, the
  `PRIVATE`, `PACKAGE` and `PROTECTED` checks, and the restricted check on `run`, `setMethod` and
  `unsetMethod`. Strings answer messages through the required-string protocol where the language
  asks for a string.
* **Instances** dispatch against the behaviour their class held at construction. `~define`,
  `~defineMethods` and `~delete` give the class a new behaviour, so existing instances keep the
  old one; `~inherit` and `~uninherit` change the behaviour in place, so existing instances see it.
* **Class lifetime.** Built-in classes are immortal. Every other class, and every package, method,
  routine and compiled program, is an ordinary heap object and is collected when unreachable. Rows
  keyed by a program id are pruned when the program is freed, and an id is never reused.
* **UNINIT** runs when a collection finds the object unreachable, when an activity ends, and at
  termination for every live object that defines it. The order over several instances at
  termination is not reproducible on ooRexx and nothing may depend on it.
* **Startup** has no saved image: the embedded library program is parsed and run at every start.

## Collections

One contents protocol (iterate index and item pairs, look up, put, remove, count) serves the
collection classes; ordered collections are backed by an array store, mapped ones by a hash store.
Each store holds handles in both positions and is traced. `makeArray` stays per class: hash
collections answer indexes, `Array` and `List` answer items, `Stem` its tails. A base-class object
hashes internally; any other object, including a String subclass, is sent `HASHCODE`. The hash
store is compact, as CPython's dict is: one native table per store, a heap object the
collection's pool binds, with a dense entry array in insertion order, each entry's cached hash,
and a sparse open-addressed slot index into them. A removal leaves a hole that iteration skips,
and a rebuild re-slots the live entries from their cached hashes in their order into a fresh
table, so it sends nothing. The live entries of one hash form a chain from the oldest, so a
`Relation` or `Bag` reaches the oldest duplicate first. Iteration walks the entries, which gives
insertion order (Deviation 33). Argument arity per entry point is taken from the ooRexx method
table, not guessed.

## Concurrency

* **Isolation.** An interpreter owns its heap, collector, classes, `.environment`, `.local`,
  scheduler and guard table, and shares nothing with another interpreter. `.environment` is per
  interpreter (a Deviation; ooRexx's is per process).
* **Starting.** Each interpreter starts on a new thread, which takes what the thread that starts it
  has: its rights, its priority, the signals it blocks. The first two interpreters of a process
  install the library, and later ones start from a copy that the second leaves
  (`src/correxxt/src/template.rs`). Unbounded interpreters with canonical empty command arguments
  keep a separate, lazily made copy after the complete .local graph has been built. It may contain
  only pristine local standard streams, which own no descriptor and route through the new
  interpreter's own buffers. Other argument shapes and bounded heaps preserve the original
  pre-.local copy and mint order; no host argument bytes are retained. A copy changes threads, so
  it shares no `Rc` with any interpreter, which a build with `--cfg sendable_refs` checks.
  Interpreters read each copy one after another under its lock. One whose hash seed is named, or
  that is simulated, neither starts from a copy nor leaves one.
* **Activities are continuations**: a chain of activations with register frames, in an arena of
  their own. Switching between them is a pointer swap.
* **The baton.** Exactly one thread touches an interpreter's state at a time: the baton holder. The
  baton is released only at a driver exit, around native calls and blocking operations, where the
  releasing thread holds no interpreter value. The off-baton operation posts a typed completion to
  the interpreter's inbox, and the activity finishes it when it next runs.

  A C callback from off the baton requests it, or is delegated to the holder.

  A thread that waits for the baton in the middle of a run keeps a `&mut Interp` in each Rust frame
  of that run, and threads may take turns with it in any order: `Interp` holds a `PhantomPinned`, so
  its `&mut` claims no exclusive access, and a wait takes `&mut Interp`, so no other borrow into the
  interpreter outlives one (`src/correxxt/src/island.rs`).
* **Pinning.** An activity with Rust frames between the scheduler and its driver (a native re-entry,
  a sort comparator, a trap handler) is pinned: only its own stack can go on with it.

  Its wait runs a nested scheduler loop there. Where another activity is ready, that loop has a pool
  thread begin a strand of the baton for the others (`Interp::start_strand`) and waits for its turn,
  so that no frames of theirs come to lie above its own; it goes on as soon as a loop picks its
  activity.

  A thread that hands its turn on, and a pool thread whose strand has ended, watch for what comes
  next for some microseconds before they block (`sync::Watch`), as two activities that wait for each
  other come back sooner than the system wakes a thread.

  Each such wait costs a thread for as long as it lasts, up to `Pool::strand_bound`. Beyond them, or
  where the pool gives no thread, the loop runs the others on its own stack, and an activity set
  aside below it waits until its wait has ended. An exception is a host's thread running
  main under `RexxStart`: other activities must run on a worker to preserve native caller
  affinity. The wait asks for a worker beyond the optional limit; if no worker can be
  obtained it raises `SYNTAX 48.1`, leaving the activity ready for retry. After main has
  returned, inability to finish the activity is reported with program return code 120.

  A wait that inverts that nesting is refused loudly until an external native library has loaded or
  an outside host runs the program; after that it goes on, as **Waits nothing can end** says
  (Deviation 14).
* **External calls give up the baton.** Outside the simulation mode, a call into an external
  library, or a classic handler, that runs on its activity's thread runs with the baton vacated. So
  does every wait for an answer of the API service where another activity is alive
  (`Interp::api_request`), except the move of the session queue's lines to the service as a command
  starts, which stays on the baton so that no other activity sees the queue half moved.

  Where another activity is alive as the call starts, or once a callback of it starts one
  (`Interp::watch_vacancies_awaiting_others`), and the call is not made in a trace delivery that
  holds a guard (`Interp::delivery_keeps_the_kernel`), the timer thread hands the vacancy to a pool
  thread once the call has blocked for a slice (`island::serve_late`), which runs the scheduler
  until the call returns.

  A vacancy the timer finds busy, as where a callback has taken it back, keeps its watch for the
  thread that frees it to file again, so it is watched again a slice after it is free; one for which
  the pool gives no thread is watched again a slice later; and a timer entry keeps one watch per
  vacancy still on the stack.

  A call that returns within the slice costs no thread. A call made by a callback gets a thread of
  its own too, so callback recursion whose calls block takes a thread a level, up to
  `Pool::strand_bound` callbacks under way. Beyond it, or where the pool gives none, the thread that
  lent the baton for the callback, which waits for it anyway, serves the call
  (`Baton::lend_serving`, `Interp::start_vacancy_server`), and what it runs lies above the activity
  it stopped.

  A callback, of a call or of an attached thread, stops no activity but one that delivers a trace line
  (`Interp::enter_recall`): one that comes in the middle of a run ends the running activity's slice,
  and one that comes to a loop whose activity waits from Rust frames below it is left to a strand of
  its own (`Activities::leaves_callbacks`), so that the activity can go on and give up what the
  callback waits for.

  So that such a strand is left for each callback that waits, one that comes while half as many as
  `Pool::strand_bound` are under way is held back until one of them returns, unless one of them
  waits for it, or for a second if none returns (`Interp::holds_back`).

  One that comes while another callback runs Rexx clauses is held until that one waits, returns or
  ends its slice (`scheduler::Progress`). At a slice's end it needs a strand of its own: served above
  the callback that yielded, it could wait for a guard lock that one holds.

  A vacancy handed to a server begins a strand of the baton (`baton.rs`), and the scheduler's state
  on the Rust stack below it, the loops' owners and set aside activities, vacancies, lends and
  recalls, waits as a strand set aside with it (`scheduler::Strand`). The server runs a loop that no
  activity owns (`Interp::serve_vacancy`), since the activity that made the call can end before the
  server does.

  Once the call has returned and a loop nested on the server picks its activity, that loop hands the
  calling thread a turn (`Interp::take_turn`), even inside a nested construct, and the two threads
  take turns at their loops' picks.

  The server's own loop hands the baton on for good: it ends the strand once it picks an activity
  whose frames lie on another, or once none is ready and another strand's loop can wait for the
  next.

  Before the slice, or without another activity, the first thread that calls back from elsewhere
  meanwhile starts one, and a call nobody calls back from starts none, so a program with one
  activity pays nothing.

  A thread that calls back and finds the pool gives it none runs its callback in the vacancy itself,
  as a callback takes a free baton (`Interp::serve_own_recall`), and frees the vacancy once the
  callback returns, so a blocked call that waits for that callback does not wait for itself. A
  callback of the blocked call that arrives meanwhile waits for that callback as for a kernel lock,
  except that where the callback has vacated the baton again for a call of its own, it runs in that
  vacancy instead (`Baton::take_vacancy`, `island::serve_above`).

  A thread whose own callback is not the next to serve, as one held for a guard lock another
  activity owns, frees the vacancy and waits until a thread can be had to run that activity, or the
  call returns.

  A guarded method that asks for its lock, or uses an object variable, while another activity holds
  the lock waits as a blocked call does: its thread gives the baton back and sleeps until the lock
  is granted (`Interp::reserve_call_guard`), except where the holder can run only after the call has
  ended, whose wait is pinned.

  System exit handlers and the libraries built into the interpreter run on the baton.
* **Attached activities.** A callback through an attached thread's context recalls the baton. The
  holder lends it at its running activity's next clause boundary, during that activity's wait, or
  during its call into an external library, and the callback's Rexx code runs on the attached
  thread's stack, beside the other activities as a call's callback does. Where the pool gives no
  strand and the interrupted activity is inside a nested construct, that activity makes no
  progress until the callback's member finishes (Deviation 14).

  A send whose method needs at its entry a guard lock that a stopped activity holds gives the baton
  back and is sent again in the place in the lock's queue that its wait took when it began.

  A wait of a running callback that only a stopped activity can end is refused where that is
  provable, and otherwise goes on, with a line on stderr once it has waited five seconds and nothing
  else can end it.
* **Waits nothing can end.** Where nothing is ready, asleep or in flight, the scheduler refuses the
  wait (Deviation 20), while no external native library has loaded and no outside host runs the
  program.

  Once either holds, the switch stays off for the rest of the run, and the scheduler waits for a
  post instead, since a thread such code started may attach later and end the wait.

  An inverted wait, which waits above an activity set aside for want of a thread or interrupted by a
  recall, follows the same switch (Deviation 14): where it goes on, the stall watch writes its line
  on stderr once it has waited five seconds and nothing else can run, naming the activity it keeps
  from running, and a HALT still ends it.

  A trace line's delivery runs on an activity of its own, which holds what the activity that wrote
  the line holds and runs before any other; one that holds a guard and spins inside a nested
  construct with another activity ready follows the switch too: refused after a bound of slices
  while it is on, and otherwise going on with one line on stderr.

  A wait on a message the waiting activity itself runs, and any wait in the simulation mode, are
  refused whatever was loaded.
* **Scheduling** is round-robin: a ready queue in arrival order, timed sleepers in a deadline heap,
  FIFO guard waiters. A timer thread sets the slice bit every 24 ms; the switch happens at the next
  clause boundary.

  HALT, trace toggles and raises from elsewhere set request bits that the target applies at its next
  clause boundary; nobody touches another activity's frames.
* **Signals.** SIGINT and SIGTERM handlers are installed where the action is the default or ignored,
  as ooRexx does, and SIGHUP's only where it is the default; none replaces a handler that is set. A
  handler sets an atomic and writes a byte to a self-pipe; the timer thread turns that into HALT in
  every live interpreter. The command installs them for good. A host has its own actions back once
  its last `RexxStart` or instance has ended, and so has a child it forks, since the timer thread
  doesn't live there. A signal that no program takes as a HALT is left to them.
* **Forks.** A host may fork while other threads of it run programs, and run programs in the child
  as well. What a thread of the process serves (the timer, the connection to the service, the
  socket reactor, the pools for lookups and TLS) each process makes for itself
  (`src/correxxt/src/forks.rs`), as it does the locks on its standard streams, which a thread holds
  while it waits for input.

  What the child has from its parent is kept in a `static` of a type of `correxxt-forks`. The
  thread that forks holds every `correxxt_forks::Mutex` until the fork is over, in the order in
  which every thread takes them (`correxxt_forks::Order`, which debug builds check). A
  `correxxt_forks::OnceLock` is filled under such a lock, since one of `std`'s could stay half
  filled in the child. `clippy.toml` refuses `std`'s types in a `static`.

  A thread that a host may fork from waits on a condition variable (`correxxt_forks::answer`) and
  not in a channel of `std`'s, whose waits a child on macOS can't repeat. The interpreter's threads
  start through `correxxt_forks::thread`, so that no fork comes into a thread's start or end, where
  `std` takes a lock of its own. For the C library's locks on its streams, they are flushed under
  `correxxt_forks::thread::apart`.

  A thread that runs no Rexx starts through `crate::threads`, with the halting signals blocked in
  its creator meanwhile. A thread begins with its creator's mask, so one that blocked them itself
  could take the signal that `SysKill` sends just then, and the halt would come a clause late.
* **Rexx semantics.** Guard locks per object and scope, FIFO, with deadlock detection raising
  98.905; `GUARD WHEN` re-evaluates on a set or drop of a variable it names; `REPLY` splits the
  continuation into a new activity, moving its frames; `.context~thread` numbers reuse freed ones
  oldest first; program end waits for every activity but an idle attached one, then collects and
  runs uninits.
* **Per-activation state.** Settings, the elapsed clock, the `RANDOM` seed and `SETLOCAL` follow
  ooRexx's activation rules: internal calls copy the caller's settings in, `INTERPRET` shares them,
  methods, routines and started activities start fresh.

### Simulation mode

`REXX_SWITCH_MODE=sim:SEED[,policy][,knobs]` makes a run deterministic under one seed. One clock
seam serves every clock read; virtual time starts at a seeded epoch, advances per clause and jumps
to the next deadline when every activity waits. Each kind of decision (schedule, order, clock,
collection, children, the hash seed) draws from its own stream, so a knob does not re-roll the
schedule. By default native calls, commands and stdin reads run on the baton. A command whose
call is owed a halt when it starts ends at once with RC `-4`, as a parked command's wait does,
and its child's process group is killed. The opt-in
`pool=K` runs native calls that leave their driver on real pool workers. The interpreter
serves each worker's own recalls and waits for its answer at launch. A separate seed stream
then delays delivery to the calling activity by 1 to K clause boundaries. When all activities
are waiting, the earliest pending delivery runs immediately. Use this mode with native
fixtures that can finish at launch without progress from another Rexx activity. Policies: `pre:d` (d
preemptions among the first k contended steps), `uniform:p`, and `pct:d`; each keeps a fairness
floor. Knobs include `gc=q`, `halt@K`, `fail=wait:K` and `hash=SEED`, which a `REXX_HASH_SEED`
override records so that a trace replays under the same hash seed, and `ordinal=N`, the ordinal
of the handle key a recording held when another simulated interpreter of its seed held ordinal
0's (see [The native API](native-api.md)), so that a replay makes the same key and hands native code the handles
its recording did; a replay whose key a running simulated interpreter holds is refused. The scheduler checks its own
invariants at every switch. Record decisions with `sim:SEED,trace=FILE` and replay them with
`sim:replay=FILE`. The [trace shrinker](testing.md#shrinking-a-failing-simulation-trace) removes
decisions while preserving a reproducible failure.
Anything that cannot be simulated (named semaphores, rxapi) is refused in sim. ooRexx differences
under a seed are reported, never gating.

## Streams and platform

* Output is buffered in the interpreter and written at exit or before a blocking stdin read;
  nothing writes to descriptors 1 and 2 directly. `.STDOUT` and `.STDERR` write into those buffers.
* The interpreter mutates no process-global state. It holds a shadow environment and a shadow
  current directory, initialised from the process unless the caller supplies them. Every relative
  path, `VALUE(..., 'ENVIRONMENT')`, `DIRECTORY()` and every child process uses the shadows.
* A stream's state lives in its object. Files are write-through, reads have a 4 KiB read-ahead,
  and the stream builtins are message sends through a per-activation stream table keyed by
  qualified name. `.File` qualification is lexical and works for paths that do not exist.
* `SAY`, trace output, error reports and input reads route through the `.local` monitors as
  ooRexx's do, with a direct write only while the default route is untouched.
* Commands run through `std::process::Command` with the shadows; stdout and stderr are drained and
  appended where ooRexx's own writes would fall. `cd`, `set`, `unset` and `export` are handled in
  the interpreter. The security manager is checked per executable for commands, streams,
  environment lookups, protected methods, calls and requires.
* OS access goes through `std`, then `rustix`, then a safe crate; raw `libc` only in granted
  modules.

## Hosts

correxxt builds for Linux, macOS and Windows; Linux is the reference host, and the specification
states its behaviour. The BSDs are not supported: `host.rs` refuses to compile for any target but
Linux and Apple's systems. On Windows `lib.rs` builds `host_windows.rs` in its place, and for
[WebAssembly](#webassembly) `host_wasm.rs`.

* Code that differs by host sits behind one function per concern, with an implementation per host
  chosen by `cfg`, so a new host adds implementations and no caller changes. The interpreter's are
  in `correxxt/src/host.rs` (Windows's in `correxxt/src/host_windows.rs`): watching a child's end,
  `SIGPIPE` on sends, the mode of an accepted socket, which descriptors `select` looks at, whether a
  `FIONREAD` count is trusted, close-on-exec descriptors and the start of child processes, `mode_t`
  and `access` widths, and dropping supplementary groups. The raw calls some hosts need there sit in
  the granted module `correxxt/src/host/sys.rs`. The C API's library names, which build scripts and
  the libraries read alike, are in `src/names/src/lib.rs`, and the build scripts' linker and loader
  differences in `scripts/api-flags.sh`. Smaller differences stay at their one site as paired `cfg`
  items: the thread stack query in `src/api/src/ffi.rs`, peer credentials in the API service's
  transport, the descriptor listing in `src/rxapi/src/descriptors.rs`, `SysQueryProcess`'s usage
  figures.
* Where Linux has a mechanism and another Unix has none, the other host takes the fallback the
  code already had: socket waits without `epoll` poll on a pool thread, and the timer without
  `timerfd` uses the poll's timeout.
* Where a host cannot create a descriptor close-on-exec in one call, the process's own
  descriptors are made and child processes started one at a time, so no child inherits one half
  made. The turns are in `src/rxapi/src/inheritance.rs`, the lowest crate the API client and the
  interpreter share, so both take the same ones. No lock is held during a turn, since a macOS
  process forks one thread at a time and a turn can wait for another thread's fork. So a host's
  fork waits for a descriptor that is being made, but not for a child's start, whose pipes a forked
  child can inherit half made.
* Tests that read `/proc`, set another process's limits or use GNU `env` are compiled on Linux
  only, each with the reason beside its `cfg`.
* macOS is checked nightly on `main` (`.github/workflows/macos-nightly.yml`), unless the last
  successful nightly tested the same commit. Its `build` job builds, links and lints every target,
  runs the `host` module's unit tests, which reach the raw calls only Apple's arms make, and checks
  that the command line shares its state with a linked extension. Its `standalone` job runs the
  `standalone` profile, and with `sudo` the tests that need root; it fetches the ooTest and
  documentation checkouts itself and needs nothing of `third_party/`. A pull request runs the
  `build` job when it is labelled `macos`, and every job when it changes the workflow; neither is
  part of the required checks. So a compile error in code only macOS builds can reach `main` from a
  pull request without the label, and the next nightly shows it.

### WebAssembly

`src/browser` builds the interpreter for `wasm32-wasip1`, so that a page can run Rexx programs in the
browser. The target has the standard library's files, clock and streams, and no threads, processes,
signals, sockets or shared libraries. A program that uses none of them behaves as on Linux, within
the limits of the [32-bit targets](#32-bit-targets). It is no release target, and the C API's
libraries are not built for it. What differs is the following:

* The pool has no threads, so its jobs run on the baton. No thread runs the timer either: the
  clause countdown and the idle waits read the clock and act on what is due (`timer.rs`), so an
  activity still gives way after its slice. A wait inside a nested construct, such as a sort's
  comparator, that only an activity below it on the stack can end stops the program, as wherever the
  pool gives no thread.
* The queues, the macrospace and the registries are in the process
  (`src/rxapi/src/transport/in_process.rs`), and end with it.
* A command returns 30, the code of one that the system does not find. A library that a directive
  names raises 98.903, since `src/api/src/no_libraries.rs` stands in for the loader. The RexxUtil
  functions that call Unix directly, such as `SysFileTree` and `SysGetKey`, raise 43.1.
* LINES and CHARS of the standard input wait for a character or the end of the input, where they
  answer 0 at once on Linux while none is there. A loop over the input thus asks a page's reader for
  the next line, and stops at the end of the input.
* `STREAM` and the RexxUtil functions answer the error numbers of WASI, which differ from Linux's.
* `correxxt-browser` links the stack that the interpreter runs on, 1 MiB instead of 192 MiB. A
  JavaScript engine keeps the module's calls on a stack of its own, of about the same size, which some
  recursions fill three times as fast. Error 11 therefore comes once a quarter of the module's stack
  is used, before the engine ends the program.

The `wasm` job of `test.yml` lints and builds the module and runs `scripts/check-wasm-module.mjs`
on it, in Node.

### The IR view

The `ir-view` feature of the `correxxt` crate lets a viewer show the [IR](#the-ir-and-executor) and
step through it (`src/correxxt/src/ir/view.rs`). Only the browser's module has the feature, since
stepping puts a test in front of each op. In Node, three small loops took the same time with and
without it, within the noise from run to run. The playground is the viewer ([Tutorial and
playground](tutorial.md#the-ir)).

**The listing.** The module writes the IR of a file as JSON when its first word is `rexx-ir` in place
of `rexx`. The object has `bodies`, or `error` where the program does not parse. A body has a `key`,
the place in the source where its first clause starts, a `name`, and `ops`. An op has its `text`, as
the `rexx-ir` command prints it, `names`, the variable or constant that a load or a store is of, and
`to`, the ops it can go to besides the next. One that starts a
clause also has the clause's `line` and `source`, the `end` of its ops, and `with`: the clauses that
make one construct with it, such as a `DO` and its `END`.

**Stepping.** `REXX_STEP` names a file that takes a line of JSON for each stop and gives a line for
each command. The first command comes before the program starts. It is a word, and after it every
breakpoint there is: `L12` for the clauses on line 12, or `0:4` for op 4 of the body with key 0.

| Word | Runs to |
|---|---|
| `op` | the next op |
| `clause` | the next clause |
| `over` | the next clause that is not in a deeper activation |
| `go` | the next breakpoint |

A stop comes in front of an op. It has the body's `key` and the op's place as `at`, the `depth` of
the activation, its `registers` and `variables`, and the `body` where it is not that of the last stop.
A value shows as the text it has without a message sent to it, so that a look runs no Rexx code. A
program that is stepped runs no [plain clauses](#the-ir-and-executor) together, and otherwise runs as
it does alone. Code of another package runs without a stop, and a string that `INTERPRET` runs has the
key `interpret`.

### 32-bit targets

correxxt also builds and runs on 32-bit x86 Linux. The language is the 64-bit host's
(`r[conv.whole.digits]`): whole numbers have eighteen digits wherever they are read, and
`.RexxInfo~maxArraySize` answers the same limit. What a 32-bit target cannot hold is refused or
held at its bound, as follows:

* A whole number used as a length, position or count is held at `isize::MAX`
  (`builtin::extent`), which no string reaches. A position or a "to the end" count that large
  behaves as on a 64-bit host; a result that large asks the allocator for what it may grant.
* An array size within the limit that the target cannot address is error 5, as an allocator's
  refusal is. An index that large is past every array's end, and an array grown to it is
  refused the same way; an index past the limit is 93.959, as on a 64-bit host.
* `NUMERIC DIGITS` and `FUZZ` keep their eighteen-digit settings, which `.context~digits` and
  `~fuzz` answer whole. The `::OPTIONS` forms, which the parser holds as `usize`, refuse a value
  past `usize::MAX` with their 26 errors.
* The C API's `wholenumber_t`, `stringsize_t`, `size_t`, `ssize_t`, `intptr_t` and `uintptr_t`
  are the target's widths: an argument outside one is 88.907 naming that range, and a reader
  such as `ObjectToWholeNumber` refuses a value its type cannot hold.
* An `ObjRef` is 64 bits, wider than a native handle: the handle encoding, a per-interpreter
  numbering of the references an address cannot carry, is in [Handles and lifetimes](native-api.md#handles-and-lifetimes).
* A `REXX_HEAP_LIMIT` past `usize::MAX` is refused as a value the host cannot address
  (`r[env.invocation.heap-limit]`), so the largest limit is just under 4 GiB.
* The interpreter thread's stack is 192 MiB and a pool thread's 64 MiB, as on a 64-bit target, so
  the address space holds only a limited number of them.
* A map of names hashes as on a 64-bit target (`src/core/src/name_hash.rs`), so
  `Class~methods` and the other orders that follow a name map's come out the same.
* `PARSE VERSION` names the width, `32-bit`, as `.RexxInfo~architecture` does.

The `i686` CI job runs the `standalone` profile on a 32-bit build ([CI](../ci.md#the-test-suite)). A test that pins a 64-bit layout, range or resource bound is compiled for 64-bit targets
only, with the reason beside its `cfg`.

## Crates

All under `src/`, each in a directory named for the crate without its
`correxxt-` prefix (`correxxt` itself is in `src/correxxt/`).

| crate | role |
|---|---|
| `correxxt-forks` | locks, once-made values and threads that a fork of the host leaves usable |
| `correxxt-num` | decimal arithmetic under `NUMERIC DIGITS`, `FUZZ` and `FORM` |
| `correxxt-core` | object handles, the arena heap and collector, behaviours, register frame arenas |
| `correxxt-held` | the derive of `HeldBytes`, the bytes a heap object holds outside its slot, from a rule on each field |
| `correxxt-parse` | source retention, scanner, clause splitter, grammar; produces the AST |
| `correxxt-classes` | the class and method-dictionary model, and the native class table |
| `correxxt-lib` | correxxt's own Rexx-written class library (`rexx/`), embedded at build time as one program |
| `correxxt-inventory` | tables derived mechanically from the ooRexx tree (builtins, error messages) |
| `correxxt` | the interpreter: IR compiler and driver, dispatch, builtins, streams, commands, scheduler; the `rexx`, `rexxc` and `rexx-ir` binaries |
| `correxxt-api` | the C ABI boundary: context interface tables, value conversion, library loading |
| `correxxt-rxapi` | the API service: queues, registries, macrospace; the `rxapi`, `rxqueue` and `rxsubcom` binaries |
| `correxxt-capi` | `librexx.so.4` (`librexx.4.dylib` on macOS): the C entry points, and owner of the API's client state |
| `correxxt-capi-rxapi` | `librexxapi.so.4` (`librexxapi.4.dylib` on macOS): the classic API names, forwarding to `librexx` |
| `correxxt-browser` | the `rexx` command as a WebAssembly module, for a page that runs programs ([WebAssembly](#webassembly)) |
| `correxxt-oracle` | runs a program under an interpreter and captures stdout, stderr and exit status separately |
| `correxxt-extract` | lifts ooTest test methods into standalone programs |
| `correxxt-bench` | the benchmark harness and suite tools |
| `correxxt-spec` | parser and checker for the language specification under `spec/` |

## Standing decisions

| | decision | reason |
|---|---|---|
| D1 | arena of slots with tagged, generation-checked handles; one traced `Body` enum | memory safety without hand-written mark methods; full-GC pause measured within 1.5x of ooRexx |
| D2 | no saved image; bootstrap from the embedded library program at start | an image is an optimisation and startup is fast enough without one |
| D3 | isolated interpreters, a per-interpreter baton, no process-wide lock; cross-activity requests by flag or channel only | no invariant may rest on one activity running at a time |
| D4 | the decimal arithmetic is correxxt's own, not a decimal crate | ANSI rounding and rendering differ from IEEE decimal in tested details |
| D5 | the C API is source-compatible with ooRexx's frozen headers; `RexxObjectPtr` is a handle: an object's reference, keyed by its interpreter, held in the activation's reference table while the call runs | extensions recompile unchanged; a kept handle names its object while it lives, as an ooRexx pointer does, and a handle to a collected object or another interpreter's misses instead of aliasing |
| D6 | platform calls through `std`, then `rustix`, then raw `libc` only with a reason | safety by construction |
| D7 | a Rust API daemon with its own protocol; no wire compatibility with ooRexx's `rxapi` | no C++ at run time, and no shared daemon with ooRexx |
| D8 | conformance ladder: differential corpus (L0), extracted assertions (L1), the ooTest framework boots (L2), the suite passes (L3) | the suite needs a nearly complete interpreter to run at all |
| D9 | performance regressions judged by instruction counts against a pinned binary | instruction counts are deterministic; wall clock is not on this host |
| D10 | hand-written parser over a hand-written scanner: a stack of open blocks for the clauses, operator precedence for expressions | measured faster, smaller and dependency-free against `chumsky` |
| D11 | RexxUtil routines are internal packages of the interpreter, not a loaded library | ooRexx resolves them as internal packages, after `::ROUTINE`s and before files |
| D12 | the security manager has one check mechanism with hooks at each interception site | one mechanism, call sites added as subsystems land |
| D13 | the AST is plain owned Rust data | nothing exposes code below Method, Routine and Package |
| D14 | strings are byte strings; character semantics, if added, arrive as operations | `'FFFE'x` is a legal value, so a UTF-8 type cannot hold Rexx strings |
| D15 | a value's identity is its bytes or its number, and a number's rendering is fixed under the `NUMERIC DIGITS` and `FORM` in force when it is created | ooRexx makes the difference observable: `x = 1e10 + 0` renders `1E+10` under `DIGITS 9` and still does under `DIGITS 20` |
| D-U1 | `unsafe` only in granted modules, listed in `src/core/tests/unsafe_sites.rs`; `libloading` for `dlopen` | the workspace denies `unsafe`; each grant is one module behind a safe interface |
| D-U2 | the interpreter island is `Send` only inside `island.rs`'s baton wrapper | moving a driver between threads; `Rc` and `Cell` are touched by the baton holder only |
| D-U3 | signal handlers in `signal.rs` only set an atomic and write to a self-pipe | async-signal safety |
| D-U4 | one frame arena per activity | frames stay LIFO within an activity while activities interleave |
| D-U5 | the `jit` feature's generated code and its helpers are the `unsafe` of `correxxt/src/jit.rs` only; generated code touches the `jit::layout::Native` block, the register frame and the slot window, at offsets taken from those types | Cranelift-compiled loops behind one module, with the invariant stated and checked there |
| D-U6 | `src/api/src/scan.rs` makes the one `sscanf(text, "0x%p", &pointer)` call that reads a `POINTERSTRING` argument | the host C library decides which spellings of a pointer read, as it does for ooRexx on that host |
| D-U7 | `src/api/src/crypt.rs` hashes for `SysCrypt`: on Linux it loads the system's crypt library and calls its `crypt_r`, on macOS it calls `crypt` behind a lock | the system's library decides which settings make a hash, as it does for ooRexx on that system |
