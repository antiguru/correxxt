# Rexx IR / VM IR boundary

**Status:** proposed, with a diagnostic first slice. This is a plan, not a change
to the language specification, a second interpreter, or a performance claim.

The current register-based IR is a useful semantic contract. It already flattens
ordinary nested loops into one instruction stream: `LoopNext` can move the
program counter back. However, `LoopHeaderValue`, `LoopRun` and `LoopNext`
also interpret the loop's meaning using state in the activity. A pass cannot
reason about a register that does not exist in its input IR. For the new tier,
make the saved limit, saved step, remaining count, and live controller values
explicit, and make the test, latch and exits ordinary edges.

## What each tier promises

| Question | Rexx IR (today's `Op` / `Chunk`) | Proposed VM IR |
| --- | --- | --- |
| What is represented? | Clause, expression and control constructs in Rexx terms, including condition handling, loop roles, and **when** a check or echo happens. Some operations still need their owning instruction and interpreter state. | Typed values, blocks, explicit local reads/writes and destinations, primitive checks, explicit checkpoints and exits. An operation's meaning does not depend on an enclosing Rexx construct. |
| What is fixed here? | Rexx evaluation/validation order, which operation owns an error or side effect, and the reference continuation for unsupported shapes. | The operational protocol: when to compute, branch, checkpoint, or take a slow path. A runtime guard, not a compiler guess, establishes every assumption about values and settings that can change. |
| What is **not** guaranteed? | A primitive-sized cost per op, a fixed clock or trace mode, unaliased locals, eager evaluation across another Rexx effect, or statically known numeric conversion. | Arbitrary Rexx programs are lowerable. This tier does not infer implicit loop variables, error conversion, callbacks, trap rules or roots from syntax or from the last executed opcode. |
| Where is authority? | The specification, existing compiler/driver invariants, then reference execution where the candidate does not apply. | A verified graph and an explicit contract for each host effect. Verification is structural; it does not prove Rexx equivalence or that a chosen continuation belongs to the invoking frame. |

The existing builder already checks region ownership, register lifetimes and
targets (`src/correxxt/src/ir/compile/invariants.rs` and `ir/valid.rs`).
The current register top is an entry liveness cutoff, not a type or initialization proof. Keep those checks in the Rexx tier. Do not require the VM verifier to reconstruct
a Rexx clause, label or loop from the new graph, and do not relax existing
checks to make translation convenient.

### VM invariants (including what the verifier can actually prove)

1. **Control and values.** Every edge names a block in this function. Every
   entry, branch and exit has declared inputs. A read is dominated by a
   compatible definition on every incoming path. A merge cannot invent an
   initialized value; for a register representation this means intersecting
   definite initialization at joins, including backedges. Verify IDs, value
   bounds, opcode operand/result types, and termination of each block before
   use. CFG validity is not a termination guarantee.
2. **Source and effects.** A value op does not run Rexx, poll, allocate, change
   trace, or deliver a trap unless its contract says so. Ordering-sensitive
   points are explicit effects. Rexx IR supplies source provenance for a
   clause checkpoint or a failing semantic operation. Inline checked integer
   arithmetic is not Rexx decimal arithmetic; its out-of-range outcome goes
   to the modeled slow path or is refused by the diagnostic, never reported as
   a guessed Rexx condition. No arbitrary precision, heap values, callbacks,
   or native effects are included in the first VM slice.
3. **State and exits.** Write down the exact reference continuation and live
   state for any executable exit. A guard **before** an effect may go to that
   effect's reference entry. **After** a visible effect it may only resume at
   the first unexecuted effect or clause. A loop's typed guard result or
   integer overflow is not a generic VM exception that knows what Rexx to run.
   The VM verifier can validate a source/exit ID and the types and
   initialization of materialized values. The lowerer/bridge must separately
   check that the ID names a legal Rexx continuation and that the frame,
   procedure permission, trace, traps, scheduler and roots agree. The initial
   bridge should resume at canonical before-clause boundaries only. A guard
   after a write but before that clause's trace/exit/trap work cannot replay
   the write or jump past the missing effects. Leave that whole clause to
   the host until a mid-clause continuation has an explicit contract.
   Loop exhaustion and bailout are distinct outcomes, even if their source
   positions coincide.
4. **Only explicit roots.** This slice contains only integer and logical
   values, so it introduces no new managed roots. That does not authorize the
   driver to stop tracing its existing frame. A future managed value requires
   a declared representation, live-root maps at every allocating or callback
   effect, and a validated materialization contract at exits. A dead-looking
   reference can affect weak-reference and finalization behavior.
5. **Optimization preserves the promises.** Preserve effect order,
   checkpoints, exit provenance, and the visible values at each one. Do not
   propagate a local through a callback or coalesce checkpoints to reduce a
   synthetic dispatch count. Start with immutable literal propagation, checked
   constant folds that do not hide a fault, compare/branch fusion, and dead
   copies that carry no visible state. Reverify after each transform.

A Rexx DO header is a good example: evaluate and validate each control term
in its specified order, not all values followed by all checks. TO/BY/FOR in
the supported slice are captured on entry. The controller is a live
assignable variable, so the latch advances the value the body left behind,
not an independently updated induction index. The terminating test, FOR 0,
negative or zero BY (where supported), LEAVE/ITERATE and trace refusal are
observable in different ways. The first translator must reject more than it
accepts. See [Decisions](decisions.md) for the evaluation-order rule.

## Reviewable implementation stack

1. **Contract, this PR.** Review vocabulary, proof ownership and fail-closed
   boundary first. No runtime change.
2. **Typed VM core and verifier.** Introduce one small integer slice and text
   dumps. Positive checks include a verified backedge. Negative checks include
   bad targets, non-boolean branches, reads not initialized on all paths,
   missing checkpoint provenance or invalid continuation metadata. Assert
   what the verifier really checks; do not claim root/deopt validation from
   a diagnostic-only type or an empty root array.
3. **One lowering from real Correxxt input.** An opt-in diagnostic entry point
   displays the verified lowering of one intentionally closed integer counted
   loop; it does not execute the new graph in the interpreter. Make the
   admission predicate and refusals inspectable. Test actual Rexx input and
   byte-stable ordinary `rexx-ir` output. Include positive and negative
   direction/control-flow examples only if supported; otherwise assert a
   refusal for them. The standalone spike is evidence for this direction, not
   the code that ships.
4. **Executable bridge, after the above.** Admit a real counted loop behind
   an off-by-default switch. With the existing driver as reference, test
   ordered TO/BY/FOR validation and refusal, final controller state, live
   TRACE/SIGL, DIGITS/FUZZ, exposed/unset locals, LEAVE/ITERATE, conditions and
   scheduler/GC observations. Keep unsupported programs on the current path.
   Include a side-exit witness where a non-idempotent write is committed once
   and a later operation fails at its own location. Only after the bridge
   passes these checks should a later PR optimize or widen the executing path.

The acceptance benchmark for an executing bridge is stock vs raw lowering vs
optimized lowering, with matching outputs, reached sites and side-exit
counts, disabled-path overhead and paired native CPU on a real non-synthetic
workload that uses the same shape. The standalone integer VM's measured win
over its raw VM does not satisfy that gate. No release or default-on
decision is part of this stack.

## First executor bridge (prototype)

Build `correxxt` and `correxxt-capi` together with the non-default
`correxxt/primitive-bridge` feature. The process environment also must set
`CORREXXT_PRIMITIVE_BRIDGE=1` (or `count` to log committed and declined
source-instruction IDs). Ordinary builds do not carry the field or dispatch
hook; a feature-enabled build with no opt-in does not compile side plans.

This is not a VM loop executor. The compiler verifies the same typed graph
used by the dump for an accepted loop, then decodes a single arithmetic
compute/commit pair: the verified graph's arguments and Move destination map
to existing canonical frame slots. The bridge admits the slice only if the
ordered canonical operands match, including the bytes of each integer
literal, as well as the operator and resolved store. The host still executes
every `LoopRun`/`LoopNext`, opens each clause, counts deadlines, clears dead
registers and owns locations, trace, conditions and roots. The pure attempt
runs **after** opening that same clause, using live guards and a fresh
unaliased frame window. The only successful effect is committing one
nine-digit exact integer to its already-resolved local. All operands and
the result are inline; omitted scratch register writes cannot drop a heap
root. No values or slot references are carried across a poll or other host
boundary.

A refusal before the write simply runs the original ops within the
already-open clause. It needs no Resume descriptor, cannot replay an earlier
clause and does not open a second checkpoint. The separate diagnostic graph
does not itself control any runtime transfer; scheduler/callback arbitration
and complete host snapshots would be a different layer.
