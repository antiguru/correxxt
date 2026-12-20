# Forum activity ranking

An original, synthetic benchmark inspired by forum activity queries in graph
BI workloads. It is not an LDBC benchmark, dataset, or score.

The default fixed-seed dataset has 12,000 people, 300 forums, 67,092
membership rows and 240,000 posts. Nearly half the posts go to forum 1. There
are overlapping memberships, repeated identical membership rows, and a long
tail of forums; a few people also write substantially more than most. Input
tables are four LF-terminated, ASCII, pipe-delimited files. The first line of
each file is its row count so that EOF handling is not in the inner loops.
IDs are dense and 1-based for people, forums and posts.

1. Rank forums created after day 40 by the count of **distinct** members in
   country 1. Keep up to 32 forums with nonzero counts, sorting by count
   descending then forum ID ascending.
2. Take posts dated day 70 or later, in a selected forum, whose author belongs
   to **any** selected forum. This is a semijoin; the author's country and
   membership in the forum they posted in are immaterial at this point.
3. Count these posts per author. Print up to 20 authors in count-descending,
   person-ID-ascending order. Print the selected forums and the total
   matched post count as well so the answer checks intermediates, not only
   the top result.

The implementation uses indexed stems and bounded top-k scans. It scans the
membership file twice deliberately: first to rank forums, then to determine
eligible authors without materializing a multiply joined intermediate.
Time including text ingestion and index construction is an end-to-end Rexx
measurement, not a compute-only comparison with a preloaded implementation.

## Reproduce

From the directory containing the fixture, generate the inputs and expected
result with standard-library SQLite on Python 3.12+:

```sh
python3 generate-forum.py --output default
python3 generate-forum.py --output witness --witness
```

For each interpreter, run with the benchmark harness's 8 GiB cap and its own
private API service directory. The program takes `32 20 /path/to/input`
(forum limit, author limit, then directory, which may contain spaces).
With the Correxxt harness available:

```sh
bash /path/to/correxxt/scripts/rss-cap.sh 8388608 python3 check-forum.py \
  --oracle /path/to/oorexx/bin/rexx --candidate /path/to/correxxt/rexx \
  --harness /path/to/correxxt/scripts/bench-parity.py \
  --folder default --output default-smoke
# Repeat with --folder witness --output witness-smoke --forum-limit 2.
```

`check-forum.py` requires a zero exit, empty stderr, and exact byte equality to the
SQLite output. It only smokes the workload; it does not report timings.
For deterministic performance comparisons, generate and validate the same
input once, record its digests, and use a quiet pinned core and paired runs.
For a compute-only comparison, load equivalent typed columns outside the
timer and attribute ingestion and index building separately.

## Witness

The nine-post witness has a duplicated edge and an author in two top forums.
A multiplicity-preserving membership join counts 11 instead of the correct
five posts. Three forums tie for two country-1 members and the two lowest IDs
are selected; the two highest-scoring authors also tie and must appear in
ascending ID order. An outside-country author qualifies through membership
in a different selected forum. Earlier posts, unselected forums, and
unqualified authors are rejected. The generator checks both the exact
known report and the failure of the deliberately wrong SQL join.
