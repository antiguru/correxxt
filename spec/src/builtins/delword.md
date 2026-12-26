---
element: DELWORD
kind: builtin
syntax: "DELWORD(string, n [, length])"
ansi: "9.3.10"
rexxref: "Functions > Built-in Functions > DELWORD (Delete Word)"
deviations: [4]
---

# DELWORD

DELWORD deletes a run of words from a string, selected by word number and
word count, and answers what is left. Words are those of
[the word rule](r:bif.index.words.split).

## Arguments

r[bif.delword.method]
DELWORD is a builtin that runs as a [String method](r:class.string.builtins),
and `string`, its first argument, is the receiver; `n` and `length` become the
message's arguments, in that order. `string` is a
[string](r:conv.string.null), `n` is a [word
number](r:bif.index.words.number), and `length` is a
[length](r:conv.length.check) that counts words. The arguments are checked as
[the conventions](r:conv.check.order) give, and the argument count
by the [builtin call rules](r:bif.index.call.count): two are required and
three is the most.

```rexx
say delword('Pack my box jugs', 2, 1) 'Pack my box jugs'~delword(2, 1) '[' || 'Pack my box jugs'~delword(2) || ']'
signal on syntax name a
say delword('a b', 0)
a: say condition('o')~code
signal on syntax name b
say delword('a b', 1, -1)
b: say condition('o')~code
signal on syntax name c
say delword('a b')
c: say condition('o')~code
signal on syntax name d
say delword('a b', 1, 1, 1)
d: say condition('o')~code
signal on syntax name e
say delword(, 1)
e: say condition('o')~code
signal on syntax name f
say delword('a b', 'x')
f: say condition('o')~code
signal on syntax name g
say delword('a b', 0, -1)
g: say wordpos(condition('o')~code, '40.14 40.13') > 0
signal on syntax name h
say delword('a b', )
h: say condition('o')~code
```

```output
Pack box jugs Pack box jugs [Pack ]
40.14
40.13
40.3
40.4
40.5
40.12
1
40.3
```

r[bif.delword.length.default]
When `length` is omitted, it is as if it were large enough to reach the
last word of `string`: the deletion takes word `n` and every word after it.

```rexx
say '['delword('Pack my box jugs', 3)']' '['delword('Pack my box jugs', 1)']'
```

```output
[Pack my ] []
```

## The result

r[bif.delword.result]
When `n` is at most the number of words of `string`, the deleted run begins
at the first character of word `n` and extends over `length` words,
or over every word from word `n` on when there are fewer than `length` of
them, and over the whitespace that follows the last of them; whitespace before
word `n` is kept. DELWORD returns the characters before the deleted run
followed by the characters after it.

```rexx
say '['delword('Pack my box  jugs', 2, 2)']' '['delword('Pack my   box jugs', 3, 1)']',
    '['delword('Pack my box jugs', 2, 1)']'
say '['delword('  Pack  my  box  jugs  ', 2, 1)']' '['delword('  Pack  my  box  jugs  ', 1, 1)']'
```

```output
[Pack jugs] [Pack my   jugs] [Pack box jugs]
[  Pack  box  jugs  ] [  my  box  jugs  ]
```

r[bif.delword.trailing]
Deleting through the last word of `string` therefore removes the whitespace
after it as well, and the result is the characters before word `n`, their
trailing whitespace included; deleting the first word keeps the whitespace
before it.

```rexx
say '['delword('Pack my box jugs ', 3)']' '['delword('Pack my box jugs  ', 4, 1)']',
    '['delword('  a  b  ', 1)']' '['delword('  a  b  ', 2)']'
```

```output
[Pack my ] [Pack my box ] [  ] [  a  ]
```

r[bif.delword.whitespace]
Whitespace is [blank and tab](r:conv.string.whitespace), and the rules above
treat the two alike: a tab between words, or after the last deleted word, is
deleted or kept exactly as a blank would be, and the characters that stay are
copied unchanged. A character that is not whitespace, such as a line feed, is
part of a word.

```rexx
t = '09'x
say c2x(delword('a' || t || 'b' || t || 'c', 2, 1)) c2x(delword('a' || t || 'b' || t || 'c', 1, 1))
say c2x(delword('a' || '0a'x || 'b c', 1, 1)) c2x(delword('a b' || t || '  ' || t, 2, 1))
```

```output
610963 620963
63 6120
```

r[bif.delword.past-end]
When `n` is greater than the number of words of `string`, nothing is deleted
and the result is `string` unchanged, whitespace included, for every `n` that
passes its check and every `length` that passes its. So it is when `string`
has no words.

```rexx
say '['delword('Pack my box jugs', 5)']' '['delword('  a  b  ', 3, 2)']',
    '['delword('', 1)']' '['delword('   ', 2)']' '['delword('   ', 1)']',
    '['delword('a b', 999999999999999999)']'
```

```output
[Pack my box jugs] [  a  b  ] [] [   ] [   ] [a b]
```

r[bif.delword.length.zero]
When `length` is 0, nothing is deleted and the result is `string`
unchanged, for every `n` that passes its check.

```rexx
say '['delword('  a  b  ', 1, 0)']' '['delword('  a  b  ', 2, 0)']' '['delword('a b', 9, 0)']'
```

```output
[  a  b  ] [  a  b  ] [a b]
```

r[bif.delword.length.large]
A `length` greater than the number of words from word `n` to the last is
the same as the number of them, however large it is.

```rexx
say '['delword('a b c d', 2, 2)']' '['delword('a b c d', 2, 3)']' '['delword('a b c d', 2, 999999999999999999)']'
```

```output
[a d] [a ] [a ]
```

## Deviations

r[bif.delword.deviation.4]
correxxt does not specify whether the answer of DELWORD is the same object as
another string of equal value: as `string` itself, when the call deletes
nothing, as `delword(s, 99)` does, or as an equal string produced some other
way, such as the literal `'a b'`. Through `identityHash`, or as a key of an
`IdentityTable`, the answer may be either, and a program can rely only on the
value, which is equal under `==`. ooRexx differs: it often answers a new
object where correxxt answers the existing one.

```rexx
s = 'a ' || 'b'
say (delword(s, 3) == s) (delword('a b c', 3) == 'a b ')
```

```output alike
1 1
```
