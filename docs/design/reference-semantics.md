# Executable semantic references

The prose spec specifies the public contract. A small executable Rexx
reference can state the *value* part of that contract in terms of simpler
operations. This serves as a second implementation, not a replacement
for the independent examples or for testing against the pinned oracle.

This is the test-only part of [#1657](https://github.com/antiguru/correxxt/issues/1657)
and the experimental dispatch spike [#2268](https://github.com/antiguru/correxxt/pull/2268).
It adds no runtime registry, environment variable, feature flag, extra
activation at native send sites or change to the shipping library.

## Boundary promises

Each reference has an explicit domain. The harness constructs values in
that domain, calls the actual public operation and the corresponding
ordinary Rexx routine separately, and compares **both** to a third
expectation derived without those calls. There is no substitution and no
second execution of an effectful operation. Failure, truncated/missing
output, timeout and extra output fail the test.

| Target | Value domain | Spec and primitive dependencies |
| --- | --- | --- |
| REVERSE / String~reverse | Exact strings (arbitrary bytes), including an exact small integer's string form; valid zero-argument method / one-argument BIF | [REVERSE](../../spec/src/builtins/reverse.md), `bif.reverse.result`, `bif.reverse.bytes`, `bif.reverse.string-form`. Uses LENGTH, SUBSTR, concatenation, integer iteration; no REVERSE. |
| WORDS / String~words | Same receiver/argument domain; count independent of caller's DIGITS | [WORDS](../../spec/src/builtins/words.md) and `bif.index.words.split`. Uses LENGTH, SUBSTR, strict byte equality, logical operations, integer counting under fixed precision; no WORD/WORDS. |
| Array~isEmpty | Exact one-dimensional Array, including zero slots, holes and occupied NIL; no arguments, no concurrent mutation | [Array](../../spec/src/classes/array.md), `class.array.items`, `class.array.hasindex`. Uses SIZE and HASINDEX, not ITEMS, FIRST, or the cached count read by native ISEMPTY. |

The bodies are in [bodies.rex](../../src/correxxt/tests/reference_semantics/bodies.rex);
the test drivers and independent expected rows are next to them. D2C and
C2X are fixture construction and result encoding dependencies, not
reference primitives. Independently computed hex and word counts cover
all 256 byte values in three contexts, empty strings, multibyte encodings,
separator runs, an integer and a word count beyond caller DIGITS. Literal
occupancy counts cover sparse writes, stored NIL, overwrites, remove,
copy then independent mutation, append and empty, including a larger
array beyond the cached-count debug check's size bound.

These are equations for *values*, not models of the entire invocation.
They do not prescribe receiver/result identity, arbitrary string coercion,
missing/extra argument errors, subclass overrides/enhancements, numeric
context beyond the stated examples, trace/condition delivery, security,
GC, HALT, timing or resource behavior. For example, a subclass overriding
LENGTH can make the reference diverge; a future substituter would need
a proven way of binding the intended primitive. The reference must not
be described as complete for cases outside its stated domain. The prose
spec and existing conformance suite remain authoritative there.

## Adding another reference

- Link the precise spec rule; write the equation in ordinary Rexx. Identify
  which operations it assumes, including conversion and dispatch premises.
  Avoid the target itself, aliases of the target, or transitive cycles in
  the reference dependency graph. No generic native escape hatch.
- Enumerate the covered domain and the deliberately excluded observable
  behavior. Prefer a deterministic, read-only operation first; for a
  stateful one, construct equivalent separate initial states and compare
  outputs and state transitions without executing effects twice.
- Add an independent expected value/transition. Native/reference equality
  alone is not sufficient when they share a primitive. A reference for
  ISEMPTY expressed via ITEMS is a useful composition but shares the item
  cache; the slot-scan reference and occupancy expectations avoid that
  dependency. Independently test primitives used by the reference.
- Run the normal test target, and mutate the reference or its dependencies
  to show the expected rows detect a plausible wrong result. Do not
  regenerate expected rows from either engine.
- Keep the source readable; its execution cost is not the goal. Profile
  and prove observable equivalence separately before adding native
  substitution for a Rexx body. No performance or full-equivalence claim
  follows from this harness.

Run the small corpus within the existing semantic-boundaries test binary
(no separate CI job):

```sh
systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 \
  cargo test --locked -p correxxt --test semantic_boundaries reference_semantics
```

It needs neither an upstream checkout nor a special interpreter build.
This is useful independent of whether native substitutions ever ship.
It is not a prerequisite for the first release.
