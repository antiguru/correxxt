---
name: bump-oorexx-pin
description: Use when updating correxxt's pinned ooRexx interpreter, ooTest suite, and oodocs reference or verifying a PR that changes those pins.
---

# Bump the ooRexx pin

Follow [Updating the ooRexx pin](../../../docs/developing.md#updating-the-oorexx-pin)
for branch ownership, independent revision checks, fixture regeneration and
validation, and verification of the strict Gate on the intended head.
Regenerate `corpus/suite-groups.txt` from the independently pinned remote ooTest
group census using that recipe, and review the added and removed paths.
Observe the [repository instructions](../../../AGENTS.md) for clean-room work,
pinned-source handling, and the memory cap. Run one Cargo command at a time.
Compare each changed witness on correxxt and the pinned ooRexx oracle before
classifying the result or asking the owner for a language ruling.

Sort the differences the new oracle shows into behaviour ooRexx changed in the
window, defects of correxxt the new tests found, and new features. Follow
changed behaviour unless a Deviation or standing decision says otherwise, fix
the defects, and exclude a group that tests a feature correxxt lacks under an
issue. Give each cluster of differences its own worktree branched from the bump,
with the bump's oracle, `ootest` and `oodocs` linked in, and bring its commits
onto the bump branch. Read Deviations against the new oracle too: one that no
longer differs is withdrawn, and a new or wider one needs the owner's ruling.

Post rulings the owner gave outside the PR on it, so that its reviewer sees
them, and check in the CI logs that each new host-dependent test ran rather
than skipped.
