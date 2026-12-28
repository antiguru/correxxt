# Count

`DO` with a name and two numbers repeats what stands before its `END`. The variable has the first
number in the first round and grows by one in each round after it. `BY` changes the step, and a
negative step counts down.

`DO` with one number repeats that many times and counts nothing. That is handy for a line of stars.

```program
do i = 1 to 3
  say "round" i
end

do i = 10 to 0 by -5
  say i "to go"
end

stars = ""
do 5
  stars = stars"*"
end
say stars
```

```output
round 1
round 2
round 3
10 to go
5 to go
0 to go
*****
```

## Task

Read a number and say the sum of all whole numbers from 1 to it. For 4 that is `10`.

## Hint

Set a variable to 0 before the loop, and add the counter to it in each round. The `SAY` comes after
the `END`.

```input
4
```

```input
100
```

```answer
pull n
sum = 0
do i = 1 to n
  sum = sum + i
end
say sum
```

```settings
spec: instructions/do.html
```
