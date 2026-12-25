---
element: ERRORTEXT
kind: builtin
syntax: "ERRORTEXT(n [, values])"
ansi: "9.5.5"
rexxref: "Functions > Built-in Functions > ERRORTEXT"
---

# ERRORTEXT

ERRORTEXT answers the message that goes with an error number or an error code:
the text that names the kind of error, or the one that says what went wrong,
without the number, the program or the line. For an error code it can also put
values in the places of the message, as a raised error does. What
the text says is not part of the book (see [the rule on error
messages](r:conv.error.name)), so the examples of this page look at whether a
message exists and at which numbers share one, never at its words.

## Arguments

r[bif.errortext.args]
ERRORTEXT takes one or two arguments, `n` and `values`. The argument count is
checked by the [builtin call rules](r:bif.index.call.count): one argument is
required, so a call with none raises `SYNTAX 40.3`, and a call with three raises
`SYNTAX 40.4`. `values` may be omitted, as in `ERRORTEXT(40.1, )`, and then
the call is one of `n` alone. ERRORTEXT does not run as a [String
method](r:class.string.builtins): sending the message `ERRORTEXT` to a string
raises `SYNTAX 97.1`.

```rexx
signal on syntax name a
say errortext()
a: say condition('o')~code
signal on syntax name b
say errortext(26, 'S', 1)
b: say condition('o')~code
signal on syntax name c
say errortext(, )
c: say condition('o')~code
signal on syntax name d
say 16~errortext
d: say condition('o')~code
```

```output
40.3
40.4
40.3
97.1
```

r[bif.errortext.n]
`n` is an error number or an error code. A whole number that passes the
[whole-number rules](r:conv.whole.form) is an error number, so a number such as
`26.0`, `2.6e1`, `' 26 '` or `026` is 26, and `40.0` is the error number 40.
Its value must be in the range 0 to 99: a whole number outside it raises
`SYNTAX 40.903`, and `-0` is 0. Any other string that holds a period is an
error code, as [`RAISE SYNTAX`](r:instr.raise.syntax) and the `CODE` entry of a
condition object write one: the part before the first period is the error
number and the part after it the subcode, each read as a whole number by the
same rules, so blanks around a part, leading zeros and an exponent are allowed.
The error number must be in the range 0 to 99 and the subcode in the range 0
to 999; anything else raises `SYNTAX 40.926`. The subcode is read as written,
not as the fraction of a number: `40.1` and `40.001` are both subcode 1, and
`40.10` is subcode 10. A computed number can lose or keep trailing zeros, so an
error code is passed as the string it is written as. A string with no period
that is not a whole number, the null string included, raises `SYNTAX 40.12`, as
does a whole number whose magnitude is [too large](r:conv.whole.digits). The
caller's NUMERIC DIGITS plays no part.

```rexx
numeric digits 1
say (errortext(26) \== '') (errortext(26.0) == errortext(26)) (errortext(' 26 ') == errortext(26)),
    (errortext('026') == errortext(26)) (errortext(2.6e1) == errortext(26)) (errortext(99) \== '')
say '['errortext('-0')']' (errortext('40.0') == errortext(40))
say (errortext('40.1') == errortext('40.001')) (errortext('40.1') == errortext(' 40 . 1 ')),
    (errortext('40.1') \== errortext('40.10')) (errortext('4.01e1') == errortext('4.010'))
do n over .array~of(100, -1, '', '1e2', 1e30, '15e-1', '40.1000', '100.5', '.5',,
    '40.-1', 'x.y', '40.1.1')
  call try n
end
exit
try:
  signal on syntax name bad
  say errortext(arg(1))
  return
bad: say '['arg(1)']' condition('o')~code
  return
```

```output
1 1 1 1 1 1
[] 1
1 1 1 1
[100] 40.903
[-1] 40.903
[] 40.12
[1e2] 40.903
[1E30] 40.12
[15e-1] 40.12
[40.1000] 40.926
[100.5] 40.926
[.5] 40.926
[40.-1] 40.926
[x.y] 40.926
[40.1.1] 40.926
```

## The result

r[bif.errortext.result]
For an error number `n` that has a message, ERRORTEXT returns the text of the
message, which is not the null string, with no error number and no subcode.
Its wording is unspecified. Error numbers are the major numbers of the
`SYNTAX` conditions: `ERRORTEXT(40)` is the text that every error `40.n` shares.
For an error code that has a message, ERRORTEXT returns the message of that
subcode, which is not the null string. The places where a raised error puts its
values are shown in it as `&1`, `&2` and so on, as they stand in the message,
not necessarily in order; a subcode whose message has no values has none. For
an error code that has no message, it returns the null string. The numbers 3
to 11, 13 to 31, 33 to 49, 88 to 93 and 97 to 99 have a message, and the first
example lists them all.

```rexx
do i = 0 to 99
  if errortext(i) \== '' then say i
end
```

```output
3
4
5
6
7
8
9
10
11
13
14
15
16
17
18
19
20
21
22
23
24
25
26
27
28
29
30
31
33
34
35
36
37
38
39
40
41
42
43
44
45
46
47
48
49
88
89
90
91
92
93
97
98
99
```

```rexx
t = errortext('40.1')
say (t \== '') (pos('&1', t) > 0) (pos('&', errortext('10.1')) = 0),
    '['errortext('40.10')']' '['errortext('1.5')']'
```

```output
1 1 1 [] []
```

r[bif.errortext.undefined]
For an error number in the range 0 to 99 that has no message, ERRORTEXT
returns the null string: 0 to 2, 12, 32, 50 to 87, and 94 to 96.

```rexx
none = ''
do i = 0 to 99
  if errortext(i) == '' then none = none i
end
say strip(none)
say length(errortext(0)) length(errortext(77)) length(errortext(95))
```

```output
0 1 2 12 32 50 51 52 53 54 55 56 57 58 59 60 61 62 63 64 65 66 67 68 69 70 71 72 73 74 75 76 77 78 79 80 81 82 83 84 85 86 87 94 95 96
0 0 0
```

r[bif.errortext.condition]
The text of a number is the text that a [`SYNTAX`](r:cond.syntax.code)
condition of that major number carries as its `ERRORTEXT` entry, so
`ERRORTEXT(n)` for the number `rc` of a trapped syntax error is the same
string as the condition's own.

```rexx
signal on syntax name h
x = 1 + 'a'
h:
c = condition('o')
say c~rc (errortext(c~rc) \== '') (errortext(c~rc) == c~errortext)
```

```output
41 1 1
```

## The values

r[bif.errortext.values]
`values` fills the places of the message of an error code, as the interpreter
fills them when it raises the error. It is a string, which stands for an array
of that one item, or a single-dimensional array, an instance of a subclass of
`Array` included. A number is a string. Anything else raises `SYNTAX 40.912`:
`.nil`, a `List`, a `Queue`, a `CircularQueue`, a `Directory`, a `Stem`, a
`MutableBuffer`, any other object, and an array of more than one dimension.
None of `REQUEST`, `MAKEARRAY` and `STRING` is sent to `values`, so what it
answers to them does not matter. `values` is checked whether or not the code
has a message, and `n` is checked as the rules above say.

```rexx
refused = .array~of(.nil, .list~new, .queue~new, .directory~new, .stem~new, -
  .mutablebuffer~new('x'), .zq~new, .array~new(2, 2))
do v over refused
  call try '40.912', v
end
call try 40, .nil
call try '60.1', .nil
exit
try:
  signal on syntax name bad
  say errortext(arg(1), arg(2)) \== ''
  return
bad: say condition('o')~code
  return
::class zq
::method string
  say 'STRING sent'
  return 'zq'
::method makearray
  say 'MAKEARRAY sent'
  return .array~of(1)
```

```output
40.912
40.912
40.912
40.912
40.912
40.912
40.912
40.912
40.912
40.912
```

r[bif.errortext.values.fill]
The array has a size, which counts positions with no item: an array that had an
item removed, or one made with room for more than it holds, is as large as it
was. Let that size be `k`. The first `k` places of the message, counted from its
start in the order they stand there, which is not necessarily the order of their
numbers, are filled. The place `&i` is replaced by the item at index `i`, or by
the null string where the array has no item at `i` when that place is reached,
which includes an index past the array's size at that moment. Every place after
those `k` stays as written, `&i`. A string has
size 1. What was put in a place is not read for places again, so an item `&2`
appears as it is. An error code with no message answers the null string whatever
`values` holds, and a message with no places, such as that of an error number,
comes back unchanged. The size is read once, when ERRORTEXT is called, and
decides only how many places are filled. An item is read from the array when
its place is reached, after the items of the places before it have been put in,
so a rendering of an earlier item that changes the array changes what a later
place reads, even one whose index is past `k`. The example uses the message of
`40.912`, which has three places, and leaves its wording alone: it looks for
the values and counts the places that are left.

```rexx
t = errortext('40.912', .array~of('AAA', 'BBB', 'CCC', 'DDD'))
say (pos('AAA', t) > 0) (pos('BBB', t) > 0) (pos('CCC', t) > 0) (pos('DDD', t) > 0),
    countstr('&', t)
say countstr('&', errortext('40.912', 'AAA')),
    countstr('&', errortext('40.912', .array~of('AAA', 'BBB')))
sparse = .array~new
sparse[2] = 'BBB'
say countstr('&', errortext('40.912', sparse)) (pos('BBB', errortext('40.912', sparse)) > 0)
removed = .array~of('AAA', 'BBB', 'CCC')
removed~remove(3)
say countstr('&', errortext('40.912', removed)) (pos('CCC', errortext('40.912', removed)) > 0)
say (errortext('40.912', .array~new) == errortext('40.912')),
    (errortext('40.912', '') == errortext('40.912', .array~of('')))
say (errortext(40, 'AAA') == errortext(40)) '['errortext('60.1', 'AAA')']'
say countstr('&', errortext('40.912', .array~of('&1', '&2', '&3')))
```

```output
1 1 1 0 0
2 1
1 1
0 0
1 1
1 []
3
```

r[bif.errortext.values.item]
An item is put in as its string value when it is a string or a number, as its
contents when it is a `MutableBuffer`, and as its default value, put in by
these same rules, when it is a `Stem`; a `Stem` that has no default value is put
in as its name. Any other item is put in as the name that an error message
gives an object, which is its `OBJECTNAME` ([the name
rule](r:class.object.objectname)): `an Array` or `The NIL object`, unless its
class has an `OBJECTNAME` or a `DEFAULTNAME` of its own; where the method
that names it raises a condition, the item is put in as its default name ([the
raising name rule](r:conv.string.answer.raised)). No `STRING` method is sent to it. An item
is rendered only when it fills a place: one past the first `k` places, one whose
index no filled place names, and every item for a code with no places or no
message is sent nothing.

```rexx
t = errortext('40.912', .array~of(.zq~new, .nil, .mutablebuffer~new('MMM')))
say (pos('a ZQ', t) > 0) (pos('The NIL object', t) > 0) (pos('MMM', t) > 0)
t = errortext('40.912', .array~of(.array~of(1), 3.10, '4.50'))
say (pos('an Array', t) > 0) (pos('3.10', t) > 0) (pos('4.50', t) > 0)
s. = 'SSS'
d. = .array~of(1)
drop v.
t = errortext('40.912', .array~of(s., d., v.))
say (pos('SSS', t) > 0) (pos('an Array', t) > 0) (pos('V.', t) > 0) (pos('a Stem', t) > 0)
::class zq
::method string
  say 'STRING sent'
  return 'zq'
::method makearray
  say 'MAKEARRAY sent'
  return .array~of(1)
```

```output
1 1 1
1 1 1
1 1 1 0
```

```rexx
call show '40.912', 5
call show 40, 2
call show '60.1', 1
a = .array~of(.zq~new('A'), .zq~new('B'), .zq~new('C'))
.local~values = a
t = errortext('40.912', a)
say (pos('obj A', t) > 0) (pos('obj B', t) > 0) (pos('obj C', t) > 0) a~size
exit
show: procedure
  use arg code, k
  a = .array~new
  do i = 1 to k
    a[i] = .zq~new(i)
  end
  .local~values = .nil
  t = errortext(code, a)
  say code 'done'
  return
::class zq
::method init
  expose n
  use arg n
::method objectname
  expose n
  say 'OBJECTNAME' n
  if n == 'A' then .values~empty
  return 'obj' n
```

```output
OBJECTNAME 1
OBJECTNAME 2
OBJECTNAME 3
40.912 done
40 done
60.1 done
OBJECTNAME A
1 0 0 3
```

r[bif.errortext.values.condition]
For the condition object `c` of a trapped `SYNTAX` error, `ERRORTEXT(c~code,
c~additional)` is the `MESSAGE` entry of `c`.

```rexx
signal on syntax name e
x = substr('abc', 0)
e: c = condition('o')
say c~code (errortext(c~code, c~additional) == c~message)
```

```output
40.14 1
```

> **Note.** The ANSI draft (9.5.5) gives ERRORTEXT a second argument, `S`,
> that selects the standard English text. ooRexx's second argument is the one
> of values above, and correxxt takes that one: `S` is a string, so it stands
> for one value. The texts are correxxt's own and are not specified.

