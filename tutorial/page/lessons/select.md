# Choose among many

`SELECT` keeps a long row of choices readable. It takes the first `WHEN` whose condition holds and
skips the rest. `OTHERWISE` is for the case that none does.

The order matters for that reason. In the program, a score of 95 is also above 50, but the first
`WHEN` has already answered.

```program
score = 72
select
  when score >= 90 then say "excellent"
  when score >= 70 then say "good"
  when score >= 50 then say "passed"
  otherwise say "not yet"
end
```

```output
good
```

## Task

Read the number of a month and say how many days it has in a year that is not a leap year. Say
`no such month` for a number that names none.

## Hint

One `WHEN` can hold several conditions with `|` between them. April, June, September and November
have 30 days. Test for a number below 1 or above 12 first, and then `OTHERWISE` can answer 31.

```input
2
```

```input
11
```

```input
12
```

```input
13
```

```answer
pull month
select
  when month < 1 | month > 12 then say "no such month"
  when month = 2 then say 28
  when month = 4 | month = 6 | month = 9 | month = 11 then say 30
  otherwise say 31
end
```

```settings
spec: instructions/select.html
```
