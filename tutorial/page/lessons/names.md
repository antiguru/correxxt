# Names and values

A variable gets its value with `=`, and nothing has to be declared first. The value is a string of
characters, whatever it stands for. Capitals do not matter in a variable's name either, so `City`
and `CITY` are the same variable.

Strings join when they stand beside each other. With a blank between two of them, the result has
one blank there, however many you type. The operator `||` joins two strings with nothing between
them, and so does writing a string right against a name, as in `river"side"`.

A variable that has no value yet stands for its own name in capitals. The last line of the program
shows that with a name nobody has set.

```program
city = "Zurich"
river = "Limmat"
say city "lies on the" river
say city || "berg"
say river"quai"
say country
```

```output
Zurich lies on the Limmat
Zurichberg
Limmatquai
COUNTRY
```

## Task

Give `country` a value, so that the last line says `Zurich is in Switzerland`. Use the variables
`city` and `country` in that line.

## Hint

Set `country` before the `SAY` that uses it, and put the words between the two names in quotes:
`" is in "` would leave two blanks on each side, so leave the blanks out of the quotes.

```answer
city = "Zurich"
river = "Limmat"
country = "Switzerland"
say city "lies on the" river
say city || "berg"
say river"quai"
say city "is in" country
```

```settings
spec: expressions/concatenation.html
```
