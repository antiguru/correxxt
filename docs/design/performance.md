# Performance

## D9. Performance regressions

A regression check must compare the same workload on the proposed build and a pinned
baseline of correxxt. Check that both runs produce the same results before comparing
[retired instructions](#measuring-a-change-of-our-own). Report the change for each program
so a gain on one cannot hide a regression on another. The [performance budget](decisions.md#performance)
guards against large regressions and leaves small changes visible for investigation.

A [comparison with ooRexx](#measuring-against-oorexx) asks how long each interpreter
takes to finish the same job. Use cycles or elapsed time for that comparison.
The two interpreters do different amounts of work per instruction, so an instruction
count ratio cannot answer the timing question. Identify both builds and the workload
when reporting the result.

## Measuring a change of our own

Instruction counts tend to vary less than elapsed time on a busy host. Check how much
the counts vary on an unchanged workload before interpreting a small difference.
A program the change cannot affect provides a control. If that program moves too,
investigate the measurement before attributing the change to the patch.

1. Build both arms from committed trees into separate target directories, and compare the binaries'
   `sha256sum`. A clean `git status` says nothing about what is in `target/`.
2. Run `bench/programs/callgrind.sh base=A head=B` (whole-process instruction counts per
   program, with and without libc; `-B PCT` fails a delta over PCT), or
   `perf stat -e instructions:u` with one event per run, so nothing is multiplexed.
3. Compare the control program across the two builds.
4. Check stdout is identical between arms; a number from a run that did different work compares
   nothing.
5. Before building an optimisation, ablate to its ceiling: make the thing free, unsoundly if need
   be, and measure. If the ceiling is small, stop.
6. Profile on the event you are bound by. The interpreter is instruction-bound, so sample with
   `perf record -e instructions:u`; cycle sampling ranks the wrong things. Use `cycles:pp` before
   blaming one instruction, and expand inlined frames before calling a profile flat.
7. To price a struct's size, pad it with a `[u8; N]` field and measure the slope.

A regression check is `callgrind.sh` against a pinned binary of the last accepted state; the
budget is a small whole-process percentage per program, so cumulative drift is visible.

## Measuring against ooRexx

* Compare in **cycles or wall clock**, never instructions: the two interpreters do different work
  per instruction (ooRexx allocates an integer object per operation; correxxt keeps small integers
  in the handle), so an instruction ratio is not a ratio of anything.
* ooRexx must be an **-O3 build** (CMake `Release`, as `scripts/setup-third-party.sh` makes) of the
  version correxxt tracks. An `-O0` build makes correxxt look 3x faster; `RelWithDebInfo` (`-O2
  -g`) is close enough to look plausible and is still not comparable. Check `parse version` and the
  build flags before trusting a ratio.
* Interleave the two interpreters run by run, from a fresh empty directory, with the same memory
  cap on both. `bench/programs/wallclock.sh -x PROGRAMS` adds an `oracle` arm;
  `rexx-bench-suite` counts cycles and instructions on the same runs as the wall times.
* Report a figure with its date, both builds' identities and the ooRexx optimisation level, in
  the pull request or issue it supports: a figure is true of the two builds it was taken on.
* Where correxxt is slower, look first at what correxxt itself executes, with an instruction
  profile of correxxt alone (step 6 above), and then at stalls; the comparison between the two
  stays in cycles or wall clock.

## Guarded methods

The experimental `correxxt/adaptive` feature counts entries to each resolved method body
across callers. It works independently of `correxxt/jit`. Both are off by default. To measure
the interaction, compare the default release, each feature separately and both together.
Use the same input and include preparation in the measurement. The expression parser in
[`exprtree.rex`](../../bench/programs/exprtree.rex) exercises conditional returns.

During the first 120 entries the plan only counts. For the next eight it checks that the
callers supply the same number of arguments, with no omissions and at most four positions.
It reads the existing argument slice and keeps no object references. An unsuitable sample
starts another warmup. If lowering discovers a different required argument count, the plan
remembers that count for the next sample. The feedback fits in the previous four-byte
counter. An installed recipe or a structurally rejected body stops sampling.

The sample controls when to try lowering. Each execution still checks the arguments and
guards the chosen path. A later caller with omitted or extra arguments uses ordinary
method entry, which implements the full rules of `USE ARG`.

After a suitable sample the interpreter tries to lower the untraced IR to a short list of
operations. It can read arguments and exposed fields, evaluate simple expressions, take a
conditional return and follow one level of specialized Rexx sends. The plan owns the list
and retains the chunk containing its send and class lookup sites. Each nested send checks
the receiver's own methods and uses the ordinary lookup memo, including its invalidation
checks. A send from a compiled loop can therefore finish in the host callback without
parking the loop to run the callee.

The shortcut is limited to operations that can be abandoned before any visible effect.
It declines when tracing, a lock, security checks or a pending poll require ordinary entry.
It reserves no activation and commits the selected path's clause and activation counts
only on success. On a miss, the ordinary method starts at its first clause. Repeated
misses space out further attempts, so a site can recover when its receiver changes.

## Where to specialize and where to resume

Keep the original Rexx operations, clause boundaries and source positions as the reference
for both execution and recovery. A rewrite can be shared if it is valid for every execution
of that code, including the state visible at each exit. Keep a mapping to the original
operations if the rewrite changes their positions.

Fork at the first assumption that needs a runtime check. For example, a resolved target
observed at a send belongs to a version owned by the interpreter, even if every observation
agrees. Guard the receiver and the current lookup before using the target. One such version
is enough to try monomorphic dispatch. A miss can use the generic path. Keep the version
and its counters out of shared code so another interpreter can make a different choice.

Choose the recovery point **before** moving or dropping an operation.

* Before a visible effect, the guarded method above can discard its private values and
  restart at entry. This requires that no condition, trace event or charge has escaped.
* After a call, resume the caller at the first unexecuted operation. For example, in
  `x = i + o~next(i) + 3`, keep the left operand, deliver the answer once, and finish
  the addition even if the send changed the receiver's methods. Restarting the assignment
  could run `next` twice.

For a parked compiled loop, the parked level retains the caller's chunk and rooted registers.
The activation retains its variables, settings and control state. `ParkedCall` records the
opening operation and instruction index for source attribution, the already charged clause,
its end, the next operation and the pending delivery. The driver handles a failed call at
that clause. On success it delivers the answer before considering native re-entry.
`JitResume` checks the loop, region, register frame and delivery against the chunk. The
compiled loop must also have an entry for that exact operation. If the checks fail the
driver still has the open clause and registers. No native stack or slot pointer survives
the call.

A future version that removes a frame or keeps a value only in a native register must
provide the missing state at each exit, including roots across collection and any pending
argument or header values. Until it can do that, end the version before the effect.

## Optimizing the shared operations

The effect of a Rexx operation is a starting point for a proof. Treat unknown operations
as barriers. A call can allocate, fail, run Rexx, expose variables, change dispatch or
suspend the activity. Even a read can run a `NOVALUE` hook. A trace can observe a value
whose only explicit consumer has disappeared.

* **Constant folding.** The adaptive lowerer can replace a whole expression of immediate
  literals, strict byte comparisons and valid logical operations with its result. For
  example, `'01' == 1` is false. It leaves the branch and clause charges in place and
  keeps the original stream for tracing and recovery. General arithmetic needs a proof
  about `DIGITS`, `FORM`, `LOSTDIGITS` and error order. Non-strict comparisons can also
  depend on `FUZZ`.
* **Constant propagation and inlining.** A literal definition can replace a use if it
  dominates the use and every path preserves the value, its spelling and any observable
  identity. A constant symbol such as `1e5` has the spelling `1E5`. A message returning
  a constant still needs a target guard and a proof that skipping the call preserves
  its effects. Observing one target during warmup cannot establish either fact.
* **Dead stores.** Begin with private temporaries. A later overwrite must cover every
  path before a read or exit, including condition handlers. Keep any effects of computing
  the discarded value. For a named variable, rule out observation through `EXPOSE`,
  references, dynamic lookup, `INTERPRET`, tracing and native variable access. If an
  exit needs the old value, either keep the store or describe how to recover that value.

The latter two are criteria for future passes. The current fold consumes the shared
operations while building a recipe and leaves the immutable chunk unchanged.

## The bench suite

`bench/programs/` holds one program per dimension: `dispatch`, `dispatchclass`, `sendloop`,
`exprtree` (short methods that send one another in turn),
`varlookup`, `compound`, `strings`, `arith`, `bigdigits` (`NUMERIC DIGITS 1000`), `textnum`,
`decloop`, `decrender`, `parse`, `alloc`, `alloc4c`, `churn`, `heapshape` (full-GC pause), `nop`
and `assign` (per-clause cost), `fibcall`,
`fibfunc`, `intcall`, `extcall` (a native extension call), `dirread`, `hashnew`, `hashgrow`,
`hashlookup`, `hashchurn`, `hashiter`, `hashdup`, `hashcopy` (the hash store) and `stemchurn` (stem
tails), `pkglocal`,
`interpret`, `define`, `listops` (`List` operations at the ends and after a handle), `startup`, and `pingpong/` (message, semaphore and guard handoffs between
activities). `bench/rexxcps/rexxcps.rex` is REXXCPS with fixed loop counts, so both sides do
identical work. Each program's output is deterministic, and the README says what each covers.

`src/bench` has the tools: `rexx-bench-suite` (interleaved correxxt against ooRexx
with counters), `rexx-arms` (two builds of correxxt, instruction counts), `rexx-time` (cold
start) and `rexx-bench-band` (run-to-run spread of one comparison).

## Measured ceilings

What an optimisation could win at best, measured before building it (step 5 above). Instruction
counts at `9a290e1`, release builds, whole process; startup is 19M and is left in.

**Specialising PARSE templates** (2026-11-19). Skipping the template walk entirely, while keeping
the source read, the piece strings and the stores, saved 8.3% on `parse` and 1.3% on `rexxcps`:
`PARSE` costs its strings, allocations and collections, not its interpretation. Blanking every
target (no pieces built) saved 45% and 9.4%, which is not a reachable bound.

**Entering and leaving a method** (2026-12-31). A send of `use arg a, b` and `return a + b` from a
loop retired about 3,800 instructions at `73a74f5`, 2,200 of them around the body. Resolving the
send took 270, building the activation 940, switching the driver to the callee's body and back 560,
and ending the activation and delivering the answer 450. Two methods sent in turn cost more: the
name and the plan were kept for the last send only, so every send allocated its name and hashed for
its plan. In `exprtree`, 82% of the sends did. Keeping the name on the body's plan,
finding the plan by index and reusing ended calls' argument lists brought the 940 to 670, or from
1,230 to 670 for two methods in turn. That saved 5% on the first shape, 12% on the second and 7% on
`exprtree`. The rest is spread over some forty field writes with nothing that stands out, so the
switch between bodies is the next place to look.

## Tried and rejected

* **A bytecode VM replacing the execution core**: ooRexx is a tree walker of the same family, and
  the VM spike's speedups were measured on a design that could not run `CALL`, `INTERPRET` or `DROP`.
* **Cutting op dispatch or fusing ops**: removing a third of all executed ops is worth under 2%.
* **Stripping per-clause bookkeeping**: bounded at 19% on `varlookup` and about 5% elsewhere, and it
  breaks `rexxcps`.
* **Clearing only the registers the previous clause wrote** (a per-clause bound on the register
  clear at clause opening): -0.1% instructions on a 20k-line word count. The clear is already a
  four-wide SSE store loop over about four registers per clause, so its cost is per-clause setup,
  not width.
* **Folding a clause's opening (line, indent, register top) into `Op::Clause`**: `Op` is held at
  16 bytes, and the line and indent need 8 bytes where 4 are spare, so the table lookup stays.
* **Passing the clause's trace-all flag in from the clause opening's read of the setting** instead
  of reading it again on entry: `emptyloop` +0.9%, `rexxcps` +0.3%. Holding the value live across
  the opening costs more than the second read.
* **A cached frame and exposure for variable reads**: a read is about 19 instructions already, so
  the ceiling is about 0.3% on a word count, and every site that takes the activation mutably
  would have to invalidate the copy.
* **Cheaper temp rooting**: removing it outright is a 1.4% ceiling.
* **Pointer-based heap addressing** and a **columnar heap layout**: heap representation is low
  single digits of ordinary programs.
* **A chunked slot table** so slots never move: +370M instructions on `rexxcps` to save 6 MB of
  copying, and the generation check stays because slots are still recycled.
* **`smallvec` for decimal digits** and **`compact_bytes` for short strings**: a safe hand-rolled
  inline enum gives more inline capacity at the same width.
* **A side arena or out-of-line storage for long strings**: helps 7 of 12 million string creations
  on `rexxcps`.
* **Pooling `PARSE` buffers**: every probe about 3% slower.
* **Reusing the byte buffers of swept long strings** (wordfreq frees 0.64M strings of 70 to 130
  bytes): the drop is a real `free()`, and three ways of keeping the buffer cost more than they
  saved.
  * A pool the sweep fills and string construction draws from: wordfreq -1.1% only when
    concatenation draws from it too, but churn +2.3% and heapshape +1.0%. That cost is the sweep
    loop's code generation, not its work: carrying the pool through the loop with the loop body
    unchanged already costs heapshape +1.0%.
  * A thread-local pool filled by a `Drop` impl on `Bytes`, which leaves the sweep alone: slower
    everywhere (strproc +1.0%, heapshape +1.0%).
  * Refilling an empty `take_result_buffer` from the pool: churn +2.7%, since a small reused
    buffer then grows to the 10 KB `copies` result.
* **A separate untraced `PARSE` walk** (source, triggers and targets with every trace gate
  dropped): `parse.rex` +4.4% instructions. What a `PARSE` costs past its logic is the template
  loop's preheader, where the compiler hoists and spills addresses into the interpreter; moving
  the per-trigger or traced per-target work out of line moves that cost rather than removing it.
* **Inlining `try_text`'s heap-string case** into its callers: `strings` -0.3%, `parse` +0.65%,
  `rexxcps` +1.2%.
* **Atomic quickening slots**: a cost per pass on `arith` for a `Sync` property `Chunk` does not
  have anyway.
* **Boxing a rarely populated `Activation` field**: it was hot, and boxing cost 2%; a better hasher
  for it won 8.8%.
* **`#[inline(never)]` on the byte-string constructors** to undo a layout shift: an out-of-line call
  on every string construction for a movement that was not attributable.
* **A C allocator (mimalloc, jemalloc)**: not pursued; it links C into a pure-Rust build.
* **A shared keyword `SymbolTable` behind a second `HashMap`** (look up the chunk's own map, then
  the base's): hashing twice cost `startup` +0.8% instructions. The shared table is a copied
  linear-probing index instead, one hash per lookup. Likewise a `BySymbol` table split into two
  runs with a cold fallback cost `compound` +1.2%; one run with an offset costs +0.3%.
* **Upper-casing a class name on the stack in `ClassRegistry::lookup`**: it removed the `String`
  allocation and still cost 2.6% more instructions on `dirread`; the hot callers keep their
  resolved classes against the ancestry stamp instead.
* **Memoising `ClassRegistry::is_a`**: once the hash collections classify a class once per
  ancestry stamp, `is_a` is at most 0.4% of any bench program (`pingmsg`).
