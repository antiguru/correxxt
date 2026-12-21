# Clause cost and architectural prototypes

Base b36874ba58105d68cc8566fd442c17ca17a7e698, Linux x86-64, Rust 1.100.1, release fat-LTO and one CGU, JIT off unless noted. Policy: match the effective outputs and exits before scoring; keep explicit fallback, stock REXXCPS and unmodified applications as the relevance gate.

The [exact prototype patches and build instructions](spikes/2026-12-21/README.md)
are kept with these notes. Apply the compound and region patches in separate
worktrees; neither is part of the production runtime.

## Marginal NOP clause

Generate five Rexx scripts that all run `do n; x = x + 1; end; say x`, initialized with `x = 0`, inserting 0, 1, 2, 4 or 8 literal `nop` instructions immediately before the increment. All outputs were exactly `n`. This compares the same increment and loop control with additional clauses; it does not measure an arbitrary clause's removable work.

The stock Callgrind runs at 100,000 and 500,000 iterations grew by about **140–143 guest instructions per extra NOP**. On the same CPU, nine alternating native passes at 500,000 and 2,000,000 iterations gave **11.25 ns** (10.75–12.50) and **11.31 ns** (11.00–11.88) per extra NOP at eight inserted clauses, respectively. Compare each pass with zero NOPs and divide the process CPU delta by the count of added NOPs. Smaller deltas were noisier. This is a marginal fixed cost on one quiet shape, not an estimate of what deleting observable clause boundaries could save.

## A. Clause-local compound update plan

Recognize the entire RHS register shape of `stem.tails = stem.tails + canonical-i16-literal`, including bare `LoadConstant` and quoted `Const`. Replace only the shared RHS read with a plan that uses the same compound-key/read protocol, then performs the existing checked tagged add and standard assignment. Check the live trace/conditions after the read in case a key coercion or NOVALUE hook ran Rexx. A miss continues at the original RHS suffix without replaying the read. Clause entry/exit and the guarded warm ordinal write are unchanged.

The corrected unmodified workloads used the fused path 560,000 (REXXCPS), 85,632 (word frequency), 110,960 (shipment) times, no suffix misses for those inputs. Test witnesses covered trace output, rounding, compound key MAKESTRING changes, ADDER override and NOVALUE. A 10-iteration literal positive control reports 10 fused arms; a variable equal to 1 is deliberately not recognized.

A 500,000-update literal-key loop dropped from 735,907,979 to 699,408,165 guest instructions (4.96%; about 73 Ir/update). That saving multiplied by 560,000 is about 0.22% of the earlier 18.406B-Ir REXXCPS profile, a scale estimate rather than whole-program attribution. The first nine native pairs compare on/off in the same patched binary: 0.987× REXXCPS (0.965–1.045), 0.951× word frequency (0.554–1.426), 0.989× shipment (0.852–1.058). Exact normalized outputs matched; these ranges do not establish native improvement.

## B. Guarded two-clause region

An opt-in side plan recognizes adjacent local assignments of copy or primitive +/−/×. Evaluate both speculatively, forward the first result into the second, and commit only after both results are known inline handles. Guard the frame/alias state, trace, source landing, register top, pending traps/exits, clause budget and arithmetic settings. Declines return to the original PC without mutation. Success debits both clauses, takes the second clause's observable bookkeeping state, and keeps normal scheduling boundaries where a poll could occur. This is a narrow experimental execution lane, not a production semantics proof or JIT.

The focused dependency chain reached 79,689 of 80,000 expected pairs in each of the quoted and bare-number forms. It matched stock output and live TRACE I, aliased exposure, low DIGITS, and NOVALUE/SIGL. A separate fallback witness increments a local in the first clause and faults on an unset RHS in the second: both stock and enabled printed `41 5 NOVALUE`, not 42 and not the first clause's line.

The 2M-iteration dependency chain went from 1,722,626,258 to 1,462,926,907 guest instructions (15.08%). Region count mode in the unmodified applications: REXXCPS 19,959, word frequency 9, shipment 0. The nine paired native runs (same patched binary off/on) came out 0.990× REXXCPS (0.903–1.038), 1.010× word frequency (0.927–1.155), 1.003× shipment (0.841–1.158). All normalized outputs matched. Improving this already favorable dependency chain does not make the current recognition rules a parity lever: the real-app hit rate is the blocker.

## Exact stock comparison

A second nine-pair pass compared the clause-local arm enabled against the separately built exact stock, reversing which executable runs first in the first repetition. The ratios below are **enabled / stock**, not the runner's inverse labels.

| Workload | Median | Paired range | Enabled faster |
| --- | ---: | ---: | ---: |
| REXXCPS | 0.975× | 0.707–1.024 | 6/9 |
| Word frequency | 0.985× | 0.925–1.210 | 5/9 |
| Shipment rollup | 0.991× | 0.920–1.290 | 5/9 |

Normalized output matched throughout. REXXCPS improved in 8/9 same-binary pairs and 6/9 exact-stock pairs, a directional signal, not evidence for a cumulative or general native CPU gain. The shared clause shape has real coverage, but the concentrated dynamic saving is small on the scale of the full benchmark. Do not equate the approximately 1–2.5% native medians with an attributable instruction saving or extrapolate them to parity. Neither prototype justifies an always-on runtime PR on this evidence.

## Native positive controls

Nine same-binary alternating processes per arm on the same core, with checksums matching and diagnostics off. The 4M-update compound loop used 0.928× CPU (0.901–0.965). The 20M-iteration dependent two-clause chain used 0.694× CPU (0.666–0.824). Both were faster in all nine pairs. These controls establish that the mechanisms remove native work when exercised heavily; they are not parity predictors. The guarded tier needs profitable coverage, while this clause-local plan reaches real programs but only removes a small suffix of each hit.
