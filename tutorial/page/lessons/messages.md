# Send a message

Every value in Rexx is an object, and you ask an object for something by sending it a *message*.
The operator is `~`, which is called twiddle. `"rexx"~upper` sends the message `upper` to a string,
and the answer takes its place.

Strings understand messages for most of the functions you have met, so you can write
`s~length` for `length(s)`. Messages read from left to right, one after the other, where functions
nest from the inside out. Compare the last two lines of the program, which do the same.

```program
s = "open object rexx"
say s~length
say s~word(2)~upper
say s~pos("object")
say s~changestr("open ", "")~reverse~left(4)
say left(reverse(changestr("open ", s, "")), 4)
```

```output
16
OBJECT
6
xxer
xxer
```

## Task

Read a name such as `ada lovelace` and say it with a capital at the start of each of its two words:
`Ada Lovelace`. Use messages for all of it.

## Hint

`w~left(1)~upper` is the first letter in capitals, and `w~substr(2)` is everything after it. Join
the two with `||`.

```input
ada lovelace
```

```input
grace hopper
```

```answer
parse pull first last
say first~left(1)~upper || first~substr(2) last~left(1)~upper || last~substr(2)
```

```settings
spec: expressions/messages.html
```
