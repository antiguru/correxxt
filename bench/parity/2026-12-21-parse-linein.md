# PARSE phase attribution on b36874ba

Linux x86-64, JIT off, release fat LTO, `LC_ALL=C REXX_HASH_SEED=1`, exact profile paths as in the shared-cost report. Totals are Correxxt guest instructions, not cycles. All values here are from existing profiles (no new build or timed run).

| Disjoint part of `assign_targets → take_piece` | REXXCPS (18,405,939,761 total) | Shipment (3,610,340,905 total) |
|---|---:|---:|
| `take_piece` self, all inlined file rows | 250,040,230 (1.359%) | 78,243,238 (2.167%) |
| `Bytes::from_slice` child, piece body byte copy + inline setup | 108,080,148 (0.587%), 2,520,002 calls | no calls |
| `Interp::alloc_with` child, arena allocation plus any descendants | 416,025,175 (2.260%), 2,520,002 calls | no calls |
| `Heap::body_text` child, recover source bytes | 53,760,000 (0.292%), 2,240,000 calls | 25,200,023 (0.698%), 1,050,001 calls |
| `Cursor::next_word` child, non-final word carving | 50,960,079 (0.277%), 840,001 calls | no calls |
| total (inclusive edge) | 878,865,632 (4.775%), 3,360,003 calls | 103,443,261 (2.865%), 1,050,001 calls |

Self includes frame/setup/cursor remainder, return, and inline packing, identity, bounds and allocation preparation and cannot be charged entirely to any one. Individual named source grouping does not prove numerical separation within self. `alloc_with` is not a native allocator-only measurement: it includes allocation/collector work and body placement. Outgoing edges of the shared allocator with all call sites mixed cannot be attributed to PARSE from this capture. No direct `push_temp` child in either capture: the caller pushes each materialized target outside the edge (CPS 47,040,042, shipment 14,700,014; 14 Ir/target) before assignment. Do not infer tail-live/root removability. Bound setter's same-site inclusive sibling is CPS 120,960,108 and shipment 37,800,036 (36 Ir/target). Rates are not automatically eliminable.

Other shape: word frequency uses the separate word-only path (89,525,241 inclusive in `parse_var_words`, 85,632 calls); the general `take_piece` appeared three times only. Its short-word work is not included in the table.

No generic search rewrite or previous arena-copy test is implied. The shared narrow hypothesis is final, untraced target materialization with an ObjRef-only ABI: `take_piece` currently returns a three-word range+handle using a hidden stack return slot and the tested symbol has a 104-byte local stack frame plus six callee saves. Neither stack usage nor movement is evidence of a heap spill. Try a value-only final arm; leave non-final and traced arms and all lifetime, identity/number, exposure and trace refusal semantics unchanged. Nominal work: 2,520,002 CPS and 1,050,001 shipment calls are final (total minus observed non-final edge). If eliminating only three instructions each, the optimistic savings before new gating/dispatch cost are 0.041% CPS, 0.087% shipment; ten per call ≈0.137% and 0.291%; twenty per call ≈0.274% and 0.582%. None is a prediction from Callgrind; use the focused control and assembly before measuring or proposing a runtime PR. The better-only application guard should exclude word frequency as positive evidence on this path (it remains a guard against regressions).

Run from the root of the checkout used to build and profile Correxxt, with
`cg` set to the absolute path of the selected Callgrind capture:

```sh
cg=/absolute/path/to/seeded/CASE.cg
callgrind_annotate --inclusive=no --auto=no --threshold=100 --tree=calling "$cg"
callgrind_annotate --inclusive=no --auto=no --threshold=1 --context=1000 "$cg" \
    src/correxxt/src/parse_template.rs \
    src/correxxt/src/parse_template/walk.rs \
    src/correxxt/src/parse_template/trigger.rs
```

In the first report, sum the star (flat self) and children (inclusive edges)
in each blank-separated function/file block whose owner ends in
`Interp>::take_piece`. The sum matches the parent call site exactly. Use the
second report to inspect the named parent call sites; do not count the same
cost at both levels. Match the source names recorded in the capture: if it
records absolute paths from this build, prefix each source argument above
with `"$PWD/"`. For older captures with a different recorded prefix, use
those recorded names and run from the directory where they resolve.

For the full general walk, the `parse_begin → walk_entries` edge was 2,070,826,731 Ir (11.25%) on REXXCPS and 460,810,701 (12.76%) on shipment. Shipment's literal search was 57,217,161 (1.58%) inside its walk. REXXCPS also ran the separate `parse_var_words` path for 466,760,000 (2.54%). These are inclusive edge counts, unlike the flat helper bucket in the shared-cost profile. Assignment and roots remain necessary work, while the part of the aggregate piece cost shared by both applications is considerably smaller than the REXXCPS-only allocation component.

## LINEIN scratch reuse without read-ahead: do not land

On the same exact runtime revision and release profile, the candidate lends persistent `read_line_chunks` a 4 KiB thread-local scratch, with a local scratch fallback if the TLS is unavailable or already borrowed. The transient path remains the zero-sized scratch/one-byte variant. Read positions, requested widths, ordinary reads, and `scratch[..count]` use remain the same; no unread bytes pass from one call to the next. No unsafe code. Stock and candidate matched a cross-file short-read/EOF witness, CRLF split across chunks, an unterminated CR, intervening overwrite from another handle, and a held FIFO that had to deliver the first line before its writer sent the second.

| Workload | Stock Callgrind Ir | Reuse Callgrind Ir | Change |
| --- | ---: | ---: | ---: |
| Rosetta word frequency | 1,492,351,117 | 1,349,984,102 | −9.54% |
| Shipment rollup | 3,610,340,905 | 3,001,191,605 | −16.87% |

Fixed-seed profiles and validated output, same unmodified scripts used in the shared-cost profile. The decrease is consistent with removing the per-call memset. It did not translate to lower native CPU on both applications:

| Workload | First pass patch / stock CPU median (range) | Reversed-order pass median (range) |
| --- | ---: | ---: |
| Fixed-work REXXCPS | 1.005× (0.966–1.029) | 1.010× (0.976–1.059) |
| Rosetta word frequency | 1.019× (0.929–1.249) | 1.023× (0.918–1.083) |
| Shipment rollup | 0.996× (0.896–1.079) | 0.988× (0.918–1.041) |

Nine alternating pairs per pass, normalized output matched in every pair. Word frequency went in the wrong direction in both passes, and only five of nine shipment pairs improved in each. Reproduce with `bench-parity.py --case cps --case wordcount --case shipment-rollup --reps 9`, using stock and candidate binaries (with matching libraries) in place of the two engines and reversing the arguments for the second pass. The Ir count assigned to zero-fill was not a native CPU-time budget. Do not promote this change on the instruction count alone.
