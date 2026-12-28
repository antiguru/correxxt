# Repeat until done

Some loops cannot know how many rounds they need. `DO WHILE` tests its condition before each round,
so it may run no round at all. `DO UNTIL` tests after each round, so it runs at least one.

`DO FOREVER` has no condition. `LEAVE` ends the loop from inside, and `ITERATE` skips the rest of a
round and goes on with the next one. A program that never leaves runs until you press *Stop*. Try
it: put `--` in front of the line with `LEAVE`.

```program
n = 1
do while n < 100
  n = n * 3
end
say "The first power of 3 from 100 on is" n

i = 0
do forever
  i = i + 1
  if i // 2 = 1 then iterate
  if i > 6 then leave
  say i "is even"
end
```

```output
The first power of 3 from 100 on is 243
2 is even
4 is even
6 is even
```

## Task

Take a number. Halve it when it is even; otherwise multiply it by 3 and add 1. Repeat that until you
reach 1. Read the first number and say how many steps it took. For 6 that is `8`.

## Hint

`do while n \= 1` is the loop, with a counter that grows in each round. `n // 2 = 0` is true for an
even number, and `n % 2` halves it.

```input
6
```

```input
27
```

```input
1
```

```answer
pull n
steps = 0
do while n \= 1
  if n // 2 = 0 then n = n % 2
  else n = n * 3 + 1
  steps = steps + 1
end
say steps
```

```settings
spec: instructions/loop.html
```
