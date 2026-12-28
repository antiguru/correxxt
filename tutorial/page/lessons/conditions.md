# Handle an error

An error need not end the program. `SIGNAL ON SYNTAX` says where to go on when one happens: at the
label `SYNTAX`, or at the one after `NAME`. The variable `SIGL` has the number of the line that
failed, `RC` has the error's number, and `errortext` turns that number into words.

The jump leaves the loop or the function it came from for good, and it also switches the trap off.
So a program that wants to go on puts the risky part into a function, as `try` does here. Each call
sets its own trap.

```program
do divisor over (4, 0, "x")
  say "100 /" divisor "is" try(100, divisor)
end
exit

try: procedure
  parse arg a, b
  signal on syntax name failed
  return a / b
failed:
  return "not possible, error" rc":" errortext(rc)
```

```output
100 / 4 is 25
100 / 0 is not possible, error 42: Arithmetic overflow/underflow.
100 / x is not possible, error 41: Bad arithmetic conversion.
```

## Task

Read lines until an empty one comes. Each holds an expression such as `2 + 3 * 4`. Say the result of
each, or `error` where it cannot be worked out. `INTERPRET` runs a string as a program:
`interpret "value =" text` sets `value`.

## Hint

Put `SIGNAL ON SYNTAX`, `INTERPRET` and `RETURN value` into a function with one argument, and return
`"error"` from the label where the trap leads.

```input
2 + 3 * 4
1 / 0
(1 + 2

```

```input
7 // 4
2 ** 10

```

```answer
do forever
  parse pull text
  if text = "" then leave
  say evaluate(text)
end
exit

evaluate: procedure
  parse arg text
  signal on syntax
  interpret "value =" text
  return value
syntax:
  return "error"
```

```settings
spec: conditions/traps.html
```
