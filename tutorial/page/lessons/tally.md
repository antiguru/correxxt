# Count things

A stem whose places are words can count how often each word occurs. Set the whole stem to 0 first,
and add 1 at the place of each word you meet. The stem does not remember in which order the words
came, so the program keeps a list of those it has seen.

The program below does this for the letters of a word. Take note of `seen`, which grows only when a
letter is new.

```program
word = "MISSISSIPPI"
count. = 0
seen = ""
do i = 1 to length(word)
  letter = substr(word, i, 1)
  if count.letter = 0 then seen = seen letter
  count.letter = count.letter + 1
end
do i = 1 to words(seen)
  letter = word(seen, i)
  say letter count.letter
end
```

```output
M 1
I 4
S 4
P 2
```

## Task

Read a line and say each of its words with how often it occurs, in the order of their first
appearance. Capitals make no difference, so say the words in capitals: `THE 2`.

## Hint

The program needs few changes. `PULL` reads the line in capitals, the loop runs over its words, and
`word(line, i)` takes the place of `substr`.

```input
the cat and the dog and the bird
```

```input
one One ONE two
```

```answer
pull line
count. = 0
seen = ""
do i = 1 to words(line)
  w = word(line, i)
  if count.w = 0 then seen = seen w
  count.w = count.w + 1
end
do i = 1 to words(seen)
  w = word(seen, i)
  say w count.w
end
```

```settings
spec: expressions/variables.html
```
