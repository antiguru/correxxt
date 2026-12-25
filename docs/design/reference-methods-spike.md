# Native methods with executable Rexx reference bodies (spike for #1657)

This experiment asks the reverse of the original intrinsic proposal. Starting
with a method that already has native code, can its specification be rendered
as ordinary Rexx? If so, a second implementation gives us a useful independent
semantic check and a possible future default implementation. The native code
can then be treated as an optimization, not as the only description of the
behavior. A reference is not an oracle for itself: agree both with the
specification and with independent observed behaviors.

## Prototype boundary

The opt-in build feature `reference-methods` adds a diagnostic interpreter
mode (`REXX_REFERENCE_METHODS=1`). Without the feature the normal dispatch
does not contain the check. Without the environment setting the experimental
bodies are not parsed or loaded. It is not a public language feature.

* Normal method resolution and clearance still run. At bootstrap, the internal
  table pairs the **original MethodId** of each selected native method with a
  private, parsed Rexx body from `src/lib/rexx/reference-methods.rex`. The
  reference program is rooted as a library program; its directives are not
  installed on the user's or the native class's method dictionary.
* Both memoized and non-memoized native sends reach `begin_native`. Only there
  can the spike choose a reference body, entered through the normal Rexx
  method-activation path. There is no name-based replacement. The method's
  identity and dictionary entry stay native; the method-source witness still
  sees a native method. This does not prove complete package invisibility.
* The admission check is conservative: zero arguments, exact primitive
  receivers, a normal or off trace setting, no trace/activation exits or
  security manager, no modified method flags, and no explicit switching or
  other live activity. An invalid call, subclass, copied/redefined method,
  traced send, or other declined call takes the unchanged primitive path.
* The reference body's operations are still ordinary Rexx operations on the
  admitted receiver: do not call the native operation being specified, even
  indirectly through a corresponding BIF. Other primitive operations remain
  trusted. The three rows illustrate byte processing (`String~reverse`),
  an explicit loop/state machine (`String~words`), and composition of a
  collection's cardinality (`Array~isEmpty`). See the methods in the Rexx
  file for the actual algorithms.

The experimental mode intentionally does not run both bodies sequentially on
the same invocation. That is only safe for a proven effect-free subset:
sending arbitrary messages, coercing user objects, allocating observable
objects, raising a condition or modifying a collection twice could alter the
second run. Differential programs use separate interpreter instances with
the same input and compare output/errors, not a naïve double execution.

## What the spike does not promise

For native methods that already ship, a Rexx activation, its additional
clauses, temporary objects and allocations can be observed (for example
stack exhaustion, HALT latency, scheduler switches, trace exits, allocation
failure or externally visible callbacks). Taking the native path for some
observers does not establish that the alternate implementation is equivalent
under every observer. The experiment does not claim transparent substitution,
full recursion/scheduling/condition equivalence or that its additional
activation is hidden. The ordinary native code still owns argument/refusal
behavior; the source body only models the operation after those premises.
The reverse direction of #1657 (Rexx body already canonical and an intrinsic
optimization added) needs the opposite tracing fallback: run the Rexx body
when its clauses or frame would be observed.

The classic `REVERSE` and `WORDS` BIFs still use their independent native path.
The experiment compares them with the written method, but does not switch
BIF implementations. BIF arity and coercion, and the JIT's quiet-builtin
contract (no Rexx activation), would need their own boundary. The experiment
also does not add provenance rows to the canonical library inventory:
the original method still has native origin. A productized design must
distinguish source, intrinsic implementation, and activation policy there.

## Tests and reproduction

A unit-level differential test runs all 256 byte values in context, low
caller NUMERIC precision, sparse and multidimensional arrays, and checks that
the reference path executed, not just that native fallback had equal answers.
Additional tests compare tracing, method metadata, invalid argument and borrowed
receiver errors, and overrides of the primitives used in the reference body;
another uses collect-on-every-allocation. Run the test on one capped build:

```sh
cargo test --locked -p correxxt --features reference-methods --lib dispatch::reference::tests
```

Build the launcher and matching library together:

```sh
cargo build --locked --release -p correxxt -p correxxt-capi --features correxxt/reference-methods
# Use the same built executable and library for comparison:
env -u REXX_REFERENCE_METHODS target/release/rexx -e "say 'abc'~reverse 'a b'~words .array~new~isEmpty"
REXX_REFERENCE_METHODS=1 target/release/rexx -e "say 'abc'~reverse 'a b'~words .array~new~isEmpty"
```

The written reversal uses the most direct expression of the spec, not an
optimized builder. It appends one byte per iteration and can have quadratic
copy traffic. A candidate intended to ship must use a bounded linear builder
or another algorithm and be measured with JIT both on and off. The written
word count is a byte loop, while the native scan uses faster machine-word
operations. Array emptiness is already constant-time in the native code;
the reference uses the same abstract cardinality through an extra message,
making it a good test of the fixed activation cost without an algorithm
change. Measurements should use a fixed work count with byte-identical
outputs and separate startup from repeated calls, not rely on a worst or best
single timing.

## Path forward

1. Name the invariants of each body separately: admissible receiver, argument
   coercion, errors, result identity, direct versus virtual sends, numeric
   and trace state, and whether it can run callbacks. Add examples from the
   language spec which are valid for both, and adversarial cases that fail
   when the wrong body is used.
2. For stateful methods, identify a small set of primitive state accesses with
   stable semantics. Avoid exposing a primitive that merely calls the Rust
   implementation being tested. Where an expression is not possible without
   exposing internals or observable sends, that is also an outcome of the
   exercise, not a reason to invent an incorrect Rexx reference.
3. Run whole-program tests in separate modes, including the independently
   pinned ooRexx tests where they apply. For an actual replacement, choose
   which activation/trace policy is the specification, and test native
   refusal/slow path and any resource differences deliberately.
4. Only optimize a Rexx reference as a native intrinsic after measuring a real
   workload with JIT enabled, and retain the reference and its cross-checks.
   Avoid runtime feature checks on unrelated methods in normal builds.

## Results from the prototype

Base: `4540e1fbfc4654a020fa47371b05a8000ed7d560`.
Rust/Cargo 1.100.1, Linux x86-64 AMD EPYC 9V74, one logical CPU (affinity
CPU 0), standard release fat LTO and one codegen unit, debug symbols disabled
(`CARGO_PROFILE_RELEASE_DEBUG=0`), JIT not built. Both modes used exactly
the same launcher and interpreter library. The byte/array probes and 11
checked-in REVERSE, WORDS and Array items specification example blocks
produced their expected output and the same exit status and stderr in both
modes. This is not an independent ooRexx run or the whole conformance Gate.

### Why just transliterating the algorithm is not enough

Run `bench/control/reference-methods-scope.rex` in either mode. It prints
(native, naïve written body, then explicitly class-scoped written body):

```output
String: [cba] [] [cba]
Words: 1 0 1
Empty array: 1 0 1
Occupied array: 0 0 0
```

The subclass's LENGTH, SUBSTR and ITEMS methods deliberately give wrong
answers. Native methods read their receiver's primitive state, not those
virtual messages. The scope-qualified version repairs this witness; a
general reference still needs an immutable binding to the intended primitive
and a policy for observing the added sends/activations. A caller could also
change the meaning of a dot name or use other hooks, so the witness is not
a proof for every subclass. The installed spike instead declines such
receivers entirely. This is the most useful lesson of the spike: expressions
of a built-in need to say which operations are virtual, not just what formula
to evaluate.

Also, `isEmpty = (items == 0)` is a composition check, not an independent
reimplementation of Array's actual slot-count cache, since both primitives
read that cache. The tests check concrete empty, sparse, occupied-with-NIL
and multidimensional cases against literal expected answers as well as each
other. WORDS and REVERSE have independent byte-level formulations, but still
trust primitive length, substring and concatenation.

### Fixed work

Seven interleaved pairs per row, alternating order, warmup excluded. Identical
stdout and empty stderr in every pair. CPU is child user plus system time;
the ratios are medians (and ranges) of *paired* CPU ratios rather than
ratios of unrelated best runs. Example:

```sh
env -u REXX_REFERENCE_METHODS target/release/rexx bench/control/reference-methods.rex REVERSE 100000 32
REXX_REFERENCE_METHODS=1 target/release/rexx bench/control/reference-methods.rex REVERSE 100000 32
```

| Operation | Iterations | Width | Native CPU ms | Reference CPU ms | Ref/native paired CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| REVERSE | 100,000 | 32 bytes | 24.0 | 704.7 | 29.4× (21.6–30.6) |
| WORDS | 100,000 | 32 bytes | 14.1 | 1,014.8 | 72.8× (64.9–77.5) |
| ISEMPTY (two calls each loop) | 1,000,000 | 512 slots | 130.8 | 869.3 | 6.3× (5.6–6.9) |
| REVERSE | 2,500 | 256 bytes | 5.6 | 181.3 | 31.5× (21.7–51.4) |
| REVERSE | 2,500 | 512 bytes | 6.6 | 388.4 | 58.8× (33.7–73.4) |
| REVERSE | 2,500 | 1,024 bytes | 7.0 | 814.2 | 116.5× (100.2–134.5) |

These are intentionally narrow controls; startup is included and especially
visible in the short native rows. They establish that the simple reference
paths cost much more, not that every Rexx method is slow. The isEmpty
algorithm is constant-time in both versions, so its difference is primarily
extra activation, primitive send and expression work. WORDS counts byte
transitions one by one rather than using the native word-sized scan.
The repeated concatenation of REVERSE is deliberately simple; its reference
CPU roughly doubles for each doubling of width here, so these points **do
not** demonstrate quadratic elapsed time. Longer texts/other representations
would be needed to quantify copying separately from the cost of the loop.

No parity claim, no JIT-tier measurement, and no recommendation to change
default native implementations from these timings.

The three focused feature-enabled Rust tests passed, including GC stress and
an exact count of **1,034** reference-body admissions in the byte/array test.
Two negative controls were tested, then reverted: changing the Rexx WORDS
answer to `count + 1` fails the differential program; flipping the zero-arg
admission check so every valid call falls back to the primitive fails the
admission assertion (0, not 1,034) even though the computed results agree.
All three pass again restored. All six existing library-shape/origin/send
golden and leak-check tests passed with the feature compiled but mode off.
The separate source also translates with `rexxc`. Do not enable this diagnostic mode with JIT pending coverage of
the hosted/JIT send boundaries.
