# REXXCPS parity checkpoint: 2026-12-20

Target: reach ooRexx on fixed-work REXXCPS with JIT off, without trading away other applications' performance. Treat each application separately rather than optimizing a pooled score.

## Four-workload baseline

Correxxt `661fdc7cb90460b235995529bdebf570332bf744`, Linux x86-64, Rust 1.100.1, standard fat-LTO release with one codegen unit and JIT off. The comparator was the same ooRexx Release executable retained for the preceding parity study, built from `0029bd817c28769d09ffeae7d14bd7137974961c`. This is a trend comparator, not necessarily the latest oracle pin. The [parity runner](../parity.md) pinned the participants to the same core and alternated interpreter order. All comparisons passed the runner's exact or normalized output checks.

| Workload | Median Correxxt / ooRexx CPU | Paired range |
| --- | ---: | ---: |
| Fixed-work REXXCPS | 1.287× | 1.120–1.477× |
| Railroad SVG | 0.703× | 0.270–0.958× |
| Rosetta word frequency | 1.169× | 1.004–1.820× |
| Rexx parser | 0.374× | 0.300–0.442× |

Nine pairs per row. Reported ratios are medians of paired process CPU ratios, not ratios of marginal medians or confidence intervals. Spread is substantial; these numbers do not establish regressions versus the earlier host run. The REXXCPS median implies about **22% less Correxxt CPU** would be needed to reach parity at that measured ratio.

## Compound update experiment: do not land on this evidence

On the same Correxxt revision, replace the successful untraced `CompoundShared` read's `self.shared_key.clear(); self.shared_key.extend_from_slice(&key);` in `src/correxxt/src/eval.rs` with `std::mem::swap(&mut self.shared_key, &mut key);`. Leave the guard, tail epoch and buffer return alone. The assignment side already swaps the buffer back. This removes the successful read's key copy, not conversion or lookup.

| Workload | Median swap / stock CPU | Paired range |
| --- | ---: | ---: |
| Fixed-work REXXCPS | 1.006× | 0.893–1.134× |
| Compound-update diagnostic | 0.934× | 0.870–1.321× |
| Rosetta word frequency | 0.963× | 0.431–1.504× |

Nine pairs per row, matching outputs. One Callgrind capture per Correxxt binary ran **1,152,970,734 → 1,113,069,131** guest instructions on the compound-update diagnostic (3.46% fewer). The existing `corpus/lang/compound_shared_tail_key.rex` control also matched stdout. Neither the REXXCPS result nor the noisy unmodified word-frequency run establishes a repeatable application gain. Keep the diagnostic; do not promote the change based on the microbenchmark.

To reproduce, build and stage the two Correxxt executables with their corresponding libraries as described in the [runner guide](../parity.md). Run the standard four cases against the pinned ooRexx for the baseline. For the swap comparison, supply stock as `--oracle` and swap as `--candidate` and select only `--case cps --case compound-update --case wordcount --reps 9`; these cases do not depend on the engine-specific parser package. The runner's arm names are labels in that comparison: both executables are Correxxt. For guest instructions, run Callgrind on each Correxxt executable with the same checked-in `bench/parity/compound-update.rex`, under the memory cap.

## Inline PARSE delimiter experiment: not ready to land

On the same Correxxt revision and build profile, modify only `src/correxxt/src/parse_template/trigger.rs`. In `apply_trigger_value`, combine the String and Mixed match arms. After the existing operand root and trace-result emission, try `PieceSlot::new().handle_bytes(value)` (with the slot bound to a local); on success search those bytes directly with the existing case-sensitive or caseless cursor routine. On failure use the original required-string conversion, additional root for changed handles, and rendering. The literal pattern path is unchanged.

| Workload | First pass, patch / stock CPU (range) | Reversed-order pass, patch / stock CPU (range) |
| --- | ---: | ---: |
| Fixed-work REXXCPS | 0.964× (0.772–1.126) | 0.968× (0.886–1.130) |
| Dynamic delimiter diagnostic | 1.024× (0.764–1.769) | 0.989× (0.835–1.099) |
| Shipment rollup, dynamic delimiters | 0.966× (0.880–1.241) | 1.040× (0.944–1.110) |

Each pass is nine alternating pairs on the same core, with matching output; which executable ran first was reversed for the second pass. REXXCPS used less CPU in six of nine pairs in each pass. The similar medians are a lead, not a confirmed speedup: the ranges are wide, the focused delimiter loop was effectively flat, and the application holdout changed direction. The patch avoids a tagged-value conversion check followed by generic rendering, but still constructs a local byte slot and goes through the same cursor search, root, trace and result-piece paths. No instruction attribution was measured for this patch. Do not promote it on these timings.

Reproduce with stock and patched Correxxt executables and their corresponding libraries. Use `--case cps --case parse-delimiters --case shipment-rollup --reps 9` and swap the executable arguments for the second pass. For shipment rollup, bind `separator = '|'` once and replace the six literal delimiters with `(separator)` in the `PARSE VAR` clause only. This is an adapted holdout, not a measurement of the unmodified workload or a comparison with ooRexx. The fixture bytes and the independently checked shipment checksum are unchanged.

Additional checks matched stdout, stderr and exit status: the existing PARSE trigger, operand-changes-trace and rendering-condition corpus cases, plus dynamic tagged integer, NUL, caseless long-string and custom `MAKESTRING` delimiters. The custom delimiter set the next delimiter via an attribute before the template evaluated it, yielding `[A][B][C]` on both executables.

The expanded holdout matrix against ooRexx remains unverified.
