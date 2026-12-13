---
name: bump-oorexx-pin
description: Use when updating correxxt's pinned ooRexx interpreter, ooTest suite, and oodocs reference or verifying a PR that changes those pins.
---

# Bump the ooRexx pin

Follow [Updating the ooRexx pin](../../../docs/developing.md#updating-the-oorexx-pin)
for branch ownership, independent revision checks, fixture regeneration and
validation, and verification of the strict Gate on the intended head.
Observe the [repository instructions](../../../AGENTS.md) for clean-room work,
pinned-source handling, and the memory cap. Run one Cargo command at a time.
Compare each changed witness on correxxt and the pinned ooRexx oracle before
classifying the result or asking the owner for a language ruling.
