# Take a line apart

`PARSE VAR` takes a variable's value apart into other variables. Each name in the list gets one
word, and the last name gets all that is left. A period in place of a name throws a word away.

`PARSE PULL` from the lesson about questions is the same instruction. It takes a line from the
keyboard apart, so it can fill several names at once. The original value stays as it was.

```program
entry = "Ada Lovelace 1815 London mathematician and writer"
parse var entry first last born . work
say last"," first
say "born in" born
say "known as" work
say entry
```

```output
Lovelace, Ada
born in 1815
known as mathematician and writer
Ada Lovelace 1815 London mathematician and writer
```

## Task

Each line of input has an amount, a unit and a thing, as in `3 kg potatoes`. The thing can have more
than one word. Read one line and say it in this order: `potatoes: 3 kg`.

## Hint

One `PARSE PULL` with three names does the reading. The third name gets all the remaining words.

```input
3 kg potatoes
```

```input
250 ml cold milk
```

```answer
parse pull amount unit thing
say thing":" amount unit
```

```settings
spec: instructions/parse.html
```
