# Routines

`::ROUTINE` is the other way to write a function. It is a *directive*, which stands at the end of
the program after everything that runs, so the program needs no `EXIT` before it. A routine always
has variables of its own. It also starts with the normal settings, whatever its caller has set.

`USE ARG` takes the arguments, and an argument can have a default: `use arg n, step = 1`. A routine
can call any other, itself included, and each call has its own variables. Something has to end such
a chain, which is what the `IF` in `factorial` does.

```program
do n = 0 to 20 by 5
  say n"! =" factorial(n)
end
say countdown(5) "and" countdown(9, 3)

::routine factorial
  use arg n
  numeric digits 30
  if n = 0 then return 1
  return n * factorial(n - 1)

::routine countdown
  use arg n, step = 1
  list = ""
  do i = n to 1 by -step
    list = list i
  end
  return strip(list)
```

```output
0! = 1
5! = 120
10! = 3628800
15! = 1307674368000
20! = 2432902008176640000
5 4 3 2 1 and 9 6 3
```

## Task

Read two whole numbers and say their greatest common divisor. Use a routine that calls itself: the
divisor of `a` and 0 is `a`, and the divisor of `a` and `b` is that of `b` and the remainder of `a`
divided by `b`.

## Hint

The remainder is `a // b`. The routine has two lines after its `USE ARG`, one for each half of the
rule.

```input
48 36
```

```input
17 5
```

```answer
pull a b
say gcd(a, b)

::routine gcd
  use arg a, b
  if b = 0 then return a
  return gcd(b, a // b)
```

```settings
spec: directives/routine.html
```
