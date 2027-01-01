# Decisions

These decisions govern the implementation and maintenance of correxxt.
The [numbered decisions](architecture.md#standing-decisions) state what a change must
preserve, and the [development guide](../developing.md#checks) explains how to check it.
The [language specification](../../spec/src/introduction.md#authority) defines the behaviour a
program can rely on. To reverse a decision, raise the question in an issue and obtain the
project owner's ruling first.

## Semantics

* **The specification is normative; ooRexx is evidence** (2026-10-19). Derive a rule from the
  reference manual, the ANSI standard and the rest of the language, and follow it where ooRexx
  departs. ooRexx has shown artefacts of its implementation often enough (stream positions,
  selector order in `DROP` and `EXPOSE` lists, a `RAISE RETURN` with no result) that matching it
  without a derivation copies its accidents. See `docs/design/testing.md`.
* **A new Deviation needs the owner's ruling before it is written** (2026-10-19). That ooRexx is
  wrong decides what correxxt does; it does not license the difference. Implement the derived
  behaviour, then ask, citing the ruling in the entry.
* **Deep expressions are fixed by their representation, not by limits or worklists** (2026-11-23,
  #609, #69). An expression has no size limit, a fixed width of the compiled form running out
  raises Error 5, there is one evaluator, and a recursive walker is not rewritten with an explicit
  stack. `docs/design/expressions.md` gives the rulings and the reasons.
* **A rule pins an `ADDITIONAL` item only where the program needs it** (2026-11-14, #675). Like a
  number parse error that carries the string that failed to parse, an item is stated only where it
  is needed to understand the error and the program cannot get it otherwise; the rest is
  unspecified under `r[conv.error.additional]`.
* **Evaluation order is specified; error precedence is not** (2026-11-16, #395, #757). An operator
  evaluates its operands left before right, both before it checks either, and a call evaluates its
  arguments from the left (ANSI 7.4, 9.2.1); each control expression of a DO is evaluated and
  checked in its turn, in the written order, as its own operation (ANSI 8.3). An error raised while
  an operand or an argument is evaluated is raised at that point. These stay specified because Rexx
  side effects are observable: a function call in an operand or an argument runs or does not run.
  When the checks of one operation (one operator, one builtin or method invocation, one
  instruction's checks) find more than one fault, which of their errors is raised is unspecified;
  it is the error of one of the faults. The faults include a wrong argument count and an omitted
  required argument. A builtin's conversion of its
  arguments by `STRING` is part of its checks: a call with no fault sends `STRING` to each argument
  from the left before the other checks (`r[bif.index.call.convert]`), and for a call with a fault, whether and
  how many `STRING` sends happen is unspecified. Whether the checks after the first fault are made,
  and so whether the messages they send are sent, is unspecified too; and when an operation finds a
  fault that raises a condition, such as LOSTDIGITS, and one that raises an error, which comes
  first is unspecified, so Deviation 102 is withdrawn. This replaces the precise order of
  2026-11-12, which took ANSI's results (ANSI 4.1 makes them normative) and ooRexx's order where
  ANSI is silent. ooRexx follows ANSI's evaluation order but not its precedence: `LEFT`, `VERIFY`,
  `X2D`, `FORMAT` and `STRIP` check a later argument first, several methods and RexxUtil functions
  check arguments before their count, and it does not keep ANSI's subcodes either, raising 41.1 for
  `1 + 'b'` where ANSI gives 41.2. Java, Python and Rust libraries, Haskell's imprecise exceptions
  and SQL do not specify which of several faults is reported. correxxt keeps ooRexx's precedence
  where it has it, so that comparisons stay quiet, but that is a convenience, not part of the
  contract. Together with the entry below, the contract of an error ends here: a fault is reported,
  by the code and subcode of a fault that is present.
* **An error's contract is its code and subcode** (2026-11-14, #388, #672). The error number and,
  where the specification states one, the subcode are specified. The message text is not, and
  the items of `ADDITIONAL` for an error the interpreter raises are not unless a rule states one.
  Java, Python and Ruby draw the line in the same place: the exception's class and subclass are
  the contract, its message is not, and structured data on it is specified only through a
  documented accessor. A fault that is present is reported by its code and subcode; where an
  operation has several, which of them is reported is unspecified (2026-11-16, see above).
  Objects a program supplies to `RAISE` may be specified to reach the condition unchanged; the
  array the interpreter builds around them is not. Comparisons check only what is specified
  (`docs/design/testing.md`).
  Whether a built-in method is a level of a traceback is unspecified, because a build may not
  have it (2026-11-14, #388); comparisons drop those frame lines.
  For the same reason, whether a condition that a built-in function or method, or a method of
  the class library, raised itself is `PROPAGATED` is unspecified (2026-11-25, #801): the value
  would say which of them a build writes in Rexx, which is a detail of either engine. Leaving a
  user routine or method and RAISE PROPAGATE stay specified, also when a built-in carries the
  condition from user code it called to the trap.
* **Standard output is buffered, with a switch to write it unbuffered** (2026-11-15, #706,
  #721). A standard output that is not a terminal is handed over in blocks, and its order against
  what native code writes itself is unspecified (Deviation 40). `REXX_UNBUFFERED` or `rexx -u`
  writes each write as it is made, which is ooRexx's order. Python draws the line in the same
  place, with `PYTHONUNBUFFERED` and `-u`. Handing the buffer over at every entry into native
  code and every return from it would keep ooRexx's order unasked, but costs a write per call,
  and per clause where an RXHLT or RXTRC exit is registered.
* **Interpreter instances share no objects** (2026-11-20, #731, Deviation 85). Each instance
  owns its objects and collects them alone, so a reference one instance hands out names nothing
  in another. Sharing them, as ooRexx does, would need a collector that sees the roots of every
  instance at once, or a handle that keeps an object of one instance alive from another, and
  either would tie the instances' lifetimes and collections together. BSF4ooRexx's tests that
  reach one instance's objects from a second are listed as expected failures. One exception
  (2026-11-25, #1050): a handle that carries its value, an integer, a string of at most 7 bytes
  or `.nil`, names that same value in every instance. Such a value is no object of either
  instance, and native code may keep its handle across calls because ooSQLite does (it caches
  `lastErrCode` and its NULL text that way); decoding it needs no table, so it decodes the same
  anywhere. The [native handle rules](native-api.md#d5-native-handles) describe how the
  implementation distinguishes heap references. For a numbered handle on a 32-bit target,
  the isolation guarantee applies while its number is held; a stale numbered handle can name
  a later object after its number is reused.
* **Comparing a `DateTime`, `TimeSpan` or `File` with an object of another class** (2026-11-15,
  #74, Deviation 126). `compareTo` and the ordering operators raise `SYNTAX 88.914`, since any
  order between the two would be arbitrary. The equality operators answer not equal, as ooRexx
  does: a hash collection compares the indexes whose hash codes collide with `==`, so a raise there
  would make holding such an object beside one of another class fail by chance.
* **A collection finds the very object it stores without asking `==`** (2026-11-15, #74,
  Deviation 78 withdrawn). A lookup or a search compares identity first and sends `==` only to
  another object, as ooRexx does, and as Python's containers and Java's `HashMap` do: an object
  is taken to equal itself, whatever its `==` answers.
* **A builtin's conversion of its arguments is part of its checks** (2026-11-16, Deviation 170
  withdrawn). A call with no fault sends `STRING` to each object argument from the left before the
  other checks, as ooRexx does; a sweep of the no-fault calls found no difference in the sends.
  For a call with a fault, whether and how many sends happen stays unspecified.
* **Method lookup is live** (2026-11-13, #141, #624, Deviation 110). An object sees every later
  change to its class, superclasses and mixins, as in Smalltalk, from which ooRexx's object model
  descends.
* **Hash collections iterate in insertion order** (2026-11-12, #36, Deviation 33). Every hash
  collection yields its entries in the order they were first put: a `put` that replaces an item
  keeps its entry in place, and an entry removed and put again comes last. Where several entries
  share an index or hold equal items, lookups and removals act on the oldest, and lists of them
  answer oldest first. ooRexx's order follows its bucket layout; it acts on the newest of several
  entries at one index and searches items in its storage order. The order is specified rather than
  left to the implementation, because a deterministic order that ships becomes a contract in
  practice, as Python's dict did between 3.6 and 3.7. A string's hash code is a keyed hash of its
  characters under a seed drawn for each run, and a stem's tail map and the index store of a
  collection whose indexes are string values (`Directory`, `StringTable`, `Properties`) are keyed
  from the same seed, so a program cannot choose many string keys of a hash collection, or many
  tails of a stem, that share one probe path. No program sees the hashes of those two, so they use a
  faster keyed function than the hash code's (2026-12-09, #1491). The other maps keyed by names a
  program picks, the variables that `INTERPRET` and `VALUE` create and a stem's exposed tails, are
  not keyed. The seed shows only in `hashCode` answers, never in an order or in which entry a lookup
  finds. For objects that break the `hashCode` contract, whether a lookup finds an entry is
  unspecified (2026-11-16), and so is which entry a search acts on when an `==` or `hashCode` it
  sends changes the collection.
* **What the host decides is the host's** (2026-11-16, #215, #759). Where a result comes from
  the host system (an `errno` number, a C library's error text, a time zone's name), a rule
  states it by the error's name where the name is the same on every host (`EAGAIN`, not 11), and
  otherwise as the host's value, with a test expectation per host. correxxt does not translate
  one host's values into another's. Linux is the reference host the specification's examples
  show.
* **When a finalizer runs is unspecified** (2026-09-01). Anything that depends on the order of
  garbage collection only has to be one of the possible orders.
* **Behaviour when memory runs out is best effort** (2026-08-14). ooRexx's limits depend on the
  platform and the allocator, so they are not a target, and the ordinary path pays nothing to
  match them. A failure is still reported rather than aborting where that costs nothing.
* **The heap limit counts what the collector counts** (2026-11-25, #840). `REXX_HEAP_LIMIT`
  and `Invocation::with_heap_limit` bound the body bytes the heap holds, as the JVM's `-Xmx`
  bounds its object heap: the figure each collection recomputes from the survivors, so it does not
  drift, at the price of precision between collections. A counting global allocator would be exact
  but is one per process, where the limit is per interpreter.

## Licence and sources

* **No text under ooRexx's licence enters the repository** (2026-11-05, enforced by #216).
  correxxt is MIT OR Apache-2.0. The specification is written in our own words and cites the
  reference manual and the ANSI standard by section. A short name with no other natural wording
  may coincide with ooRexx's (2026-11-08). The one exception is the REXXCPS benchmark in
  `bench/rexxcps/`, which stays under its own licence, with its notices and the licence text beside
  it, and goes into no binary or package (2026-12-25).
* **Error message texts are correxxt's own data** (2026-11-14, #388). The texts live in the
  inventory crate's message files, written to `STYLE.md`. A text keeps ooRexx's wording only where
  it is ANSI's, is one of the canonical phrases with names filled in, or is a plain statement a
  writer given only the code's meaning would produce nearly word for word; every other text is
  written fresh, even where ooRexx's sentence reads well. Kinds of fault that several codes share
  use one phrase, even where ANSI or ooRexx word them differently. The tools that compared texts
  with ooRexx's catalogue while the texts were written do not stay in the source, and no tool
  compares them afterwards: a one-time scan found the remaining quotations, and its method and
  limit are in `docs/developing.md`.
* **Recorded oracle runs hold no text of ooRexx's** (2026-11-14, #388). An error line in a recorded
  run keeps its code and drops the text after it, which is the part the comparisons ignore.
  Comparisons cut the same parts of a live run by structure, never by matching ooRexx's wording.
* **A regular build does not read `third_party/`** (2026-11-13, #388). Tables derived from ooRexx
  are checked in, with a CI job that checks them against the pinned revision. The C and C++
  headers in `include/` are generated from the Rust layout definitions, in a per-platform layout
  that holds Unix content only so far. The `build`, `shard`, `doctest`, `clippy` and `jit` CI
  jobs run on a checkout without the submodule. `build`, `doctest`, `clippy`, `jit` and `msrv-standalone` keep
  a cargo cache that no job with the submodule saved, and `shard` keeps none, so a build script
  that reads the tree fails there. Tests that need the tree are held out of that run by a filter
  that names each one with its reason, not skipped at run time.
* **`include/` declares the names of ooRexx's headers, and no others** (2026-11-14, #650, #712).
  A CI job diffs every name both ways and fails on a difference that the script does not list with
  a reason. The eight exports the pinned headers leave undeclared stay undeclared in `include/`;
  the libraries export them, and `src/capi/tests/link.rs` finds them by symbol, since the ABI
  dump has no declaration to measure. Declaring them would add names that ooRexx's headers lack,
  which the diff exists to prevent. `RexxConditionData` is declared, with a `repr(C)` twin that the
  ABI dump measures.
* **C gets declarations, C++ gets contexts** (2026-11-14, #661). C code may use the headers'
  declarations, entry tables and routines that need no context; a library that calls the
  interpreter through a context is written in C++. ooRexx's own headers already stop C at the
  same point.
* **The headers fix three macros that were broken in ooRexx's** (2026-11-14, #691).
  `SET_REXX_VALUE` sets the type code and the value, `SSIZE_MIN` is the least `ssize_t`, and the
  routine and method macros cast each descriptor value to the parameter type, so a C method can
  take `OSELF`. ooRexx r14305 fixes all three in its own headers (upstream bug #2288), with a
  `SET_REXX_VALUE` that is a block where correxxt's is an expression, and with `value_OSELF` a
  `RexxObjectPtr`, as correxxt's is. These are fixes, not Deviations.
* **The language level is the one correxxt implements, and it implements the pinned one's**
  (2026-11-17, #796; ruled by the owner on 2026-11-27, #804). `REXX_CURRENT_LANGUAGE_LEVEL`,
  `LanguageLevel`, `.RexxInfo~languageLevel` and `PARSE VERSION` answer the level whose features
  correxxt has, so a program that asks for the level is not told features are there that are
  not. correxxt answers 6.07, the pinned ooRexx's level: it has the forms that rexxc
  records as needing 6.07 (`r[env.invocation.rexxc.required-level]`) and the native `Throw` and
  `ThrowObject` members. A pin of a later level moves correxxt's level once that level's
  features are in.
* **Experimental language features are a nightly channel, and the one standing Deviation covers
  them** (2026-11-28). A package opts in with `::OPTIONS EXPERIMENTAL name`; only a build with the
  `nightly` Cargo feature accepts the option, and the stable build, which releases ship, refuses
  it with `SYNTAX 25.924` exactly as ooRexx does. That `cfg` is the only one: the code of every
  feature is compiled into both builds and only the gate differs, so CI never leaves code on the
  stable build uncompiled. A feature's faults use codes ooRexx already defines (25.924, and error 15
  for `UNICODE_LITERALS`), because `errors.tsv` comes from the pinned ooRexx and holds no code of
  correxxt's own. The Deviation, 186, and
  the choice of 25.924 were ruled by the owner. If ooRexx adopts an equivalent feature, correxxt
  follows ooRexx's form. A feature that changes what valid text means keeps its opt-in after it is
  stabilised, since making it the default would change programs that never opted in.
  `docs/design/experimental.md` has the design and `spec/src/experimental/` the rules.
* **ooSockets ships on the nightly channel only** (2026-12-20, owner). A nightly build ships
  `oosockets.cls` and its native library `oosockets`; the stable build, which releases ship, has
  neither, so `::REQUIRES "oosockets.cls"` there is 43.901 unless a file of that name is on the
  search path, and a native bound from `oosockets` is 98.903. ooRexx's 5.3.0 release does not
  ship ooSockets, which is left for 5.4.0. The stable build matches ooRexx's releases, so this
  needs no Deviation. The classic socket libraries, `rxsock` and `rxunixsys`, and their
  packages (`socket.cls`, `streamsocket.cls`, `mime.cls`, `smtp.cls`) stay on both builds. The
  pinned ooRexx has no `oosockets.cls`, so nightly carries correxxt's copy as an incubator
  package, and nothing compares it with ooRexx.
  `docs/design/experimental.md` (Nightly-only packages) has the design and
  `r[oosockets.index.nightly]` the rule.

## Performance

* **The budget guards obvious regressions** (2026-10-19). Small drift is reported, not fixed for
  its own sake; a targeted performance round handles it.
* **The speed of a traced program is not a target** (2026-10-19). What counts is what tracing
  support costs a program that does not trace.
* **Hot loops may be compiled with Cranelift, behind the `jit` feature** (2026-11-20, #842). The
  `unsafe` this needs is granted to [`jit.rs` under D-U5](architecture.md#d-u5-generated-code), and the Cranelift crates are a dependency of
  the feature only, off by default. The feature may need a newer Rust than the workspace's
  `rust-version`, which the default build keeps (2026-11-20). `INTERPRET`ed code is never compiled: each execution would
  compile afresh, and it is not expected to be fast.

## Releases and stability

Ruled by the owner on 2026-12-03 (#1164). [Compatibility between releases](../compatibility.md) states the promise to users.

* **The C API keeps ooRexx's promise and no other.** An extension built against an earlier
  release's headers runs on a later one; a bump of the pinned ooRexx may raise the interface
  versions and keeps the members an earlier version has. The `.so.4` names change only if
  ooRexx's do.
* **Releases follow semantic versioning, and the crates go to crates.io.** The documents say what
  the compatibility covers, not which change takes which increment; before 1.0 a minor increment
  is a major one, as Cargo reads it. Publishing may be automated with release-plz.
* **Every workspace crate without `publish = false` is published** (2026-12-09, #1455). The
  set includes `correxxt-upstream`, its table regenerator included, because `correxxt-inventory`
  builds against it. The tool and test crates (`bench`, `extract`,
  `oracle`, `spec`) stay unpublished.
* **Only `-u`, `REXX_UNBUFFERED`, `REXX_HEAP_LIMIT` and `REXX_API_DIR` are stable among the
  options and variables the specification does not otherwise define.** The user guide lists the
  others users can set as unstable.
* **Compiled images carry no promise across releases.** An image holds checked source, so
  reading an older format would be cheap; the ruling is not to promise it.
* **Behaviour is the specification and `deviations.md` at the tag.**

## Code and pull requests

* **Comments cite the specification** (#389, lint #415). A comment states what the code does and
  why, by rule id. ooRexx is named only in comparison tests, fixtures, Deviation and defect
  entries, and where the specification has a gap.
* **No measurements in code comments** (#594). A comment states the invariant and why it holds;
  numbers and history go in the pull request body, which becomes the squash commit.
* **Pull requests are drafts, described as merged.** The body describes what the change contains,
  not how it came about, and carries no session link. Pull requests that touch the same files
  form one linear stack, so each can merge without conflicting with the next.
* **Work not done in a pull request becomes an issue** (2026-11-24). A finding, follow-up or
  deferred case that the pull request does not fix is filed as an issue, or added to an existing
  one, and the pull request names it. Odd behaviour is checked against the specification first:
  documented behaviour is not an issue.
* **A toolchain migration also builds on Rust 1.98** (2026-11-12). CI follows stable, and people
  build with older toolchains.
* `unsafe` and macros beyond small mechanical code need the owner's approval
  (`docs/developing.md`).
  The [January 1 approval](https://github.com/antiguru/correxxt/issues/227#issuecomment-8284001871)
  covers the optional `correxxt-macros` attribute for session routine registration.
  For native packages ([#227](https://github.com/antiguru/correxxt/issues/227)), the owner
  approved the [extension module](../../src/api/src/extension.rs) under D-U1. It owns the
  `RexxGetPackage` export, the immutable tables it returns and the two types of callbacks.
  Handles, descriptor pointers and context calls stay inside the module. The Rust routines
  and methods receive owned values.

## Native conversions and system libraries

### D-U6. Pointer strings

For a `POINTERSTRING` argument, correxxt must accept the pointer spellings that the
host C library reads with `sscanf(text, "0x%p", &pointer)`. The host decides what
`%p` accepts, so a parser based on one platform's results can disagree on another.
The [approval of 2026-12-08](https://github.com/antiguru/correxxt/issues/1183) covers
this call in [`scan.rs`](../../src/api/src/scan.rs). The format must request exactly
one pointer, and both strings must remain NUL-terminated and live until the call returns.

### D-U7. SysCrypt

`SysCrypt` must use the host's implementation so that the host determines which settings
it accepts. On Linux, correxxt loads the system crypt library with `rxunixsys` and
calls `crypt_r` with storage private to that call. On macOS, `crypt` returns shared
storage, so correxxt must hold its lock until it has copied the result. This lock
serialises calls made by correxxt alone. The
[approval of 2026-12-23](https://github.com/antiguru/correxxt/issues/2107) covers these
calls in [`crypt.rs`](../../src/api/src/crypt.rs).

## Interactive RAISE and FINALLY (#1525)

Moritz gave these rulings during review of the pin bump. They apply to different
points in condition delivery.

* With no local CATCH, a HALT raised by a line typed at a pause unwinds the
  stopped block, runs FINALLY, and reaches the caller as error 4. Resuming the
  body would discard the typed RAISE. This is the protected-block case of
  Deviation 151. The existing trace-prompt error rules still apply.
* For a clause that queues NOTREADY and takes SIGNAL ON SYNTAX, adopt r13934.
  FINALLY runs as part of leaving the block. The first executable clause at
  the original SIGNAL label runs before the queued CALL. This supersedes the
  earlier r13929 order recorded under Deviation 190.
* When a CALL handler exits, discard the remaining old queue in every
  activation, superseding #1357's Deviation 200 distinction. In the stacked
  ERROR/NOTREADY example the ERROR handler runs first under #1504 and exits
  with 6. Earlier correxxt subsequently ran NOTREADY, whose EXIT changed the
  result to 5. Moritz confirmed the change after comparing those results.
* When a separate handler raises HALT or USER and a SIGNAL trap is armed,
  take the SIGNAL immediately (Deviation 209). Only a pending CALL waits for
  the next clause boundary. With the CALL first queued inside FINALLY, the
  next cleanup instruction and the trap's SIGL distinguish the two behaviours.
  The post-FINALLY case follows the same rule as delivery between ordinary
  clauses. With and without FINALLY, correxxt reports the completed clause
  (SIGL 11) and r13934 reports the following EXIT (SIGL 12).
