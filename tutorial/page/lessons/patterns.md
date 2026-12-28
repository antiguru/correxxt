# Parse by pattern

A list of names can also hold patterns. A string in quotes is searched for, and the value is cut
there. What stands before it goes to the names on its left, and what follows goes to those on its
right. The pattern itself goes to nobody.

A number is a pattern as well. It cuts at that position in the value, which suits text in fixed
columns. A name in parentheses is a pattern with the text that the variable holds.

```program
parse value "2026-12-27T08:30" with year "-" month "-" day "T" time
say day"."month"."year "at" time

parse value "A17Basel" with row 2 seat 4 town
say row seat town

mark = "=>"
parse value "key => value" with left (mark) right
say "["left"]" "["right"]"
```

```output
27.12.2026 at 08:30
A 17 Basel
[key ] [ value]
```

## Task

Read an address of a web page, such as `https://example.org/docs/index.html`. Say its host and its
path on two lines: `example.org` and then `/docs/index.html`.

## Hint

`"://"` and `"/"` are the two patterns. The second one is lost in the cut, so put it back in front
of the path.

```input
https://example.org/docs/index.html
```

```input
http://localhost:8080/a/b/c
```

```answer
parse pull "://" host "/" path
say host
say "/"path
```

```settings
spec: parsing/patterns.html
```
