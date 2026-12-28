# When it goes wrong

A program that goes wrong ends with a report. Its first lines show the clause that failed, after
the number of its line. Then come the error's number and a sentence about it, and a second number
with the details.

This program stops on its third line, and the editor marks that line. Read the second part of the
report first: it says what was wrong with the value.

A program that is not well formed does not start at all. Take a quote away and run the program to
see that report, then put the quote back.

```program
price = "12.50 francs"
say "One costs" price
total = price * 3
say "Three cost" total
```

```output
One costs 12.50 francs
     3 *-* total = price * 3
Error 41 running /lesson.rex line 3:  Bad arithmetic conversion.
Error 41.1:  Non-numeric value ("12.50 francs") used in arithmetic operation.
```

## Task

Repair the program, so that it says `One costs 12.50 francs` and then `Three cost 37.50 francs`.

## Hint

Keep only the number in `price`, and write `francs` where you say it.

```answer
price = 12.50
say "One costs" price "francs"
total = price * 3
say "Three cost" total "francs"
```

```settings
spec: conditions/errors.html
```
