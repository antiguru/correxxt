# Performance

## Measuring a change of our own

Compare two builds of interrexx by **retired instructions**, not wall clock. Instruction counts
reproduce to several significant figures; wall clock on a busy host moves several percent and has
inverted the sign of a 2% change.

1. Build both arms from committed trees into separate target directories, and compare the binaries'
   `sha256sum`. A clean `git status` says nothing about what is in `target/`.
2. Run `bench/programs/callgrind.sh base=A head=B` (whole-process instruction counts per
   program, with and without libc; `-B PCT` fails a delta over PCT), or
   `perf stat -e instructions:u` with one event per run, so nothing is multiplexed.
3. Read a program the change cannot reach as a control. If it moves, the measurement is noise.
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
  per instruction (ooRexx allocates an integer object per operation; interrexx keeps small integers
  in the handle), so an instruction ratio is not a ratio of anything.
* ooRexx must be an **-O3 build** (CMake `Release`, as `scripts/setup-third-party.sh` makes) of the
  version interrexx tracks. An `-O0` build makes interrexx look 3x faster; `RelWithDebInfo` (`-O2
  -g`) is close enough to look plausible and is still not comparable. Check `parse version` and the
  build flags before trusting a ratio.
* Interleave the two interpreters run by run, from a fresh empty directory, with the same memory
  cap on both. `bench/programs/wallclock.sh -x PROGRAMS` adds an `oracle` arm;
  `rexx-bench-suite` counts cycles and instructions on the same runs as the wall times.
* Report a figure with its date, both builds' identities and the ooRexx optimisation level.

## The bench suite

`bench/programs/` holds one program per dimension: `dispatch`, `dispatchclass`, `sendloop`,
`varlookup`, `compound`, `strings`, `arith`, `bigdigits` (`NUMERIC DIGITS 1000`), `textnum`,
`decloop`, `decrender`, `parse`, `alloc`, `alloc4c`, `churn`, `heapshape` (full-GC pause), `nop`
and `assign` (per-clause cost), `fibcall`,
`fibfunc`, `intcall`, `extcall` (a native extension call), `dirread`, `hashnew`, `hashgrow`,
`hashlookup`, `hashchurn`, `hashiter`, `hashdup`, `hashcopy` (the hash store) and `stemchurn` (stem
tails), `pkglocal`,
`interpret`, `define`, `listops` (`List` operations at the ends and after a handle), `startup`, and `pingpong/` (message, semaphore and guard handoffs between
activities). `bench/rexxcps/rexxcps.rex` is REXXCPS with fixed loop counts, so both sides do
identical work. Each program's output is deterministic, and the README says what each covers.

`src/bench` has the tools: `rexx-bench-suite` (interleaved interrexx against ooRexx
with counters), `rexx-arms` (two builds of interrexx, instruction counts), `rexx-time` (cold
start) and `rexx-bench-band` (run-to-run spread of one comparison).

## Current figures

Wall clock against an ooRexx 5.3 build, measured 2026-09-10 at `8565dcfa8`; interleaved, three
repetitions, median. Below 1.00x interrexx is faster.

| program | ratio | program | ratio |
|---|---:|---|---:|
| `emptyloop` | 0.61x | `dispatch` | 1.78x |
| `alloc4c` | 0.62x | `strings` | 1.80x |
| `compound` | 0.63x | `dispatchclass` | 1.81x |
| `varlookup` | 0.76x | `alloc` | 1.81x |
| `arith` | 1.17x | `rexxcps` (clauses/s) | 1.97x |
| `startup` | 1.73x | | |

The most recent run counting cycles on both sides (2026-08-20, at `d90de68e3`) gave cycle ratios of
0.57x `alloc4c`, 0.53x `compound`, 0.60x `emptyloop`, 0.71x `varlookup`, 1.15x `arith` and 1.23x
`strings`. Where interrexx is slower the gap is retired instructions in value operations
(allocation, string materialisation, `PARSE`, decimal loop control); it has fewer cache and branch
misses than ooRexx on every axis measured except L1i.

## Measured ceilings

What an optimisation could win at best, measured before building it (step 5 above). Instruction
counts at `9a290e1`, release builds, whole process; startup is 19M and is left in.

**Specialising PARSE templates** (2026-11-19). Skipping the template walk entirely, while keeping
the source read, the piece strings and the stores, saved 8.3% on `parse` and 1.3% on `rexxcps`:
`PARSE` costs its strings, allocations and collections, not its interpretation. Blanking every
target (no pieces built) saved 45% and 9.4%, which is not a reachable bound.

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
