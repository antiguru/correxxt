---
element: "SysStemInsert"
kind: function
syntax: "SysStemInsert(stem, position, value)"
rexxref: "Rexx Utilities (RexxUtil) > SysStemInsert"
---

# SysStemInsert

SysStemInsert puts one new item into a stem array at a place of the array:
the items from that place move up, and the count of the stem gets larger by
one. It answers `0` when it has done so. A call that cannot be done raises a
`SYNTAX` condition and never answers another number. The stem array is the one
that [the chapter page](index.md) describes.

> **Note.** Most examples of this page run in a routine that sets the stem to
> the four items `a b c d` before every call, and that prints the answer or
> the error code, and then the stem as its count, a colon and its items.

## Arguments

r[util.syssteminsert.args]
`stem`, `position` and `value` are all required. `stem` names a stem as [the
stem name rule](r:util.index.stemname) says. The call follows [the argument
rule](r:util.index.args): an argument that is missing, or is omitted, raises
`SYNTAX 88.901`, and a fourth argument raises `SYNTAX 88.922` ([the precedence rule](r:conv.error.precedence) says which of the two a call with both raises).
`position` is read as a whole number that is at least `1`, with its blanks, a
leading plus sign, a decimal point and an exponent, so that `' 2 '` and `1e0`
are numbers. The value is read as [the whole-number rule](r:util.index.whole)
says, so that `1.0000000000000000001` is fractional, and it must be less than
10\*\*18. A `position` that is `0`, negative, fractional, text, the null
string or too large raises `SYNTAX 88.905`. An object that is not a string is
read by its `request('STRING')`, and when that answers no string, by its
`STRING` method, so that `.nil` is read as `The NIL object` and raises `SYNTAX
88.905`. `value` is any object, and the null string and a string of blanks are
values.

```rexx
call try "SysStemInsert()"
call try "SysStemInsert('s.')"
call try "SysStemInsert('s.', 2)"
call try "SysStemInsert('s.', 2, )"
call try "SysStemInsert('s.', , 'v')"
call try "SysStemInsert('s.', 2, 'v', 'w')"
call try "SysStemInsert('s.', 0, 'v')"
call try "SysStemInsert('s.', -1, 'v')"
call try "SysStemInsert('s.', 1.5, 'v')"
call try "SysStemInsert('s.', 'x', 'v')"
call try "SysStemInsert('s.', '', 'v')"
call try "SysStemInsert('s.', .nil, 'v')"
call try "SysStemInsert('s.', ' 2 ', 'v')"
call try "SysStemInsert('s.', 1e0, 'v')"
call try "SysStemInsert('s.', +1, 'v')"
call try "SysStemInsert('s.', 2, '')"
call try "SysStemInsert('s.', 2, '  pad  ')"
call try "SysStemInsert('s.', 2, 12)"
call try "SysStemInsert(.mutablebuffer~new('s.'), .mutablebuffer~new('2'), 'v')"
call try "SysStemInsert('s.', .one~new, 'v')"
call try "SysStemInsert('s.', 100e-2, 'v')"
call try "SysStemInsert('s.', 1e18, 'v')"
call try "SysStemInsert('s.', 1.0000000000000000001, 'v')"
call try "SysStemInsert('s.', '1.00000000000000000001', 'v')"
numeric digits 3
call try "SysStemInsert('s.', 1.0001, 'v')"
exit
try:
  parse arg ex
  call reset
  signal on syntax name e
  interpret 'r = ' ex
  say r show()
  return
e: say condition('o')~code show()
  return
reset:
  s.0 = 4; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'; s.4 = 'd'
  return
show: procedure expose s.
  out = s.0 ':'
  do i = 1 to s.0; out = out '[' || s.i || ']'; end
  return out
::class one
::method string
  return '1'
```

```output
88.901 4 : [a] [b] [c] [d]
88.901 4 : [a] [b] [c] [d]
88.901 4 : [a] [b] [c] [d]
88.901 4 : [a] [b] [c] [d]
88.901 4 : [a] [b] [c] [d]
88.922 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
0 5 : [a] [v] [b] [c] [d]
0 5 : [v] [a] [b] [c] [d]
0 5 : [v] [a] [b] [c] [d]
0 5 : [a] [] [b] [c] [d]
0 5 : [a] [  pad  ] [b] [c] [d]
0 5 : [a] [12] [b] [c] [d]
0 5 : [a] [v] [b] [c] [d]
0 5 : [v] [a] [b] [c] [d]
0 5 : [v] [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
0 5 : [v] [a] [b] [c] [d]
88.905 4 : [a] [b] [c] [d]
```

## What is inserted

r[util.syssteminsert.insert]
The call moves the items `position` to the count of the stem up by one place,
one at a time from the last, and stores `value` in the tail `position`. The
count of the stem is then its old count plus one, written as a plain whole
number. `position` may be one past the count, and the value is then appended;
the stem may be empty, and `position` is then `1`. A tail above the old count
is overwritten when an item moves into it. The value is stored as it is, so
that an object is the item itself and not its string, and `.nil` is stored as
`.nil`. The items below `position` are not read or changed.

```rexx
call try "SysStemInsert('s.', 1, 'n')"
call try "SysStemInsert('s.', 2, 'n')"
call try "SysStemInsert('s.', 4, 'n')"
call try "SysStemInsert('s.', 5, 'n')"
call try "SysStemInsert('s.', 1, 'n')", "s.0 = '04'"
call try "SysStemInsert('s.', 1, 'n')", "s.0 = 0"
call try "SysStemInsert('s.', 1, 'n')", "drop s.; s.0 = 0"
call try "SysStemInsert('s.', 1, 'n')", "s.5 = 'beyond'"
call try "SysStemInsert('s.', 5, 'n')", "s.5 = 'beyond'"
call try "SysStemInsert('s.', 5, 'n')", "s.6 = 'beyond'"
s.0 = 4; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'; s.4 = 'd'
o = .array~of(7)
call SysStemInsert 's.', 1, o
say s.0 (s.1 == o) s.1~class~id s.2
call SysStemInsert 's.', 1, .nil
say s.0 (s.1 == .nil) s.2~class~id
exit
try:
  parse arg ex, setup
  s.0 = 4; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'; s.4 = 'd'
  interpret setup
  signal on syntax name e
  interpret 'r = ' ex
  say r show()
  return
e: say condition('o')~code show()
  return
show: procedure expose s.
  out = s.0 ':'
  do i = 1 to s.0; out = out s.i; end
  return out '|' s.5 s.6
```

```output
0 5 : n a b c d | d S.6
0 5 : a n b c d | d S.6
0 5 : a b c n d | d S.6
0 5 : a b c d n | n S.6
0 5 : n a b c d | d S.6
0 1 : n | d S.6
0 1 : n | S.5 S.6
0 5 : n a b c d | d S.6
0 5 : a b c d n | n S.6
0 5 : a b c d n | n beyond
5 1 Array a
6 1 Array
```

r[util.syssteminsert.range]
The call raises `SYNTAX 40.923`, and changes nothing, when `position` is more
than one past the count of the stem: an array of four items takes the
positions `1` to `5`, and an empty one takes only `1`. A count below `0` is a
count, and every `position` is then past it.

```rexx
call try "SysStemInsert('s.', 6, 'n')"
call try "SysStemInsert('s.', 99999999999, 'n')"
call try "SysStemInsert('s.', 2, 'n')", "s.0 = 0"
call try "SysStemInsert('s.', 3, 'n')", "s.0 = 1"
call try "SysStemInsert('s.', 1, 'n')", "s.0 = -1"
call try "SysStemInsert('s.', 2, 'n')", "s.0 = -1"
exit
try:
  parse arg ex, setup
  s.0 = 4; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'; s.4 = 'd'
  interpret setup
  signal on syntax name e
  interpret 'r = ' ex
  say r s.0
  return
e: say condition('o')~code s.0
  return
```

```output
40.923 4
40.923 4
40.923 0
40.923 1
40.923 -1
40.923 -1
```

r[util.syssteminsert.fail]
A call that raises `SYNTAX 40.924` has moved the items above the one that has
no value, each up by one place, starting from the last, so that the tail one
past the count holds the last item. When the last item is the one that has no
value, nothing has moved. The call has not stored `value` and has not changed
the count of the stem. The last item of the condition's
[`ADDITIONAL`](r:conv.error.additional) is the number of the item that has no
value.

```rexx
s.0 = 4; s.1 = 'a'; s.3 = 'c'; s.4 = 'd'
signal on syntax name e
call SysStemInsert 's.', 1, 'v'
e: say condition('o')~code s.0 s.1 symbol('s.2') s.3 s.4 s.5 condition('a')~lastitem
s.0 = 2; s.1 = 'a'; drop s.2 s.3
signal on syntax name f
call SysStemInsert 's.', 1, 'v'
f: say condition('o')~code s.0 s.1 symbol('s.2') symbol('s.3') condition('a')~lastitem
```

```output
40.924 4 a LIT c c d 2
40.924 2 a LIT LIT 2
```

## The checks

r[util.syssteminsert.order]
The call can fail these checks: the name of the stem raises `SYNTAX 88.901`
when it is missing and `SYNTAX 40.919` when it is not a name; `position` raises
`SYNTAX 88.901` when it is missing and `SYNTAX 88.905` when it is not a whole
number of at least `1`; a missing `value` raises `SYNTAX 88.901`; the tail `0`
of the stem raises `SYNTAX 40.922`; `position` raises `SYNTAX 40.923` when it
is past the count; and an item that has to move and has no value raises `SYNTAX
40.924`, with the count left as it was. When several of them fail, the call
raises the error of one of them, as [the precedence
rule](r:conv.error.precedence) says.

```rexx
call try "SysStemInsert(, 1, 'v')", ""
call try "SysStemInsert('s-.', 1, 'v')", ""
call try "SysStemInsert('s.', 'x', 'v')", ""
call try "SysStemInsert('s.', 1)", ""
call try "SysStemInsert('s.', 1, 'v')", "drop s.0"
call try "SysStemInsert('s.', 9, 'v')", ""
call try "SysStemInsert('s.', 1, 'v')", "drop s.2"
call try "SysStemInsert('s.', 5, 'v')", "drop s.2"
call try "SysStemInsert('s.', 3, 'v')", "drop s.4"
call try "SysStemInsert('s.', 4, 'v')", "drop s.3"
exit
try:
  parse arg ex, setup
  s.0 = 4; s.1 = 'a'; s.2 = 'b'; s.3 = 'c'; s.4 = 'd'
  interpret setup
  signal on syntax name e
  interpret 'r = ' ex
  say r s.0
  return
e: say condition('o')~code s.0
  return
```

```output
88.901 4
40.919 4
88.905 4
88.901 4
40.922 S.0
40.923 4
40.924 4
0 5
40.924 4
0 5
```
