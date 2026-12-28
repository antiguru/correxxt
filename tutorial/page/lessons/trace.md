# Watch it run

`TRACE` shows what a program does while it does it. `TRACE R` shows each clause with its line's
number, and after `>>>` the result it came to. `TRACE I` also shows every step in between, and
`TRACE N` goes back to the normal setting.

This program is meant to say the average of three numbers and says something else. The trace shows
which value is wrong and where it comes from. Trace lines go to the error output, which the console
shows in another colour.

```program
numbers = "4 8 6"
sum = 0
trace r
do i = 1 to 2
  sum = sum + word(numbers, i)
end
trace n
say sum / words(numbers)
```

```output
4
     4 *-* do i = 1 to 2
       >K>   "TO" => "2"
     5 *-*   sum = sum + word(numbers, i)
       >>>     "4"
     6 *-* end
     4 *-* do i = 1 to 2
       >>>     "1"
       >>>     "2"
     5 *-*   sum = sum + word(numbers, i)
       >>>     "12"
     6 *-* end
     4 *-* do i = 1 to 2
       >>>     "2"
       >>>     "3"
     7 *-* trace n
```

## Task

Repair the program, so that it says `6`.

## Hint

The trace shows the last round with `i` at 2, and there are three numbers. `words(numbers)` is a
better end for the loop than any fixed number.

```answer
numbers = "4 8 6"
sum = 0
do i = 1 to words(numbers)
  sum = sum + word(numbers, i)
end
say sum / words(numbers)
```

```settings
spec: instructions/trace.html
```
