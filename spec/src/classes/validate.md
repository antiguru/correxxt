---
element: "Validate"
kind: class
rexxref: "Builtin Classes > Utility Classes > Validate Class; Builtin Classes > Utility Classes > Validate Class > classType (Class Method); Builtin Classes > Utility Classes > Validate Class > length (Class Method); Builtin Classes > Utility Classes > Validate Class > logical (Class Method); Builtin Classes > Utility Classes > Validate Class > nonNegativeNumber (Class Method); Builtin Classes > Utility Classes > Validate Class > nonNegativeWholeNumber (Class Method); Builtin Classes > Utility Classes > Validate Class > number (Class Method); Builtin Classes > Utility Classes > Validate Class > numberRange (Class Method); Builtin Classes > Utility Classes > Validate Class > position (Class Method); Builtin Classes > Utility Classes > Validate Class > positiveNumber (Class Method); Builtin Classes > Utility Classes > Validate Class > positiveWholeNumber (Class Method); Builtin Classes > Utility Classes > Validate Class > requestClassType (Class Method); Builtin Classes > Utility Classes > Validate Class > wholeNumber (Class Method); Builtin Classes > Utility Classes > Validate Class > wholeNumberRange (Class Method)"
deviations: [109, 183, 239]
---

# Validate

`Validate` is a set of class methods that check the arguments of a method
written in Rexx: that an argument is a number, a whole number in a range, a
position, a logical value or an instance of a class. A check that fails raises
the `SYNTAX` condition that the interpreter itself raises for such a
mistake, naming the argument, so that a method of the program refuses a bad
argument the way the methods of the library do. A check that passes answers
no value, except `requestClassType`, which answers the converted object.

[Deviation 109](r:class.index.deviation.109) applies to every argument below
that is read as a string or as a number.

## The class

r[class.validate.creation]
`Validate` is a class whose only superclass is `Object`, and it inherits no
mixin class ([the hierarchy rule](r:class.index.hierarchy)). Its instance side
defines no method, and its class side answers `classType`, `length`,
`logical`, `nonNegativeNumber`, `nonNegativeWholeNumber`, `number`,
`numberRange`, `position`, `positiveNumber`, `positiveWholeNumber`,
`requestClassType`, `wholeNumber` and `wholeNumberRange`. `new` makes an
object, which answers none of them: the methods are sent to the class.

```rexx
v = .validate
say v~superclasses~items v~superclass~id v~class~id
list = 'classType length logical nonNegativeNumber nonNegativeWholeNumber',
  'number numberRange position positiveNumber positiveWholeNumber',
  'requestClassType wholeNumber wholeNumberRange nosuchcheck'
do n over list~makearray(' ')
  say n~upper v~hasMethod(n)
end
s = v~methods(.nil)
say s~available
o = v~new
say o~class~id
signal on syntax name bad
o~number('x', 5)
bad: say condition('o')~code
```

```output
1 Object Class
CLASSTYPE 1
LENGTH 1
LOGICAL 1
NONNEGATIVENUMBER 1
NONNEGATIVEWHOLENUMBER 1
NUMBER 1
NUMBERRANGE 1
POSITION 1
POSITIVENUMBER 1
POSITIVEWHOLENUMBER 1
REQUESTCLASSTYPE 1
WHOLENUMBER 1
WHOLENUMBERRANGE 1
NOSUCHCHECK 0
0
Validate
97.1
```

## Arguments

r[class.validate.arguments]
Every check takes the name of the argument as its first argument, the value as
its second, and then its own further arguments. The name is only used in the
error: it may be any string, a name or a text. In the error of a failed check
it is the first item of the condition's `ADDITIONAL` array, so that a program
can tell which argument failed; each rule below says which other items are
stated. The errors of the argument count and of `digits` below have no name
among their items. The counts are fixed: two arguments for `number` and
`logical`, two and an optional `digits` for the other number checks, three for
`classType` and `requestClassType`, and four and an optional `digits` for the
range checks. A call with fewer raises `SYNTAX 93.901`, one with more `93.902`,
and one that leaves out a required argument before the last one given `93.903`;
omitted arguments at the end count as not given. The `ADDITIONAL` items of
these three errors are [unspecified](r:conv.error.additional). A call with more
than one fault, among the argument count, `digits` and the value, raises the
error of one of them, as [the precedence rule](r:conv.error.precedence) says.
The number checks read their values and bounds as strings. `logical` reads its
value as a string too. Both follow [the conversion rule](r:conv.string.object).
A check that fails raises the `SYNTAX` error of its method, which the rules
below give. The second example asks every check, with no argument, for one
fewer than it needs, for the first one left out and for one more than it takes.

```rexx
call t 'number', 'N', 'x'
call t 'number', 'my arg', 'x'
call t 'number', 'N'
call t 'number', 'N', 5, 6
call t 'number', , 5
call t 'positiveNumber', 'N', , 9
call t 'numberRange', 'N', 5, , 9
call t 'classType', 'N', , .string
call t 'numberRange', 'N', 5, 1
call t 'numberRange', 'N', 5, 1, 9, 9, 9
call t 'wholeNumber', 'N', 5, 0
call t 'wholeNumber', 'N', 'x', 5, 6
call t 'classType', 'N', 1
call u 'number("N", )'
call u 'numberRange("N", 5, 1, )'
exit
t: procedure
  use arg m
  signal on syntax name bad
  args = arg(2, 'A')
  .validate~sendWith(m, args~section(1, args~size))
  say m 'ok'
  return
bad: c = condition('o')
  if c~code~left(2) == 93 then say m c~code
  else say m c~code c~additional~items c~additional[1]
  return
u: procedure
  m = arg(1)
  signal on syntax name bad2
  interpret '.validate~'m
  say m 'ok'
  return
bad2: c = condition('o')
  say m c~code
  return
```

```output
number 88.902 2 N
number 88.902 2 my arg
number 93.901
number 93.902
number 93.903
positiveNumber 93.903
numberRange 93.903
classType 93.903
numberRange 93.901
numberRange 93.902
wholeNumber 26.5 1 0
wholeNumber 93.902
classType 93.901
number("N", ) 93.901
numberRange("N", 5, 1, ) 93.901
```

```rexx
/* per check: no argument; one fewer than it needs; the first left out; one more
   than it takes (code) */
specs = .array~of('number 2 2', 'logical 2 2', 'positiveNumber 2 3',,
  'nonNegativeNumber 2 3', 'wholeNumber 2 3', 'positiveWholeNumber 2 3',,
  'nonNegativeWholeNumber 2 3', 'position 2 3', 'length 2 3', 'classType 3 3',,
  'requestClassType 3 3', 'numberRange 4 5', 'wholeNumberRange 4 5')
do spec over specs
  parse var spec m low high
  say left(m, 22) try(m, '') try(m, items(low - 1)) try(m, ','items(low - 1)) ,
    try(m, items(high + 1))
end
exit
items: procedure
  n = arg(1)
  list = "'N'"
  do n - 1
    list = list',1'
  end
  return list
try: procedure
  signal on syntax name bad
  interpret '.validate~'arg(1)'('arg(2)')'
  return 'ok'
bad: c = condition('o')
  return c~code
```

```output
number                 93.901 93.901 93.903 93.902
logical                93.901 93.901 93.903 93.902
positiveNumber         93.901 93.901 93.903 93.902
nonNegativeNumber      93.901 93.901 93.903 93.902
wholeNumber            93.901 93.901 93.903 93.902
positiveWholeNumber    93.901 93.901 93.903 93.902
nonNegativeWholeNumber 93.901 93.901 93.903 93.902
position               93.901 93.901 93.903 93.902
length                 93.901 93.901 93.903 93.902
classType              93.901 93.901 93.903 93.902
requestClassType       93.901 93.901 93.903 93.902
numberRange            93.901 93.901 93.903 93.902
wholeNumberRange       93.901 93.901 93.903 93.902
```

r[class.validate.digits]
The checks that take `digits` compare and round under that many digits and not
under the NUMERIC DIGITS of the running code. `digits` is a whole number of at
least 1 and at most 999999999 and defaults to `9`, except for `length` and
`position`, whose default is [the number of digits that whole numbers have
internally](r:class.rexxinfo.limits). Any other value, a string that is no
number included, raises `SYNTAX 26.5`, and whether the value is then read is
unspecified, as [the precedence rule](r:conv.error.precedence) says; its
`ADDITIONAL` array has one item, the value of `digits`, the string that is
refused. The last example of this rule asks every check that takes `digits` for
the cases that are refused, for the two limits that are not, and for a value
that is no number under a refused `digits`.

```rexx
numeric digits 20
call t 'wholeNumber', '1234567890'
call t 'wholeNumber', '1234567890', 9
call t 'wholeNumber', '1234567890', 10
call t 'wholeNumber', '12345678901234567890123', 25
call t 'wholeNumber', '1e12', 12
call t 'wholeNumber', '1e12', 13
call t 'wholeNumber', '5', 0
call t 'wholeNumber', '5', -1
call t 'wholeNumber', '5', 'x'
call t 'wholeNumber', '5', ''
call t 'wholeNumber', '5', 1.5
call t 'wholeNumber', '5', 999999999
call t 'wholeNumber', '5', 1000000000
call t 'wholeNumber', 'abc', 0
n = .rexxinfo~internalDigits
say chk('position', copies(9, n)) chk('position', copies(9, n + 1)),
    chk('position', copies(9, n + 1), n + 1)
exit
t: procedure
  use arg m, v, d
  signal on syntax name bad
  if arg(3, 'E') then .validate~send(m, 'N', v, d)
  else .validate~send(m, 'N', v)
  say m v '['arg(3)'] => ok'
  return
bad: say m v '['arg(3)'] =>' condition('o')~code
  return
chk: procedure
  use arg m, v, d
  signal on syntax name bad2
  if arg(3, 'E') then .validate~send(m, 'N', v, d)
  else .validate~send(m, 'N', v)
  return 'ok'
bad2: return condition('o')~code
```

```output
wholeNumber 1234567890 [] => 88.903
wholeNumber 1234567890 [9] => 88.903
wholeNumber 1234567890 [10] => ok
wholeNumber 12345678901234567890123 [25] => ok
wholeNumber 1e12 [12] => 88.903
wholeNumber 1e12 [13] => ok
wholeNumber 5 [0] => 26.5
wholeNumber 5 [-1] => 26.5
wholeNumber 5 [x] => 26.5
wholeNumber 5 [] => 26.5
wholeNumber 5 [1.5] => 26.5
wholeNumber 5 [999999999] => ok
wholeNumber 5 [1000000000] => 26.5
wholeNumber abc [0] => 26.5
ok 88.912 ok
```

```rexx
call t 0
call t 'y'
exit
t: procedure
  signal on syntax name bad
  .validate~wholeNumber('N', 5, arg(1))
  return
bad: c = condition('o')
  say c~code c~additional~items c~additional[1]
  return
```

```output
26.5 1 0
26.5 1 y
```

```rexx
/* digits 0, 1000000000, 'x', .nil, 1.5; then 999999999 and 1, which are accepted;
   last, a value that is no number together with digits 0 */
names = 'positiveNumber nonNegativeNumber wholeNumber positiveWholeNumber',
  'nonNegativeWholeNumber position length numberRange wholeNumberRange'
do m over names~makeArray(' ')
  if m~pos('Range') > 0 then bounds = ', 1, 9'
  else bounds = ''
  line = left(m, 22)
  do digits over '0', '1000000000', "'x'", '.nil', '1.5', '999999999', '1'
    line = line try(m, "'N', 5"bounds', 'digits)
  end
  say line try(m, "'N', 'x'"bounds', 0')
end
exit
try: procedure
  signal on syntax name bad
  interpret '.validate~'arg(1)'('arg(2)')'
  return 'ok'
bad: c = condition('o')
  return c~code
```

```output
positiveNumber         26.5 26.5 26.5 26.5 26.5 ok ok 26.5
nonNegativeNumber      26.5 26.5 26.5 26.5 26.5 ok ok 26.5
wholeNumber            26.5 26.5 26.5 26.5 26.5 ok ok 26.5
positiveWholeNumber    26.5 26.5 26.5 26.5 26.5 ok ok 26.5
nonNegativeWholeNumber 26.5 26.5 26.5 26.5 26.5 ok ok 26.5
position               26.5 26.5 26.5 26.5 26.5 ok ok 26.5
length                 26.5 26.5 26.5 26.5 26.5 ok ok 26.5
numberRange            26.5 26.5 26.5 26.5 26.5 ok ok 26.5
wholeNumberRange       26.5 26.5 26.5 26.5 26.5 ok ok 26.5
```

## Numbers

r[class.validate.number]
`number` accepts a string that is a number as [DATATYPE with the option
`N`](r:bif.datatype.number) says, and raises `SYNTAX 88.902` for any other
value, an object whose string value, read as [the conversion
rule](r:conv.string.object) says, is not a number included. `positiveNumber`
also needs the value to be greater than zero (`SYNTAX 88.926`) and
`nonNegativeNumber` to be zero or greater (`SYNTAX 88.925`); a value that is no
number raises the error of the method asked, so `88.926` or `88.925`. Both take
`digits`, and negative zero and `0.00` count as zero. The `ADDITIONAL` array of
every error has two items, the name and then the value, which tell a program
which argument failed and what it held.

```rexx
vals = '5 -5 0 -0 0.00 5.5 1e3 1e-3 +7 abc 1E 2e+'
meths = 'number positiveNumber nonNegativeNumber'
do v over vals~makearray(' ')
  s = v~left(5)
  do m over meths~makearray(' ')
    s = s t(m, v)~left(7)
  end
  say s~strip('T')
end
say t('number', ' + 2 ') t('number', '2 E1') t('number', ''),
    t('number', .object~new)
signal on syntax name done
.validate~positiveNumber('my argument', '-3')
done: say condition('o')~code condition('o')~additional~makeString('l', ' ; ')
exit
t: procedure
  use arg m, v
  signal on syntax name bad
  .validate~send(m, 'N', v)
  return 'ok'
bad: return condition('o')~code
```

```output
5     ok      ok      ok
-5    ok      88.926  88.925
0     ok      88.926  ok
-0    ok      88.926  ok
0.00  ok      88.926  ok
5.5   ok      ok      ok
1e3   ok      ok      ok
1e-3  ok      ok      ok
+7    ok      ok      ok
abc   88.902  88.926  88.925
1E    88.902  88.926  88.925
2e+   88.902  88.926  88.925
ok 88.902 88.902 88.902
88.926 my argument ; -3
```

r[class.validate.wholenumber]
`wholeNumber` accepts a number whose value, under `digits`, is a whole number
and raises `SYNTAX 88.903` for any other value: one with a fraction, one with
more integer digits than `digits` allows, and a string that is no number.
`positiveWholeNumber` also needs the value to be greater than zero (`88.905`),
`nonNegativeWholeNumber` to be zero or greater (`88.904`), `position` to be
greater than zero (`88.912`) and `length` to be zero or greater (`88.911`).
All take `digits`, whose default [differs for `position` and
`length`](r:class.validate.digits). A value with a trailing period or zeros
after the point, such as `5.` or `5.00`, and a value written with an exponent
that makes it whole, such as `1e3`, count as whole; negative zero counts as
zero. The `ADDITIONAL` array of every error has two items, the name and then the
value, which tell a program which argument failed and what it held.

```rexx
vals = '5 -5 0 -0 5. 5.00 5.5 1e3 1e-3 +7 abc 1234567890 1.0e9'~makearray(' ')
vals~append('')
meths = 'wholeNumber positiveWholeNumber nonNegativeWholeNumber position',
  'length'
do v over vals
  s = ('['v']')~left(14)
  do m over meths~makearray(' ')
    s = s t(m, v)~left(7)
  end
  say s~strip('T')
end
exit
t: procedure
  use arg m, v
  signal on syntax name bad
  .validate~send(m, 'N', v)
  return 'ok'
bad: return condition('o')~code
```

```output
[5]            ok      ok      ok      ok      ok
[-5]           ok      88.905  88.904  88.912  88.911
[0]            ok      88.905  ok      88.912  ok
[-0]           ok      88.905  ok      88.912  ok
[5.]           ok      ok      ok      ok      ok
[5.00]         ok      ok      ok      ok      ok
[5.5]          88.903  88.905  88.904  88.912  88.911
[1e3]          ok      ok      ok      ok      ok
[1e-3]         88.903  88.905  88.904  88.912  88.911
[+7]           ok      ok      ok      ok      ok
[abc]          88.903  88.905  88.904  88.912  88.911
[1234567890]   88.903  88.905  88.904  ok      ok
[1.0e9]        88.903  88.905  88.904  ok      ok
[]             88.903  88.905  88.904  88.912  88.911
```

r[class.validate.range]
`numberRange(name, number, min, max, digits)` accepts a number from `min` up to
and including `max`, compared under `digits`, and raises `SYNTAX 88.907` for one
that is no number and for a value that compares below `min` or above `max` as
the `<` and `>` operators compare them. A `min` above `max` so refuses every
value, and needs no check of its own. A bound is read as [the conversion
rule](r:conv.string.object) says and need not be a number: a bound that is not a
number takes part in the comparison as a string, so that `5` is below `x` and
above `4x`, and a bound that is `.nil` raises `88.907`. `wholeNumberRange` has
the same arguments and also needs the value to be a whole number as
`wholeNumber` does; its bounds may have a fraction. The `ADDITIONAL` array of
the error states the first item, the name, and the last item, the value, which
tell a program which argument failed and what it held; the other items are
[unspecified](r:conv.error.additional).

```rexx
call t 'numberRange', 5, 1, 10
call t 'numberRange', 1, 1, 10
call t 'numberRange', 10, 1, 10
call t 'numberRange', 0, 1, 10
call t 'numberRange', 11, 1, 10
call t 'numberRange', 5.5, 1, 10
call t 'numberRange', 'x', 1, 10
call t 'numberRange', 5, 10, 1
call t 'numberRange', 5, 5, 5
call t 'wholeNumberRange', 5, 1, 10
call t 'wholeNumberRange', 5.5, 1, 10
call t 'wholeNumberRange', 11, 1, 10
call t 'wholeNumberRange', 'x', 1, 10
call t 'wholeNumberRange', 5, 10, 1
call t 'numberRange', 1234567891, 1234567890, 1234567890, 9
call t 'numberRange', 1234567891, 1234567890, 1234567890, 12
call t 'numberRange', 5, 1, 'x'
call t 'numberRange', 5, 'x', 9
call t 'numberRange', 5, 1, '4x'
call t 'numberRange', 5, 1, .nil
call t 'wholeNumberRange', 5, 1.5, 9.5
exit
t: procedure
  use arg m, v, lo, hi, d
  signal on syntax name bad
  if arg(5, 'E') then .validate~send(m, 'N', v, lo, hi, d)
  else do
    d = '-'
    .validate~send(m, 'N', v, lo, hi)
  end
  say m v lo hi d '=> ok'
  return
bad: c = condition('o')
  if arg(5, 'E') then say m v lo hi d '=>' c~code
  else say m v lo hi '- =>' c~code c~additional[1] ';',
    c~additional[c~additional~items]
  return
```

```output
numberRange 5 1 10 - => ok
numberRange 1 1 10 - => ok
numberRange 10 1 10 - => ok
numberRange 0 1 10 - => 88.907 N ; 0
numberRange 11 1 10 - => 88.907 N ; 11
numberRange 5.5 1 10 - => ok
numberRange x 1 10 - => 88.907 N ; x
numberRange 5 10 1 - => 88.907 N ; 5
numberRange 5 5 5 - => ok
wholeNumberRange 5 1 10 - => ok
wholeNumberRange 5.5 1 10 - => 88.907 N ; 5.5
wholeNumberRange 11 1 10 - => 88.907 N ; 11
wholeNumberRange x 1 10 - => 88.907 N ; x
wholeNumberRange 5 10 1 - => 88.907 N ; 5
numberRange 1234567891 1234567890 1234567890 9 => ok
numberRange 1234567891 1234567890 1234567890 12 => 88.907
numberRange 5 1 x - => ok
numberRange 5 x 9 - => 88.907 N ; 5
numberRange 5 1 4x - => 88.907 N ; 5
numberRange 5 1 The NIL object - => 88.907 N ; 5
wholeNumberRange 5 1.5 9.5 - => ok
```

r[class.validate.sends]
The number checks convert the value to a string once, as [the conversion
rule](r:conv.string.object) says (apart from [the
deviation](r:class.validate.deviation.109)). They check that string as a
number, and as a whole number for the whole-number checks. Whether the value,
or what its `request` or its `string` answers, is a string is a property of its
class, and no message is sent to it for that: in the example the objects that
answer 1 to `isInstanceOf` are not asked.
`positiveNumber`, `positiveWholeNumber` and `position` then compare the string
with zero using `>`. `nonNegativeNumber`, `nonNegativeWholeNumber` and
`length` compare it with zero using `>=`. The range checks compare it with the
converted lower bound using `>=` and, if the result is true, with the converted
upper bound using `<=`. The check raises its own error code if a comparison
answers false. [Deviation 183](r:class.validate.deviation.183) describes these
comparisons and the difference from ooRexx.

```rexx
call t .withstr~new
call t .withms~new
call t .withreq~new
call t .withobj~new
call t .withbad~new
exit
t: procedure
  use arg o
  signal on syntax name bad
  .validate~number('N', o)
  say o~class~id 'ok'
  return
bad: say o~class~id condition('o')~code
  return
::class withstr
::method string
  say '  string'
  return '5'
::class withms
::method makestring
  say '  makestring'
  return '5'
::class withreq
::method request
  say '  request' arg(1)
  return '5'
::method isInstanceOf
  say '  isInstanceOf'
  return 1
::class withobj
::method request
  say '  request' arg(1)
  return .claims~new
::method string
  say '  string'
  return '5'
::class withbad
::method string
  say '  string'
  return .claims~new
::class claims
::method isInstanceOf
  say '  isInstanceOf'
  return 1
```

```output
  string
WITHSTR ok
  makestring
WITHMS ok
  request STRING
WITHREQ ok
  request STRING
  string
WITHOBJ ok
  string
WITHBAD 88.902
```

## Logical values and classes

r[class.validate.logical]
`logical` accepts the strings `0` and `1`, the objects `.true` and `.false`,
and an object that supplies exactly `0` or `1` through [string
conversion](r:conv.string.object), as [Deviation 183](r:class.validate.deviation.183)
says. Other values, including `2`, `1.0`, `01`, strings with blanks and the
null string, raise `SYNTAX 88.927`. The `ADDITIONAL` array has two items, the
name and then the original value.

```rexx
call show .array~of('0', '1', .true, .false, '2')
call show .array~of('1.0', '01', ' 1', 'yes', '', .nil)
exit
show:
  do v over arg(1)
    say '['v~string']' t(v)
  end
  return
t: procedure
  use arg v
  signal on syntax name bad
  .validate~logical('flag', v)
  return 'ok'
bad: return condition('o')~code
```

```output
[0] ok
[1] ok
[1] ok
[0] ok
[2] 88.927
[1.0] 88.927
[01] 88.927
[ 1] 88.927
[yes] 88.927
[] 88.927
[The NIL object] 88.927
```

r[class.validate.classtype]
`classType(name, object, class)` accepts an object that is an instance of
`class`, a subclass or a class it inherits from included, as `isA` says, and
raises `SYNTAX 88.914` otherwise, whose first `ADDITIONAL` item is the name,
which tells a program which argument failed. An argument `class` that is not a
class raises `88.914` too, naming the argument `class`; [the sends
rule](r:class.validate.classtype.sends) says where that error comes from. `requestClassType(name, object, class)` sends
the object the message `request` with the id of the class as its argument, and
answers the object that `request` answers when that is an instance of the class,
and raises `SYNTAX 93.978` for an answer that is not, `.nil` being an instance
of `Object` only; the first `ADDITIONAL` item of both errors is the name, which
tells a program which argument failed. The other items of both errors are
[unspecified](r:conv.error.additional).

```rexx
call c 'classType', 'abc', .string
call c 'classType', 'abc', .array
call c 'classType', .array~new, .collection
call c 'classType', .base~new, .mix
call c 'classType', .withmix~new, .mix
call c 'classType', .sub~new, .base
call c 'classType', .base~new, .sub
call c 'classType', .nil, .object
call c 'classType', 1, 'string'
call c 'requestClassType', 'abc', .string
call c 'requestClassType', .conv~new, .array
call c 'requestClassType', .conv~new, .string
call c 'requestClassType', .conv~new, .list
call c 'requestClassType', .conv~new, .object
call c 'requestClassType', 'abc', .array
call c 'requestClassType', .object~new, .string
exit
c: procedure
  use arg m, o, k
  signal on syntax name bad
  if m == 'classType' then do
    .validate~classType('N', o, k)
    say m k~string 'ok'
  end
  else do
    r = .validate~requestClassType('N', o, k)
    say m k~string 'answers' r~class~id
  end
  return
bad: cd = condition('o')
  say m k~string '=>' cd~code cd~additional[1]
  return
::class base
::class sub subclass base
::class mix mixinclass object
::class withmix inherit mix
::class conv
::method request
  use arg c
  .output~lineout('  request' c)
  if c == 'Array' then return .array~of('converted')
  if c == 'String' then return 'convstr'
  return .nil
```

```output
classType The String class ok
classType The Array class => 88.914 N
classType The Collection class ok
classType The MIX class => 88.914 N
classType The MIX class ok
classType The BASE class ok
classType The SUB class => 88.914 N
classType The Object class ok
classType string => 88.914 class
requestClassType The String class answers String
  request Array
requestClassType The Array class answers Array
  request String
requestClassType The String class answers String
  request List
requestClassType The List class => 93.978 N
  request Object
requestClassType The Object class answers Object
requestClassType The Array class answers Array
requestClassType The String class => 93.978 N
```

r[class.validate.classtype.sends]
`classType` sends the object `isA` with `class` and accepts it when the answer
is `1`. The answer is read as [a truth value](r:expr.logical.truth): one that
is not a string counts as the string it converts to, and one that is then
neither 0 nor 1 raises `SYNTAX 34.901` ([Deviation
239](r:class.validate.deviation.239)). So the `88.914` that a `class` that is not a class raises, naming the
argument `class`, is that of `isA` of `Object`, and an object whose own `isA`
answers `1` is accepted whatever `class` is. For any other answer it sends
`class` the message `id` for the error, so that a `class` that is not a class
raises the error of that message, `97.1` for a string and for `.nil`.
`requestClassType` sends `class` the message `id` first, then sends the object
`request` with that id, and last sends the answer `isA` with `class`, accepting
it when that answers `1`, and reads that answer as `classType` does.

```rexx
call c 'classType', .liar~new, .array
call c 'classType', .liar~new, .liar
call c 'classType', .liar~new, 'string'
call c 'requestClassType', .conv~new, .array
call c 'requestClassType', .conv~new, 'string'
call c 'requestClassType', .conv~new, .nil
call c 'classType', .nolie~new, 'string'
call c 'classType', 'x', 'string'
exit
c: procedure
  use arg m, o, k
  signal on syntax name bad
  .validate~send(m, 'N', o, k)
  say m 'ok'
  return
bad: say m '=>' condition('o')~code
  return
::class liar
::method isA
  say '  isA' arg(1)~string
  return 1
::class nolie
::method isA
  return 0
::class conv
::method request
  use arg c
  say '  request' c
  return .liar~new
```

```output
  isA The Array class
classType ok
  isA The LIAR class
classType ok
  isA string
classType ok
  request Array
  isA The Array class
requestClassType ok
requestClassType => 97.1
requestClassType => 97.1
classType => 97.1
classType => 88.914
```

```rexx
.local~answer = ' 1'
call c 'classType', .liar~new
call c 'requestClassType', .conv~new
exit
c: procedure
  use arg m, o
  signal on syntax name bad
  .validate~send(m, 'N', o, .array)
  say m 'ok'
  return
bad: say m '=>' condition('o')~code
  return
::class liar
::method isA
  return .local~answer
::class conv
::method request
  return .liar~new
```

```output
classType => 34.901
requestClassType => 34.901
```

## Deviations

r[class.validate.deviation.109]
A value, a `digits` or a bound that is an instance of a subclass of `String`
is read by its own characters, and `REQUEST` and `MAKESTRING` are not sent to
it ([Deviation 109](r:class.string.deviation.109)). ooRexx sends such an
instance `request` with `STRING` or `MAKESTRING`, so an override of either can
change what is checked. In the example both methods answer `7`, which every
check accepts, and the characters of the last value are no number.

```rexx
signal on syntax name bad
.validate~wholeNumber('N', .num~new('5'))
say 'accepted'
.validate~numberRange('N', .num~new('5'), 1, 10)
say 'in range'
.validate~number('N', .num~new('abc'))
say 'not reached'
exit
bad: say condition('o')~code
::class num subclass string
::method makestring
  return '7'
::method request
  use arg c
  return '7'
```

```output
accepted
in range
88.902
```

r[class.validate.deviation.183]
The numeric and logical checks compare the converted text. ooRexx compares
the original object, so an object with only `makeString` can raise
`SYNTAX 97.1` in a numeric comparison and `SYNTAX 88.927` in the logical check.
The probe in this example supplies text and prints a line for each conversion
or comparison sent to it.

```rexx
methods = 'positiveNumber nonNegativeNumber positiveWholeNumber',
          'nonNegativeWholeNumber position length'
do name over methods~makeArray(' ')
  call check name, .probe~new(name, '5')
end
call check 'numberRange', .probe~new('value', '5.5'), .probe~new('min', '1'), .probe~new('max', '9')
call check 'wholeNumberRange', .probe~new('value', '11'), 1, 9
call check 'logical', .probe~new('flag', '1')
call check 'logical', .probe~new('flag', '01')
call check 'logical', .displayed~new
exit
check: procedure
  use arg name
  signal on syntax name refused
  if arg() == 2 then .validate~send(name, 'N', arg(2))
  else .validate~send(name, 'N', arg(2), arg(3), arg(4))
  say name 'ok'
  return
refused:
  say name condition('o')~code
  return
::class probe
::method init
  expose label text
  use strict arg label, text
::method makeString
  expose label text
  say 'convert' label
  return text
::method '=='
  say 'strict comparison'
  return 0
::method unknown
  say 'comparison' arg(1)
  return 0
::class displayed
::method string
  return '0'
```

```output
convert positiveNumber
positiveNumber ok
convert nonNegativeNumber
nonNegativeNumber ok
convert positiveWholeNumber
positiveWholeNumber ok
convert nonNegativeWholeNumber
nonNegativeWholeNumber ok
convert position
position ok
convert length
length ok
convert value
convert min
convert max
numberRange ok
convert value
wholeNumberRange 88.907
convert flag
logical ok
convert flag
logical 88.927
logical ok
```

r[class.validate.deviation.239]
The answer of the `isA` that `classType` and `requestClassType` send is read as
a truth value, as [the sends rule](r:class.validate.classtype.sends) says, so an
object that converts to `1` is accepted and `.nil` and a plain object raise
`SYNTAX 34.901`. ooRexx sends the answer the operator `\`, so it raises `SYNTAX
97.1` for each of the three.

```rexx
do v over .array~of(.yes~new, .nil, .object~new)
  .local~answer = v
  say try('classType') try('requestClassType')
end
exit
try: procedure
  use arg m
  signal on syntax name bad
  .validate~send(m, 'N', .liar~new, .array)
  return 'ok'
bad: return condition('o')~code
::class liar
::method isA
  return .local~answer
::method request
  return self
::class yes
::method makestring
  return 1
```

```output
ok ok
34.901 34.901
34.901 34.901
```
