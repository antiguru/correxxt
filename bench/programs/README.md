# Benchmark programs

One `.rex` file per performance dimension, each sized to run roughly 0.5-2s under `build/bin/rexx` except
`startup.rex`, which is deliberately as close to instantaneous as a program can be.

| File | Covers |
|---|---|
| `dispatch.rex` | Tight method-send loop: one object, one instance method, 5,000,000 sends |
| `dispatchclass.rex` | The same dimension reached through a class object instead of an instance: one class-method send per pass, 4,000,000 sends. Runs on this crate, where `dispatch.rex` needs `~new` |
| `varlookup.rex` | Plain simple-variable read/write, no stems, 19,000,000 iterations |
| `compound.rex` | Stem/compound-variable access — 500 tails is inside the 100-10,000 range where a compound-variable memo pays off |
| `strings.rex` | `SUBSTR`/`POS`/`CHANGESTR`/concatenation, 3,000,000 iterations |
| `arith.rex` | Decimal arithmetic, alternating `NUMERIC DIGITS 9` and `NUMERIC DIGITS 20` every iteration so both settings are exercised throughout the run rather than only at startup |
| `alloc.rex` | Allocation churn: a fresh `.array` and `.string` every iteration, neither retained past it, sized to force multiple collections |
| `alloc4c.rex` | Allocation churn with no message sends: a new compound-variable tail and a concatenated string every iteration. Not the same axis as `alloc.rex` -- see its own header for what carries over and what does not |
| `parse.rex` | `PARSE` in the shapes a real program uses: a positional pattern, a **variable** pattern, and `PARSE VAR` with several targets. |
| `textnum.rex` | Values that arrive as **text** and are then used as numbers, with fresh handles each iteration so a handle-keyed cache cannot answer from the previous one. |
| `bigdigits.rex` | Arithmetic at `NUMERIC DIGITS 1000` (issue #58): a modular multiply-and-remainder loop over 77-digit values, 20,000 passes, then a series and a Newton iteration whose quotients fill all 1000 digits, and powers. The one axis where an operation's cost grows with its operands. 1.5s on the oracle |
| `decloop.rex` | A **decimal-controlled** `DO` -- `do j=1.3 to 2.6 by 1.3`. `emptyloop.rex` and every other loop here use integer control, and the two are not the same axis |
| `decrender.rex` | The same decimal control plus the renderings a real program performs on the control value (`length(j)`, `j='teapot'`), which is `rexxcps`' inner-loop shape |
| `nop.rex` | The fixed cost every clause pays: a counted loop whose body is 100 `nop` clauses, one per line, so the loop step is amortised over them. 1,000,000 passes |
| `assign.rex` | The same shape with 100 `x = y` clauses, `y` assigned once before the loop: the per-clause cost plus one variable read and one write. 1,000,000 passes |
| `fibcall.rex` | Recursive fib(22) by internal `CALL`, 30 times |
| `fibfunc.rex` | Recursive fib(22) by internal function call, 30 times |
| `sendloop.rex` | An empty `::METHOD` sent 5,000,000 times |
| `exprtree.rex` | Short methods that send one another in turn: a lexer, a parser and an evaluator of small expressions, 4,000 expressions. Sized against this crate (0.6s) |
| `extcall.rex` | `liborxfunction`'s `TestIntArg` called 3,000,000 times; needs the library's directory on `LD_LIBRARY_PATH` |
| `dirread.rex` | Directory entry reads by message and by `[]`, and a `.local` entry read as an environment symbol: the store-backed read path, 200,000 passes. Sized against this crate (0.3s), not the oracle (0.05s) |
| `hashnew.rex` | Hash-collection construction: a `.directory~new`, `.stringtable~new` and `.table~new` per pass, 50,000 passes, none kept. |
| `hashgrow.rex` | Table growth from empty: 200,000 string keys, then 50,000 keys of a class whose `hashCode` answers its string's, three passes. |
| `hashlookup.rex` | A million hits and a million misses on a 16-entry and on a 100,000-entry Directory. |
| `hashchurn.rex` | A million `put`/`remove` cycles on a Table holding at most 8 entries. |
| `hashiter.rex` | 200 passes of `allIndexes`, `supplier` and `DO OVER` over a 10,000-entry StringTable. |
| `hashdup.rex` | A Relation with 20,000 items under one index and 20,000 other indexes: `allAt`, `at` in 1,500 passes, then `remove` of the shared index until it is empty. |
| `hashcopy.rex` | 6,000 `copy` calls of a 10,000-entry Table. |
| `stemchurn.rex` | 50,000 stem tails, 4,000,000 `drop`/re-assign cycles over them, one `DO OVER`. |
| `pkglocal.rex` | An environment symbol read once the running package has a local entry: one `~local` write, then 2,000,000 reads of `.stdout`, which the search reaches after the package local misses. |
| `intcall.rex` | Internal package routines, which run no activation: `SysUtilVersion` and `SysFileExists` of rexxutil, 150,000 passes each. Sized against this crate. |
| `churn.rex` | Body-byte churn over a live set: 20,000 objects held while 100,000 strings of 10,000 bytes are made and dropped, so each collection marks the live set and the byte trigger sets how often one runs. Sized against this crate (0.1s). The oracle takes 2.1s |
| `interpret.rex` | `INTERPRET` of a fragment holding a literal longer than a handle carries inline, 20,000 passes, so each compiles a chunk that interns a heap string. Measured 0.45s on this crate and 0.09s on the oracle |
| `define.rex` | `Class~define` replaces one method 3,000 times, with allocation between defines and some instances held live. Collections release replaced methods that are no longer named or running. Sized against this crate (0.3s) |
| `listops.rex` | `List` operations on a 100,000-item list: rotation through remove-first/append and remove-last/insert-at-front, insert after a handle in the middle and its removal, and walks by `next` and `previous`, 24 passes. Each operation is constant time, so the run is linear in the operation count |
| `traps.rex` | Conditions: a SYNTAX error that `SIGNAL ON` catches in an internal routine, then a user condition that a called routine raises and `CALL ON` traps, 60,000 of each |
| `startup.rex` | `say 1` — cold-start timing (D2's gate), timed separately with `rexx-time`, not through criterion's statistical sampling |
| `pingpong/pingmsg.rex` | Message round trip: `~start` on a new activity and its `~result` awaited, 80,000 times. Recorded against the oracle; in a subdirectory, so the criterion harness does not run it; `callgrind.sh` runs it as `pingmsg` |
| `pingpong/pingsem.rex` | Semaphore post/wait: two activities hand a turn back and forth through two `EventSemaphore`s, 100,000 times each way. As `pingmsg.rex`; `callgrind.sh` runs it by its name |
| `pingpong/pingguard.rex` | GUARD WHEN handoff: two activities pass a turn through one object's variable, each in `GUARD ON WHEN`, 100,000 times each. As `pingmsg.rex`; `callgrind.sh` runs it by its name |
| `heapshape.rex` | Full-GC pause over a ~1M-object graph. It prints its own figures, so the suite reports those rather than timing the process. **The slot strings are wider than seven bytes on purpose**: a shorter one lives in the Rust handle and allocates nothing, which collapses the graph to ~1,001 objects -- see the program's own comment |

## Determinism

Same rule as `corpus/`: byte-identical output on every run of the same interpreter. No `DATE()`,
`TIME()`, process IDs, or unordered iteration. Every program in this directory was run under
`build/bin/rexx` and confirmed to exit 0 with identical output across repeated runs before being
committed.

`heapshape.rex` is the exception and is the reason `NOT_BENCHMARKED` exists: it calls `TIME()` and
prints wall figures, so its output varies between runs by construction. Only its `gc_forced=` line
is byte-stable.

## Sizing

Loop counts were tuned by timing each program directly under `build/bin/rexx` (not through the
criterion harness) and adjusting until each landed between 0.5s and 2s. See
`docs/design/performance.md`.

## Two things this corpus (see `../../corpus/README.md`) learned the hard way, reconfirmed here

`say a"|"b` does not concatenate three values — `"|"b` is read as a **binary string literal** (the
`b` suffix binds to the preceding quote) and the program dies with error 15.4. None of these
programs use that form; string concatenation here uses explicit `||`.

`.integer` and `.rexxinfo` are not usable as environment classes (`.integer` is internal and
unexposed; `.rexxinfo` is an instance, not a class). None of these programs reference either.

## Instruction counts: `callgrind.sh`

`callgrind.sh NAME=BINARY NAME=BINARY...` runs every program here, `pingpong/*.rex` (named
`pingmsg`, `pingsem`, `pingguard`) and `../rexxcps/rexxcps.rex` under callgrind on each binary and prints whole-process instruction
counts, which the budget judges (`-B PCT`), beside the counts less libc.so.6 and ld-linux
(`tools/cgsum.rex`). The tables come from `tools/cgtable.rex` and `tools/walltable.rex`, which
both scripts run with `REXX` (default: the checkout's `target/release/rexx`, from
`cargo build --release -p correxxt -p correxxt-capi -p correxxt-capi-rxapi --lib --bin rexx`;
a debug build works but reads a large callgrind file several times slower).
`rexx tools/layout-pad.rex TREE COUNT` adds never-called functions to a tree's IR driver.
`wallclock.sh NAME=BINARY...` times the same programs, interleaved, or those `PROGRAMS` names
(`PROGRAMS="pingpong/pingmsg pingpong/pingsem pingpong/pingguard"`). With `-x`, the oracle
prints differently for `define` (an instance follows every change to its class, Deviation 110)
and `hashdup` (a Relation answers and removes its oldest entry under an index, the rule
Deviation 33 gives), so the script reports their stdout as differing.
`rexx tools/cgdiff.rex A B` prints per-function differences between two callgrind files.
