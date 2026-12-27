# Functions

A name with a colon is a *label*, and a label can start a function of your own. `ARG` takes the
arguments that the call gives, in capitals, and `PARSE ARG` takes them as they are. `RETURN` ends
the function with its result.

`PROCEDURE` gives the function variables of its own. Without it, a function changes the variables of
its caller, which is easy to do by accident. The `EXIT` before the labels ends the main program.
Without it, the program would run on into the first function.

`CALL` runs a function whose result you do not need, and the result is in the variable `RESULT`.

```program
n = 5
say square(n) square(1.5)
call greet "Ada"
say "n is still" n
exit

square: procedure
  arg n
  n = n * n
  return n

greet: procedure
  parse arg name
  say "Hello," name
  return
```

```output
25 2.25
Hello, Ada
n is still 5
```

## Task

Write a function `max3`, which returns the largest of three numbers. Put it after these lines, which
take the place of the program:

```rexx
pull a b c
say max3(a, b, c)
exit
```

## Hint

`arg a, b, c` with commas takes three arguments. Compare them one after the other, and keep the
largest so far. The built-in function `max` is a shorter way.

```input
3 9 4
```

```input
-1 -7 -0.5
```

```answer
pull a b c
say max3(a, b, c)
exit

max3: procedure
  arg a, b, c
  largest = a
  if b > largest then largest = b
  if c > largest then largest = c
  return largest
```

```settings
spec: instructions/procedure.html
```
