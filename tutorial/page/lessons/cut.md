# Cut and search

A function takes its arguments in parentheses, right after its name, and its result stands in the
call's place. Rexx has many functions for text. Positions count from 1.

* `length(s)` is the number of characters.
* `substr(s, n, k)` is `k` characters from position `n` on.
* `left(s, k)` and `right(s, k)` cut from one end, or fill up with blanks.
* `pos(what, s)` finds where `what` starts in `s`, and is 0 where it does not occur.
* `changestr(old, s, new)` replaces every `old`.
* `upper(s)` and `reverse(s)` do what they say.

`right` with a third argument fills up with that character, which gives numbers their leading
zeros.

```program
s = "the quick brown fox"
say length(s)
say substr(s, 5, 5)
say pos("brown", s) pos("cat", s)
say changestr("quick", s, "slow")
say upper(left(s, 3)) reverse("stressed")
say right(7, 3, "0")
```

```output
19
quick
11 0
the slow brown fox
THE desserts
007
```

## Task

Read a word and say whether it reads the same from both ends: `yes` or `no`. Capitals make no
difference, so `Anna` does.

## Hint

`PULL` gives you the line in capitals already. Compare it with what one of the functions makes of
it.

```input
Anna
```

```input
Rexx
```

```input
level
```

```answer
pull word
if word = reverse(word) then say "yes"
else say "no"
```

```settings
spec: builtins/index.html
```
