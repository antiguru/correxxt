# Tables

A `.stringTable` finds a value by a name. Brackets store and fetch, and a name that has no value
answers `.nil`, the object that stands for nothing. `hasIndex` asks whether a name is there.

`allIndexes` is an array of the names. A table keeps them in no order you should count on, so sort
the array where the order matters. Capitals count in these names, unlike in a stem's.

```program
capital = .stringTable~new
capital["France"] = "Paris"
capital["Japan"] = "Tokyo"
capital["Kenya"] = "Nairobi"

say capital["Japan"]
if capital["Atlantis"] = .nil then say "Nobody knows."
say capital~hasIndex("Kenya") capital~items
do country over capital~allIndexes~sort
  say country":" capital[country]
end
```

```output
Tokyo
Nobody knows.
1 3
France: Paris
Japan: Tokyo
Kenya: Nairobi
```

## Task

The input has lines with a name and a number, such as `Ada 555`, and then an empty line. After it
come names, one to a line, until another empty line. Say the number of each of these names, or
`unknown`.

## Hint

Two loops follow each other, and both end at an empty line. The first fills the table. The second
looks a name up and compares the answer with `.nil`.

```input
Ada 555
Grace 777

Grace
Alan
Ada

```

```input
Zoe 1

Yan

```

```answer
numbers = .stringTable~new
do forever
  parse pull name number
  if name = "" then leave
  numbers[name] = number
end
do forever
  parse pull name
  if name = "" then leave
  if numbers~hasIndex(name) then say numbers[name]
  else say "unknown"
end
```

```settings
spec: classes/stringtable.html
```
