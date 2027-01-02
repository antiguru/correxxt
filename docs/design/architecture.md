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

## Standing decisions

These decisions govern changes to correxxt. The [language specification](../../spec/src/introduction.md#authority)
defines what a Rexx program can observe. The numbered decisions below also constrain how
correxxt implements that behaviour and how contributors check a change. If a change requires
reversing a decision, [ask the project owner for a ruling](decisions.md) before proceeding.

* **Execution** — [D10 Scanner and parser](#d10-scanner-and-parser), [D13 Syntax trees](#d13-syntax-trees),
  [D-U4 Register frames](#d-u4-register-frames) and [D-U5 Generated code](#d-u5-generated-code).
* **Values** — [D1 Heap references](#d1-heap-references), [D14 Byte strings](#d14-byte-strings),
  [D4 Decimal arithmetic](#d4-decimal-arithmetic) and [D15 Value semantics](#d15-value-semantics).
* **Interpreter state** — [D2 Startup](#d2-startup), [D3 Interpreter isolation](#d3-interpreter-isolation),
  [D-U2 Thread transfers](#d-u2-thread-transfers) and [D-U3 Interrupts](#d-u3-interrupts).
* **Host interfaces** — [D6 Platform calls](#d6-platform-calls), [D12 Security checks](#d12-security-checks),
  [D11 RexxUtil](extensions.md#d11-rexxutil), [D5 Native handles](native-api.md#d5-native-handles)
  and [D7 Shared services](rxapi.md#d7-shared-services).
* **Unsafe code** — [D-U1 Approval and review](../developing.md#d-u1-unsafe-code),
  [D-U6 Pointer strings](decisions.md#d-u6-pointer-strings) and [D-U7 SysCrypt](decisions.md#d-u7-syscrypt).
* **Verification** — [D8 Conformance](testing.md#d8-conformance) and
  [D9 Performance regressions](performance.md#d9-performance-regressions).

## Parsing

### D10. Scanner and parser

The hand-written scanner must preserve blanks wherever they can affect the parse.
For example, `f(x)` calls a function, while `f (x)` joins two values with a blank.
Rexx has no reserved words, so the parser must decide from a word's position whether
it acts as a keyword. The clause splitter must account for continuations when it looks
for clause boundaries at semicolons and line ends.

The hand-written parser must handle nesting without consuming a native stack frame per
level. It keeps a stack of open instruction blocks and uses
[operator precedence](../../spec/src/expressions/index.md#precedence) for expressions.
A long chain of additions at one level must not count as deeper nesting.
The parser raises error `11.1` when the program exceeds the
[nesting limit](../../spec/src/expressions/index.md#nesting).

### D13. Syntax trees

The parser must build the abstract syntax tree (AST) from owned Rust data outside the
Rexx heap. Programs can inspect source text, methods, routines and packages, but the
language and the native API give them no handles to individual syntax nodes.
The collector therefore need not trace the syntax tree. Each body stores its
[expressions](expressions.md) in a single arena in post-order, so a pass can walk the
contiguous range of a subtree in a loop.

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

### D-U4. Register frames

Each activity must own its [frame arena](../../src/core/src/frame.rs) while it runs or
waits. A call pushes a frame and a return releases it in reverse order within that
activity. Another activity can run between the two, so a single stack shared by both
would let one activity pop the other's frame. The scheduler may reuse an arena after
the activity has finished and released its frames.

### D-U5. Generated code

The optional JIT must confine its unsafe interface to [`jit.rs`](../../src/correxxt/src/jit.rs).
Generated code may access the `layout::Native` block, the current register frame and the
window of variable slots directly. It must use offsets derived from the Rust types and
stay within the bounds of the frame and window. Access to the rest of the interpreter
goes through the host helpers.

A helper can run Rexx code that changes the frame or the slot window. The helper must
make the interpreter's state current before that call and refresh the block and window
before generated code resumes. A helper may omit this work only for state it can prove
remains current. The safety argument in `jit.rs` must account for each such exception.

## Values and the object model

### D1. Heap references

A heap reference must identify both a slot and its generation. Reusing a slot must never
make an old reference name its new occupant. The 64-bit `ObjRef` uses a two-bit tag to
distinguish a heap reference with a 30-bit generation from a small integer, `.nil` or a
string of up to seven bytes. [Native handles](native-api.md#d5-native-handles) encode
these references for the host.

Every allocation can trigger a collection. Code that needs an object across an allocation
must keep it reachable from a root, such as a register or a temporary in the current frame.
A Rust local holding an `ObjRef` gives the collector no way to find the object.
When adding a [`Body` variant](../../src/core/src/body.rs), account for every reference
it holds in the collector's exhaustive match, including references in nested structures.

The [heap](../../src/core/src/heap.rs) triggers a mark-and-sweep collection by slot count
and by bytes allocated. A byte beside each slot records whether the object can reach
others and whether it owns additional storage. This lets the collector skip reading
most strings. A string swept this way keeps its generation until the slot is reused,
so `Heap::peek` must also check whether the slot is live.

### D14. Byte strings

A Rexx string must preserve arbitrary bytes. For example, `'FFFE'x` is a valid two-byte
string even though those bytes do not encode valid UTF-8. String lengths and positions
count bytes. An operation that interprets a character encoding must do so explicitly
and leave the byte semantics of other [string operations](../../spec/src/classes/string.md)
intact.

### D4. Decimal arithmetic

Use [`correxxt-num`](../../src/num) for Rexx decimal arithmetic.
A cached parse of a string must retain the exact number, since the same string can take
part in operations at different precisions. Each operation must apply the
[arithmetic rules](../../spec/src/numbers/arithmetic.md) under the numeric settings in
force when it runs. Formatting the result must preserve those settings as D15 requires.

### D15. Value semantics

An optimisation must preserve the behaviour of the receiver's class, including method
dispatch, object variables, copying and identity. Plain strings, including numbers,
`.true` and `.false`, have [value semantics](../../spec/src/deviations.md#36-strings-and-numbers-are-value-based).
Equal values need not share an identity, but a held value's `identityHash` must stay
stable. Plain strings refuse `objectName=`, while enhanced strings and instances of
String subclasses retain their full object behaviour.

A text value must retain its bytes even after the interpreter parses it as a number.
A numeric result must retain the spelling determined by `NUMERIC DIGITS` and
`NUMERIC FORM` when the operation produced it, even if the interpreter delays formatting.
[Run this example in the playground](https://antiguru.github.io/correxxt/playground/#program=numeric%20digits%209%0Ax%20%3D%201e10%20%2B%200%0Anumeric%20digits%2020%0Asay%20x%0Asay%201e10%20%2B%200).
The first `SAY` prints `1E+10` and the second prints `10000000000`, although both run
at the same precision.

```rexx
numeric digits 9
x = 1e10 + 0
numeric digits 20
say x
say 1e10 + 0
```

### Object behaviour

* **Stems** are objects with a default and a tail map; a dropped tail is a tombstone, not an absent
  key. `stem. = x` and `DROP stem.` replace the object; a tail assignment mutates it. Iteration
  order over a stem's tails is unspecified (a Deviation).
* **Dispatch** follows ooRexx's documented search order, including `UNKNOWN` and NOMETHOD, the
  `PRIVATE`, `PACKAGE` and `PROTECTED` checks, and the restricted check on `run`, `setMethod` and
  `unsetMethod`. Strings answer messages through the required-string protocol where the language
  asks for a string.
* **Instances** must see [later changes to their class](../../spec/src/deviations.md#110-instances-follow-every-change-to-their-class),
  including changes through `define`, `defineMethods`, `delete`, `inherit` and `uninherit`.
  A cached lookup must respect changes to superclasses and mixins too.
* **Class lifetime.** Built-in classes are immortal. Every other class, and every package, method,
  routine and compiled program, is an ordinary heap object and is collected when unreachable. Rows
  keyed by a program id are pruned when the program is freed, and an id is never reused.
* **UNINIT** runs when a collection finds the object unreachable, when an activity ends, and at
  termination for every live object that defines it. The order over several instances at
  termination is not reproducible on ooRexx and nothing may depend on it.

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

### D2. Startup

A new interpreter must start with the state produced by the embedded Rexx library.
correxxt runs that library or copies the result from an in-memory
[template](../../src/correxxt/src/template.rs) in the same process.
Startup must work without a saved heap image. The [images written by `rexxc`](../running.md#check-or-compile-a-program)
hold individual programs and serve a different purpose.

A template must never retain a host's arguments or open descriptors. The interpreter can
copy a complete `.local` directory with pristine standard streams for the canonical empty
argument list when the heap is unbounded. Other eligible runs copy the state before
`.local` and build their own directory, preserving allocation order and heap limit checks.
Simulation, collection stress tests and runs with an explicit hash seed bypass both
templates.

### D3. Interpreter isolation

Each interpreter owns its heap, collector, classes, [`.environment` and `.local`](../../spec/src/environment/objects.md#the-directories),
scheduler and guard table. Only the thread holding that interpreter's baton may access
its mutable state. An activity can relinquish the baton while it waits, allowing another
activity to change that state. Code that resumes after a wait must account for those changes.

The baton belongs to one interpreter. Independent interpreters must be able to run
without acquiring a common execution lock. A thread without the baton can signal a
request through a flag or the interpreter's inbox. To act on the request it must
acquire the baton or ask its holder to perform the work.

### D-U2. Thread transfers

Keep the `Send` implementation for interpreter state in the
[`Islanded` wrapper](../../src/correxxt/src/island.rs). Transferring a pointer to another
thread gives that thread no right to use it until it holds the baton.
Only the holder may clone or drop an interpreter's `Rc`s or access its `Cell`s.
A thread waiting to resume must not keep a borrow of a field another activity can change.

A startup template has its own lock because the interpreters that copy it hold different
batons. Reading or replacing the template requires that lock. Each copy must detach
its `Rc`s from the source so that two threads cannot update the same reference count.
The [`sendable_refs` build](../ci.md#the-test-suite) checks the fields that can move
between threads.

### Scheduling and native calls

* **Activities** keep a chain of activations and their [register frames](#d-u4-register-frames).
  The scheduler can suspend one chain and resume another. An operation outside the baton
  can post its completion to the inbox for the activity to finish when it next runs.
* **Waiting threads** can retain a `&mut Interp` in a suspended Rust frame. `Interp` contains
  `PhantomPinned`, and a wait borrows the interpreter mutably so that borrows of its fields
  end before the wait. The [transfer rules](../../src/correxxt/src/island.rs) also cover
  references into allocations that the Rust borrow checker cannot track across the wait.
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
  aside below it waits until its wait has ended. On a host's thread running main under
  `RexxStart` or `CallProgram`, native calls from started activities must run on a worker.
  When a worker is needed the wait asks for one even beyond the optional limit. If none
  can be obtained it raises `SYNTAX 48.1`, leaving the activity ready for retry. After main has
  returned, inability to finish the activity is reported with program return code 120.

  A fresh started send can finish on the waiting host thread when the scheduler can
  prove a short, unguarded return path free of callbacks. It checks the current method and
  completion observers at selection, since either may change after `START`. The
  [body plan](../../src/correxxt/src/plan.rs) remembers which paths qualify, including
  when none does. The arguments still select a path on each send.

  A resolved primitive method or a bound `EXTERNAL` entry identifies native code.
  A function's spelling alone gives less information. An internal label can shadow a
  built-in, and package lookup follows argument evaluation. After checking for a label,
  the plan uses the [builtin table](../../src/correxxt/src/builtin.rs) to recognise a
  chain of up to eight one-argument calls in a return. Each call must take its
  argument directly from the previous result, starting at a literal or a bound
  argument. The JIT and scheduler share the list of functions that
  are quiet on plain values. The scheduler also requires a bounded computation
  that needs no interpreter state while the selected activity is off the run queue.

  With one literal or bound argument, `LENGTH` reads the byte count. The scheduler
  bounds work between request polls by charging each input byte before the scan.
  Case shifts and reversal can process 4096 bytes, `WORDS`, `STRIP` and `C2X`
  2048, `X2B` 1024, and `SPACE`, `B2X` and `X2C` 512. The weights account for
  scans, validation and expansion. No buffer needs more than 4096 result bytes.
  Invalid conversions run on the worker for normal error handling.
  The whole chain shares one allowance. For example, `upper(strip(x))` pays for
  stripping the input and uppercasing only the retained bytes. Intermediate
  results stay in handles or owned buffers. Only the final answer can need
  a Rexx heap slot. The plan stores an answer for a literal. For a binding it
  stores the operations and argument position, checking the value on each send.
  An object that needs conversion, a larger scan or result, and any other call
  go to a worker from entry.
  This leaves [routine lookup](../../src/correxxt/src/run/call.rs) in the interpreter.

  A result too long for a handle travels as owned bytes until the selected activity
  is running with its roots installed. It allocates one Rexx string through the
  ordinary text allocator and records it on the message. If the slot would trigger
  collection or the body would exceed this cycle's remaining byte allowance, the
  send goes to a worker from entry. Collection can make `UNINIT` methods
  runnable at the end of the activity, and those methods may call the host.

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

### D-U3. Interrupts

Signal handlers must leave Rexx execution to the interpreter.
On Unix the [handler](../../src/correxxt/src/signal.rs) records pending signals atomically
and writes a byte to the timer's nonblocking wake socket, preserving `errno`.
It must neither allocate nor take a lock. The timer thread requests a HALT in each live
interpreter. On Windows the [console handler](../../src/correxxt/src/signal_windows.rs)
sets a pending flag and wakes the timer for Ctrl+C or Ctrl+Break.

On Unix correxxt installs handlers for SIGINT and SIGTERM when the action is the default
or ignore, and for SIGHUP only when the action is the default. It must preserve a handler
the host has installed. The command keeps its handlers for the life of the process.
A host gets its own actions back when its last `RexxStart` or instance ends, as does a
child after a fork because the timer thread does not survive it.
A signal that no program takes as a HALT goes to the host's actions.

### Forks and activity lifetime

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

### D6. Platform calls

Use `std` for platform operations where it provides the required behaviour. On Unix
prefer `rustix` where `std` falls short, then another safe interface such as `nix`.
For example, the process-wide identity changes in `rxunixsys` need the semantics of the
C library's wrappers. If a host requires a raw call through `libc` or `windows-sys`,
explain the need and confine it to an [approved module](../developing.md#d-u1-unsafe-code).

### D12. Security checks

Every [security manager checkpoint](../../spec/src/environment/security.md) must use the
[common check](../../src/correxxt/src/security.rs) before performing the operation.
The caller supplies the request and its arguments. The common code sends the message to
the applicable manager, checks the reply and propagates errors. If the manager handles
the request, the caller must honour the result without performing the operation again.

### Streams and commands

* The interpreter [buffers standard output](../runtime.md#output) to files and pipes by
  default. It flushes the buffer at exit and before a blocking read from standard input.
* Each interpreter has a shadow environment and current directory, initially supplied by
  the caller or inherited from the process. Relative paths, `VALUE(..., 'ENVIRONMENT')`,
  `DIRECTORY()` and child processes use these shadows.
* A stream's state lives in its object. Files are write-through, reads have a 4 KiB read-ahead,
  and the stream builtins are message sends through a per-activation stream table keyed by
  qualified name. `.File` qualification is lexical and works for paths that do not exist.
* `SAY`, trace output, error reports and input reads route through the `.local` monitors as
  ooRexx's do, with a direct write only while the default route is untouched.
* Commands run through `std::process::Command` with the shadows; stdout and stderr are drained and
  appended where ooRexx's own writes would fall. `cd`, `set`, `unset` and `export` are handled in
  the interpreter.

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
| `correxxt-macros` | optional Rust attributes for session routines, method adapters and package tables |
| `correxxt-inventory` | tables derived mechanically from the ooRexx tree (builtins, error messages) |
| `correxxt` | the interpreter: IR compiler and driver, dispatch, builtins, streams, commands, scheduler; the `rexx`, `rexxc` and `rexx-ir` binaries |
| `correxxt-abi` | classic C layouts and exported function signatures shared by both native libraries |
| `correxxt-api` | context interface tables, native API runtime, value conversion and Rust extension adapters |
| `correxxt-rxapi` | the API service: queues, registries, macrospace; the `rxapi`, `rxqueue` and `rxsubcom` binaries |
| `correxxt-capi` | `librexx.so.4` (`librexx.4.dylib` on macOS): the C entry points, and owner of the API's client state |
| `correxxt-capi-rxapi` | `librexxapi.so.4` (`librexxapi.4.dylib` on macOS): the classic API names, forwarding to `librexx` |
| `correxxt-browser` | the `rexx` command as a WebAssembly module, for a page that runs programs ([WebAssembly](#webassembly)) |
| `correxxt-oracle` | runs a program under an interpreter and captures stdout, stderr and exit status separately |
| `correxxt-extract` | lifts ooTest test methods into standalone programs |
| `correxxt-bench` | the benchmark harness and suite tools |
| `correxxt-spec` | parser and checker for the language specification under `spec/` |
| `correxxt-doctests` | unpublished crate that runs Rust examples in the README and guide |
