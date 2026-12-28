# Two things at once

`start` sends a message and does not wait for the answer. The method then runs in an *activity* of
its own beside the program. What `start` returns is a message object, and `result` on that object
waits for the method to end and answers what it returned.

Two methods of one object wait for each other, so this program makes two objects. Each sleeps
between its lines, and so the lines of the two take turns.

```program
first = .cook~new~start("prepare", "soup", 3)
second = .cook~new~start("prepare", "salad", 2)
say "Both are at work."
say first~result
say second~result

::class cook
::method prepare
  use arg dish, steps
  do i = 1 to steps
    call syssleep 0.2
    say "  "dish": step" i
  end
  return dish "is ready"
```

```output
Both are at work.
  soup: step 1
  salad: step 1
  soup: step 2
  salad: step 2
  soup: step 3
soup is ready
salad is ready
```

## Task

Work out two sums at the same time, and then say their total. Write a class `adder` with a method
`sum`, which returns the sum of the whole numbers from its first argument to its second. Start one
for 1 to 500 and one for 501 to 1000. The program says `500500`.

## Hint

Keep both message objects first, and ask for the results only after both have started:
`say a~result + b~result`.

```answer
a = .adder~new~start("sum", 1, 500)
b = .adder~new~start("sum", 501, 1000)
say a~result + b~result

::class adder
::method sum
  use arg low, high
  total = 0
  do i = low to high
    total = total + i
  end
  return total
```

```settings
spec: concurrency/index.html
```
