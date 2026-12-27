# Choose

`IF` tests a condition. What follows `THEN` runs when the condition holds, and what follows `ELSE`
runs when it does not. Either of them takes one instruction. Where you need several, put them
between `DO` and `END`.

The comparisons are `=`, `<`, `>`, `<=`, `>=` and `\=` for *not equal*. They compare numbers as
numbers, so `7` equals `7.0`. Other strings are equal when their characters are, and blanks at
either end do not count. Two conditions join with `&` for *and*, or with `|` for *or*.

```program
temperature = 31
if temperature > 28 then do
  say "It is hot."
  say "Drink something."
end
else say "It is bearable."

if temperature = 31.0 & temperature \= 30 then say "Exactly" temperature
```

```output
It is hot.
Drink something.
Exactly 31
```

## Task

Write a program that reads a number and says `negative`, `zero` or `positive`.

## Hint

An `ELSE` can hold another `IF`: `if n < 0 then say "negative"`, and on the next line
`else if n = 0 then` with its own answer.

```input
-3
```

```input
0.0
```

```input
12
```

```answer
pull n
if n < 0 then say "negative"
else if n = 0 then say "zero"
else say "positive"
```

```settings
spec: instructions/if.html
```
