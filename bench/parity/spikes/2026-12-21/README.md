# Archived Correxxt clause prototypes

These patches are the original benchmark inputs, not changes to the built
interpreter. Keep this documentation checkout separate from the detached
runtime worktree. From this documentation checkout's root:

```sh
patches="$PWD/bench/parity/spikes/2026-12-21"
base=b36874ba58105d68cc8566fd442c17ca17a7e698
scratch=$(mktemp -d)
git worktree add --detach "$scratch/candidate" "$base"
cd "$scratch/candidate"

# For the compound-only experiment, stop after the first patch.
git apply "$patches/compound-clause.patch"
git apply "$patches/compare-increment.patch"

prlimit --as=8589934592 -- cargo +1.100.1 build --locked --release -j1 \
    -p correxxt -p correxxt-capi --lib --bin rexx
```

For the guarded two-clause region, apply only `guarded-region.patch` in a
fresh worktree at the same revision and use the same build. Keep JIT off
and pair each launcher with its matching library, as in the
[parity runner guide](../../../parity.md).

| Arm | Flags set by the executable wrapper |
| --- | --- |
| Both off | Neither flag |
| Compound only | `REXX_COMPOUND_BUMP_SPIKE=1` |
| Compound and comparison | `REXX_COMPOUND_BUMP_SPIKE=1 REXX_COMPARE_BRANCH_SPIKE=1` |
| Guarded region | `CORREXXT_REGION_SPIKE=1` on the separately patched build |

The runner clears these flags from its inherited environment. Set them in
the per-arm wrappers immediately before executing the launcher. Keep
`report` (compound/comparison) and `count` (region) out of timed runs.
