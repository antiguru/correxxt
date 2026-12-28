# Numbers

A string that looks like a number is one, and you can calculate with it. The operators are `+`,
`-`, `*` and `/`. Two more divide whole numbers: `%` gives the whole part of the quotient, and `//`
gives what remains. A power is written `**`.

Rexx calculates in decimal, as people do on paper. So `0.1 + 0.2` is exactly `0.3`, which many
other languages miss. A result keeps nine digits unless you ask for more, and `NUMERIC DIGITS` asks
for as many as you like.

```program
say 7 + 5 * 2
say 17 / 4   17 % 4   17 // 4
say 0.1 + 0.2
say 1 / 3
numeric digits 40
say 1 / 3
say 2 ** 100
```

```output
17
4.25 4 1
0.3
0.333333333
0.3333333333333333333333333333333333333333
1267650600228229401496703205376
```

## Task

A film lasts 142 minutes. Replace the program with one that works out the hours and the minutes and
says `2 hours and 22 minutes`.

## Hint

`142 % 60` is the number of whole hours. The other operator gives the minutes that remain. An
expression can stand between two strings in one `SAY`.

```answer
minutes = 142
say minutes % 60 "hours and" minutes // 60 "minutes"
```

```settings
spec: expressions/arithmetic.html
```
