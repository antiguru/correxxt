# Updating the ooRexx pin

correxxt pins three revisions: ooRexx itself (the `third_party/ooRexx` submodule), its test suite
ooTest, and its documentation oodocs. The tests compare correxxt with the first and run the groups
of the second, and checked-in tables are derived from all three. A bump moves all
three together, and the seven steps below are the order of work. Run the interpreters and the tests
under the [memory cap](developing.md#memory-cap).

1. [Choose the revisions](#1-choose-the-revisions)
2. [Move the pins](#2-move-the-pins)
3. [Build the new oracle](#3-build-the-new-oracle)
4. [Regenerate the derived files](#4-regenerate-the-derived-files)
5. [Add rows for new and changed test groups](#5-add-rows-for-new-and-changed-test-groups)
6. [Settle the differences](#6-settle-the-differences)
7. [Finish the pull request](#7-finish-the-pull-request)

## 1. Choose the revisions

* Check open PRs and active worktrees for an existing bump. Use one owning branch.
* Record the starting pins.
* The GitHub repositories `ooRexx/ooRexx`, `ooRexx/test` and `ooRexx/docs` mirror ooRexx's SVN. The
  last line of a commit's message names its SVN revision. Check for each of the three that this is
  the revision you mean to pin.
* Explain why the selected revisions belong together.

## 2. Move the pins

The pins live in several places, and a bump moves all of them in one commit:

* The `third_party/ooRexx` gitlink, and the revision that `README.md` names.
* `OOTEST_REVISION`, `OODOCS_REVISION` and the commit beside each in
  `scripts/setup-third-party.sh`.
* `corpus/suite-revision.txt`.
* The `OOTEST_REVISION` constant in `bif_assertions.rs` and `keyword_assertions.rs` in
  `src/correxxt/tests/`, and in `extract_bif.rs` and `extract_keyword.rs` in `src/extract/tests/`.
* The `# ootest revision N` stamp of `corpus/suite-licences.txt` and `corpus/suite-not-run.txt`.
* The revision in the header comments of `corpus/keyword-groups.txt`, `corpus/bif-exempt.txt` and
  `corpus/keyword-exempt.txt` ("Measured at ooTest rN").
* `corpus/suite-groups.txt`, the list of all groups with its stamp, regenerated as below.

`corpus/suite-groups.txt` is what checks that an ooTest checkout is complete, so do not generate it
from your checkout. Regenerate it from SVN at the pinned ooTest revision, which checks the mirror
too. It holds the canonical paths beneath `test/branches/5.3.0/trunk/ooRexx`, without the
`.testGroup` suffix:

```sh
revision=$(cat corpus/suite-revision.txt)
{
    printf '# ootest revision %s\n' "$revision"
    svn list -R -r "$revision" "https://svn.code.sf.net/p/oorexx/code-0/test/branches/5.3.0/trunk/ooRexx" \
        | sed -n 's/\.testGroup$//p' | LC_ALL=C sort
} > corpus/suite-groups.txt
```

Review the diff of this list and commit it with the pin. The suite gate compares the groups it finds
with these paths before it applies any group selection. The Rust whole-group reconciliation and the
conformance summary both require the complete set of judged paths before they accept a record marked
as a full run.

## 3. Build the new oracle

1. Commit the new `third_party/ooRexx` gitlink first. The `git submodule update` in the setup script
   resets an uncommitted one.
2. Run [the full setup](developing.md#add-oorexx) in the bump's own worktree, and verify the
   checkouts. The preflight reads the expected oodocs revision from `corpus/docs/`, so it calls the
   new `oodocs/rexxref` out of date until step 4 regenerates those files.
3. Stop the `rxapi` daemon that the oracle build started in the shared runtime directory, by PID,
   once the build ends.
4. Link that `third_party/oracle`, `ootest` and `oodocs` into every follow-up worktree.

After the bump merges, run setup again in each checkout that kept the old pins.

## 4. Regenerate the derived files

Build with `cargo build --workspace` before the tests, so `rexx` has its library and `rxapi` beside
it.

1. Regenerate the [error codes and builtin names](generated-files.md#error-codes-and-builtin-names).
   A new error code also needs a text in `src/inventory/messages/<major>.tsv`, a macro in
   `include/oorexxerrors.h` and the message count in `src/inventory/tests/errors.rs`.
2. Correct the table of the [built-in classes](generated-files.md#built-in-classes).
3. Regenerate the [tables from the documentation](generated-files.md#tables-from-the-documentation).
   Update the count tables of `extract_bif.rs` and `extract_keyword.rs`.
4. Compare the public interface with the
   [new headers](generated-files.md#comparison-with-oorexxs-headers).
5. When ooTest changed, regenerate the two concurrency fixtures, as below. They cannot be derived
   until the message texts exist.

### The concurrency fixtures

The two fixtures list the ooTest tests that concern concurrency, and those that a rule excludes. A
test prints their new rows. The variable selects the directory to scan. With it set, the test prints
both sections and returns before it checks the committed files, and `--nocapture` shows the rows
even when the test passes.

```sh
REXX_CONCURRENCY_ROOT="$PWD/ootest/ooRexx" cargo test -p correxxt --test concurrency_tests the_derived_list_is_the_committed_one -- --exact --nocapture
```

Copy the rows into the two files, without the labels and without the test harness output, including
the trailing test status and summary:

* the rows between `derived:` and `excluded:` into
  [`derived-list.txt`](../src/correxxt/tests/concurrency_tests/derived-list.txt)
* the rows after `excluded:` into
  [`exclusions.txt`](../src/correxxt/tests/concurrency_tests/exclusions.txt)

Review the two diffs. Then run the assertion with the variable unset:

```sh
env -u REXX_CONCURRENCY_ROOT cargo test -p correxxt --test concurrency_tests the_derived_list_is_the_committed_one -- --exact
```

Both commands must report one test passed. Run them from the repository root, one at a time.

## 5. Add rows for new and changed test groups

* A group that names a RexxUtil routine goes in `corpus/suite-rexxutil-groups.txt`. The command in
  that file's header derives the list.
* A Windows-only test gets its derived `NotRun` row in `corpus/suite-not-run.txt`. A group that
  tests a feature correxxt does not implement yet gets an `Excluded` row there, naming the issue
  that tracks the feature.
* An `Unspecified` row in `corpus/suite-licences.txt` names assertion lines by number. Check each
  one in a changed group against the same text at its new line.
* A group in the simulation gate gets its `corpus/sim-gate.tsv` rows, its calibration and its grown
  oracle sets (see [Simulation](design/testing.md#simulation)).
* The group counts in the `classic_api` test follow the oracle's own counts for the group.

## 6. Settle the differences

For each changed outcome:

1. Run the same small program with correxxt and with the pinned ooRexx under equivalent conditions.
   Compare stdout, stderr, exit status, and relevant condition codes or `SIGL` separately.
2. Check the affected suite harness too.
3. Preserve the [standing decisions](design/decisions.md).
4. Move a program on which both agree into the ordinary coverage that is checked against ooRexx.
5. Take a difference that no ruling covers to the owner, with both results.

Keep fixture allowances specific to the measured differences.

## 7. Finish the pull request

Post the owner's rulings on the bump PR as a comment, dated and marked as the owner's, when they
were given elsewhere: the reviewer reads the PR, not the conversation the rulings came from.

Check that each new host-dependent test ran on CI, by its duration or its output in the shard logs.
A test that skips there adds no coverage ([Rules for new tests](developing.md#rules-for-new-tests)).

Follow the [testing guide](design/testing.md) for focused checks. Then inspect the
[Gate workflow](../.github/workflows/gate.yml) on the exact head that you intend to merge:

* A push cancels the Gate run of the same branch, so collect fixes and push them together.
* Reuse an existing run for that SHA.
* Verify that **workspace in gate mode** ran with `REXX_CORPUS_GATE=1` and passed. A green decision
  job can leave the workspace job skipped.

Report the three pins, the tested SHA, the run link, the pass, fail and ignored counts, and
outstanding differences.
