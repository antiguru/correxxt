# Mixed compound-update and branch coverage

These tests keep the previous exact stock revision, `b36874ba58105d68cc8566fd442c17ca17a7e698`, to compare directly with the guarded-region and compound-clause trials. Linux x86-64, Rust 1.100.1, fat LTO / one codegen unit, JIT off. An IR dump of the three actual workloads distinguishes which clauses can share a plan.

- **REXXCPS:** its frequent compound increment ends at PC 279; a normal IF starts at PC 279. The IF ends with `ConditionJump index=51 ... target=291`. True advances to the ordinary THEN and LEAVE clauses, false goes to 291. Its branch input `j` is 1.1 or 2.2, so a signed-integer-only guard cannot take it.
- **Word frequency:** the hot `occ.word = occ.word + 1` ends directly at a `LoopNext` (PC 103), not a compare clause.
- **Shipment rollup:** `if shipday > 270 then iterate` comes before the hot update sequence. The two first remaining updates are separate compound increments with local operands, not literal additives. Its literal row-count increment is later. A single adjacent update-plus-IF pattern will not cover all three.
- Ordinary nested loops emit `LoopRun` / `LoopNext` in one flat stream. Their runtime state is nested, not separate activations. The region design must target useful work between entries/backedges, not flatten their representation again.

## Implemented step

Stage the existing compound increment and an independently guarded comparison branch, preserving every original clause boundary. The compare plan recognizes an ordinary resolved simple or compound read compared with a canonical i16 literal in a terminal non-strict IF/WHEN. The existing read runs once; after it, recheck trace and pending traps. Under zero FUZZ, accept only numeric-safe tagged integers or exact inline scaled text within the comparison helper's bounds. On hit, use the existing terminal branch destination. On miss, resume the original suffix **after the read**, so MAKESTRING and NOVALUE callbacks are not replayed. Strict strings, generic object comparisons, and any unsafe shape remain on the reference path.

This is not transactional execution across two clauses. A compound read can create a stem on a miss and update held-key bookkeeping. The existing 'quiet' API is not a read-only preflight for speculative rollback. Before attempting a merged region that commits two operations together, either add a genuine read-only tail probe with ordinal/epoch guards or stage side exits with the exact first unexecuted clause after any committed write. At the 560,000 hot REXXCPS sites, removing one full 140-Ir NOP-equivalent boundary would be only a scale estimate of ~0.43% of profile instructions, before added guards. Meaningful region gains would require covering more than this one adjacency.

## Results

Separate diagnostic runs recorded compound/branch hits (zero suffix fallbacks at recognized sites on these inputs): REXXCPS 560,000 / 1,680,000, word frequency 85,632 / 85,632, shipment 110,960 / 150,000. These are individual clause hits, not fused region entries. A positive branch witness collected 35 hits and 5 suffix declines; a variable RHS was not lowered. Guarded decimal, TRACE, DIGITS/FUZZ, compound MAKESTRING mutating the next input, custom/invalid operator results, and NOVALUE matched. A mixed witness incremented a stem before a second-clause NOVALUE; both stock and enabled printed `side exit 11 25 NOVALUE`, with the write committed once and the failing clause's SIGL. The key callback witness likewise matched output `1.1 1`, checking that the next branch reads the updated variable rather than a value speculated before the callback.

| Workload | Both / bump-only (range, wins) | Both / both-off (range, wins) |
| --- | ---: | ---: |
| REXXCPS | 0.987× (0.857–1.086, 6/9) | 0.984× (0.920–0.994, 9/9) |
| Rosetta word frequency | 0.963× (0.939–1.008, 6/9) | 1.017× (0.914–1.072, 4/9) |
| Shipment rollup | 1.002× (0.870–1.066, 4/9) | 0.987× (0.932–1.013, 6/9) |

All are median paired process-CPU ratios within one patched binary, with alternating order, fixed seed and output equality. They do not compare with a newly rebuilt exact stock, and separate runs cannot be added or divided to make a third effect estimate. The REXXCPS signal is modest and the two real holdouts did not both validate it. No runtime PR on these results.

The 1M-iteration positive branch control (inline `1.1 < 2`) executed 1,242,239,277 → 1,115,240,228 guest instructions when enabling the new branch plan over bump-only (−10.22%; equal outputs). The whole-program test above, not this concentrated control, is the decision gate.

## Reproduction

Use the [archived patches and build instructions](spikes/2026-12-21/README.md).
Apply [compound-clause.patch](spikes/2026-12-21/compound-clause.patch) first and
[compare-increment.patch](spikes/2026-12-21/compare-increment.patch) second in
the same pinned worktree. Build the matching release `rexx` and `librexx.so`.
The benchmark runner sanitizes the environment, so use per-arm executable
wrappers that set `REXX_COMPOUND_BUMP_SPIKE=1` and
`REXX_COMPARE_BRANCH_SPIKE=1` as needed just before exec. Use the nine-pair
cases `cps`, `wordcount`, and `shipment-rollup`. For the instruction-count
control, run [branch-loop.rex](spikes/2026-12-21/branch-loop.rex) with
`1000000 literal` under Callgrind, comparing both flags on with only the
compound flag on. Use `report` for hit counts, not timing.
