# Shared-cost Callgrind profile: 2026-12-21

Correxxt `b36874ba58105d68cc8566fd442c17ca17a7e698`, Linux x86-64, Rust 1.100.1, fat LTO / one codegen unit, JIT off, Valgrind 3.24.0. Built the launcher and matching `librexx.so` together. Only Correxxt was profiled. Set `LC_ALL=C REXX_HASH_SEED=1`, use a private `REXX_API_DIR`, and pin to one CPU with an 8 GiB address-space cap. Fixture preparation is outside the measured process. The runner's output checks passed and normalized output matched the first unseeded profiling pass; use the fixed-seed counts below for comparison.

| Location or path | REXXCPS | Rosetta word frequency | Shipment rollup |
| --- | ---: | ---: | ---: |
| Total guest instructions | 18,405,939,761 | 1,492,351,117 | 3,610,340,905 |
| Self cost attributed to `ops_loop_steady` | 30.30% | 9.04% | 12.19% |
| Inner and steady outer dispatch match source lines only | 4.03% | 0.93% | 1.22% |
| Named PARSE scan/walk/piece helpers | 8.57% | 3.27% | 8.86% |
| `Heap::get` | 0.71% | 3.38% | 2.75% |
| `append_tails` | 1.24% | 0.62% | 1.49% |
| `Tails::lookup` | 0.99% | 1.10% | 1.68% |
| `Tails::set` (map path) | 0.36% | <0.01% | below flat listing cutoff |
| `stem_set_at` (by ordinal) | 0.22% | <0.01% | below flat listing cutoff |

Self costs are sums over named flat Callgrind rows (`--inclusive=no --auto=no --threshold=99.9`), including their inlined source locations as assigned by the compiler. The named PARSE bucket is `parse_begin`, `walk_entries`, `take_piece`, `parse_var_words`; it is not all PARSE work. The two match lines are source-attributed pieces of the driver, not additive to the driver's total or a complete dispatch cost. The driver also contains inlined instruction work. Inlining can move work between rows; a missing row does not mean a path never ran. This exact build already uses hashbrown 0.17.1 for the direct stem table; this is not a measurement of the dependency update.

A separate caller-edge check attributes 144,549,504 (9.69%) word-frequency and 617,100,000 (17.09%) shipment guest instructions to zeroing the 4 KiB persistent LINEIN scratch, at 4,114 per call with this libc/Valgrind. That count is not a native CPU saving estimate. Word frequency separately spends 16.71% in the named TRANSLATE function. Both are application lanes, not plausible REXXCPS parity levers in this profile. Avoid converting the scratch into read-ahead: any reuse experiment must re-read the file and preserve intervening writes from other handles.

To reproduce, use the pinned inputs in [the runner guide](../parity.md), the fixed-work REXXCPS program, unmodified Rosetta word-frequency with the 64-copy input and `,10` argument, and the unmodified shipment rollup with the checked 150,000-row generated input. Run each interpreter process under `valgrind --tool=callgrind --callgrind-out-file=<case>.cg`. For the scratch attribution use `callgrind_annotate --inclusive=no --auto=no --tree=caller` and inspect the `read_line_from` edge into the zero-fill routine. No time spent in the kernel is counted.

## Heap getter experiment: do not land

Replace `Heap::get`'s `resolve` plus second match with a single safe slot lookup and a `Slot::Live` match guarded by the generation. Do not change `peek`, mutation, slot layout, or the optional sharing counter. The stock optimized assembly already performs one bounds check, not two. The patch changes the order of the tag and generation checks, not the successful-path instruction count of the out-of-line getter.

A Rexx diagnostic runs 500,000 iterations of `.Array~at(1)` versus a scalar already read from the same Array. Both print 3,500,000 in all arms. This is a path exerciser, not a measurement of isolated getter cost: the Array arm also pays message dispatch. The patched Array loop ran 763,387,439 instructions vs 763,385,579 stock; the scalar loop ran 277,386,192 vs 277,385,749. The aggregate named getter cost in the hot Array loop was approximately 61 million instructions either way. Matching class UNINIT, allocating finalizer and shared compound-tail corpus programs also agreed on stdout, stderr and status.

| Native CPU, nine alternating pairs | Median patch / stock | Range |
| --- | ---: | ---: |
| Fixed-work REXXCPS | 1.004× | 0.992–1.024× |
| Rosetta word frequency | 0.995× | 0.879–1.168× |
| Shipment rollup | 0.974× | 0.888–1.064× |

Normalized output matched for all pairs. No REXXCPS gain, and no corroboration from the focused control. Do not open a runtime PR. Profile before trying more source-level getter rewrites; inspect callers that demonstrably do redundant work, rather than treating all getter calls as removable.
