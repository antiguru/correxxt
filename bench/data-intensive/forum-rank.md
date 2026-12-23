# Forum activity ranking

An original graph BI workload, not an official LDBC query, dataset, or result.
The default seed gives 12,000 people, 300 forums, 67,092 membership rows
and 240,000 posts. About 47% of posts go to one forum. Memberships overlap,
some edges repeat, and there is a long tail of small forums.

Rank forums created after day 40 by their distinct country-1 members, with
ascending IDs as the tiebreaker. Keep up to 32 forums with nonzero counts.
A post qualifies if it is in a selected forum, was written on or after day
70, and its author belongs to any selected forum. This last step is a
semijoin: two memberships must not count one post twice. Return the top 20
authors, again breaking ties by ascending ID. Include selected forum counts
and the total matching posts in the report to check the intermediate stages.

The Rexx generator writes four ASCII, pipe-delimited tables with row-count
headers. Run the opt-in parity case with `--case forum-rank` for capped
generation and paired interpreter runs. For an independent check, run
`sqlite3 < /path/to/bench/data-intensive/forum.sql` from the generated data
directory. Generation and the optional SQLite check are not timed.

## Witness and scale

Using the repository's documented 8 GiB cap, run the generator in an existing
empty output directory; the final argument is its path and can contain spaces:

```text
rexx generate-forum.rex 12000 300 240000 "/path/to/default data"
rexx generate-forum.rex --witness "/path/to/witness data"
rexx forum-rank.rex 2 20 "/path/to/witness data"
```

For the witness set `:forum_limit` in the SQL reference to 2. Its exact output:

```text
F 1 2
F 2 2
M 5
P 1 2
P 2 2
P 3 1
```

A wrong multiplicity-preserving membership join counts 11 posts, not five.
The witness also covers stable forum/author ties, cross-forum eligibility,
and rejection of too-early posts and authors outside the selection.
