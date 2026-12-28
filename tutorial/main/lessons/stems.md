# Stems

A name with a period in it is a *compound variable*. The part up to the first period is the stem,
and what follows is replaced by its value. So `square.i` with `i` at 3 is the variable `SQUARE.3`.
That makes a table, whose places can be numbers or any other text.

By custom, place 0 holds how many entries there are. An assignment to the stem alone, with its
period, sets every place at once, and those you have not thought of yet as well.

```program
do i = 1 to 4
  square.i = i * i
end
square.0 = 4
say "The last of" square.0 "is" square.4

price. = "unknown"
price.apple = 0.80
price.pear = 1.10
fruit = "PEAR"
say price.fruit
fruit = "KIWI"
say price.fruit
```

```output
The last of 4 is 16
1.10
unknown
```

## Task

Read lines until an empty one comes, and then say them in the opposite order.

## Hint

Count the lines as you read them, and use the counter as the place: `line.n`. A loop with `BY -1`
says them. `line.0` is a good place for the number of lines.

```input
first
second
third

```

```input
only one

```

```answer
n = 0
do forever
  parse pull text
  if text = "" then leave
  n = n + 1
  line.n = text
end
do i = n to 1 by -1
  say line.i
end
```

```settings
spec: expressions/variables.html
```
