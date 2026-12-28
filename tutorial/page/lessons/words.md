# Words

Much text is made of words with blanks between them, and Rexx counts and picks words directly.
`words(s)` is how many there are, and `word(s, n)` is the one at place `n`. `subword(s, n)` is
everything from there on, and `wordpos(w, s)` finds a word's place.

`space(s)` leaves one blank between any two words, or as many as its second argument says. With 0
it takes all blanks out. A loop from 1 to `words(s)` visits each word in turn.

```program
s = "pears   apples plums"
say words(s) "words, the second is" word(s, 2)
say subword(s, 2)
say wordpos("plums", s)
say space(s)
do i = 1 to words(s)
  say i":" word(s, i)
end
```

```output
3 words, the second is apples
apples plums
3
pears apples plums
1: pears
2: apples
3: plums
```

## Task

Read a line and say its longest word. Where two are equally long, say the first of them.

## Hint

Keep the longest word so far in a variable that starts out empty. A word replaces it only when it is
longer, not when it is just as long.

```input
a tutorial that runs in the browser
```

```input
one two six
```

```answer
parse pull line
longest = ""
do i = 1 to words(line)
  if length(word(line, i)) > length(longest) then longest = word(line, i)
end
say longest
```

```settings
spec: builtins/index.html
```
