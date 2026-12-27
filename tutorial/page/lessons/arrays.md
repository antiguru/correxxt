# Arrays

An array holds objects in order. A list in parentheses makes one, and so does `.array~of`. Brackets
reach an entry, and `append` adds one at the end. `items` is how many there are.

`DO ... OVER` visits every entry in turn, with no counting. Methods such as `sort` work on the array
itself, and `toString` joins the entries, with the text between them that its second argument says.

```program
towns = ("Bern", "Geneva", "Basel")
towns~append("Chur")
say towns[2] "is one of" towns~items
do town over towns
  say town town~length
end
say towns~sort~toString("line", ", ")
```

```output
Geneva is one of 4
Bern 4
Geneva 6
Basel 5
Chur 4
Basel, Bern, Chur, Geneva
```

## Task

Read a line of numbers and say the smallest, the largest and the average, with one blank between
them. For `4 8 6` that is `4 8 6`, and for `1 2 6` it is `1 6 3`.

## Hint

`line~makeArray(" ")` turns the line into an array of its words. Go over it once, and keep the
smallest, the largest and the sum as you go. The first entry is a good start for the first two.

```input
4 8 6
```

```input
1 2 6
```

```input
10 9 -4 5
```

```answer
parse pull line
numbers = line~makeArray(" ")
smallest = numbers[1]
largest = numbers[1]
sum = 0
do n over numbers
  if n < smallest then smallest = n
  if n > largest then largest = n
  sum = sum + n
end
say smallest largest sum / numbers~items
```

```settings
spec: classes/array.html
```
