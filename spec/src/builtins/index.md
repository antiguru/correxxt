---
element: "Built-in functions"
kind: chapter
ansi: "9.2.1"
rexxref: "Functions > Built-in Functions"
deviations: [4, 98, 99, 325]
---

# Built-in functions

This chapter has a page for each builtin function, and each page specifies the
function call. The rules here hold for every builtin call. The pages link to
these rules, and to the [conventions](../conventions.md), instead of restating
them. [The native call rule](r:bif.index.call.native) below is the rule of the
functions of the libraries, which are not builtins.

A page's syntax line names the arguments in order. A name in square
brackets is an optional argument; every other argument is required. The
number of names on the line is the most arguments the builtin takes, and
the number of required ones is the fewest.

r[bif.index.call.count]
The argument count of a call is the position of the last argument in it
that is not [omitted](r:conv.arg.omitted). Omitted places at the end of the
list therefore add nothing to the count, and a call with only omitted
places counts as a call with no arguments, a count of 0.

```rexx
say substr('abc', 2, , ) word('a b', 2, , , )
```

```output
bc b
```

r[bif.index.call.too-few]
A call whose argument count is less than the number of required arguments
raises `SYNTAX 40.3`.

```rexx
signal on syntax name a
say substr('abc')
a: say condition('o')~code
signal on syntax name b
say substr('abc', )
b: say condition('o')~code
signal on syntax name c
say word(, , )
c: say condition('o')~code
```

```output
40.3
40.3
40.3
```

r[bif.index.call.too-many]
A call whose argument count is greater than the number of arguments on the
syntax line raises `SYNTAX 40.4`, also when arguments before the last are
omitted places that are not required.

```rexx
signal on syntax name a
say word('a b', 1, 2)
a: say condition('o')~code
signal on syntax name b
say substr('abc', 1, , , 1)
b: say condition('o')~code
```

```output
40.4
40.4
```

r[bif.index.call.missing]
A required argument that is omitted, in a call whose argument count reaches
past it, raises `SYNTAX 40.5`.

```rexx
signal on syntax name a
say substr(, 1)
a: say condition('o')~code
signal on syntax name b
say wordpos('a', , 1)
b: say condition('o')~code
```

```output
40.5
40.5
```

r[bif.index.call.order.count-before-missing]
A call whose argument count is wrong and that also omits a [required
argument](r:bif.index.call.missing) raises the error of one of them, the
[too-few](r:bif.index.call.too-few) or [too-many](r:bif.index.call.too-many)
error or `SYNTAX 40.5`, as [the precedence rule](r:conv.error.precedence) says.

```rexx
signal on syntax name a
say word(, 1, 2)
a: say wordpos(condition('o')~code, '40.4 40.5') > 0
```

```output
1
```

r[bif.index.call.order.count-before-values]
A call whose argument count is wrong and that passes an argument that would
fail its own check raises the error of one of them, as [the precedence rule](r:conv.error.precedence) says.

```rexx
signal on syntax name a
say substr('abc', 1, 1, '*', 5)
a: say condition('o')~code
signal on syntax name b
say word('a b', 0, 2)
b: say wordpos(condition('o')~code, '40.4 40.14') > 0
```

```output
40.4
1
```

r[bif.index.call.order.missing-before-values]
A call whose argument count is right but that omits a [required
argument](r:bif.index.call.missing) and passes another that would fail its
own check, a [form check](r:conv.check.order) or a range check, raises the
error of one of them, `SYNTAX 40.5` or the other argument's, as [the precedence rule](r:conv.error.precedence) says.

```rexx
signal on syntax name a
say substr(, 'x')
a: say wordpos(condition('o')~code, '40.5 40.12') > 0
signal on syntax name b
say substr(, 1)
b: say condition('o')~code
```

```output
1
40.5
```

> **Note.** The ANSI draft (9.2.1) checks the arguments from left to right,
> raising 40.5 at an omitted required argument before it reaches the ones
> after it, and makes the range checks only once every argument is present.

r[bif.index.call.native]
A function of a library whose page links this rule does not follow the rules
above for the number of arguments, from [too few](r:bif.index.call.too-few) to [the order of
their errors](r:bif.index.call.order.missing-before-values); its errors for
them are of the 88.9xx family. A required argument that is omitted, whether the
call stops short of it or leaves its place empty, raises `SYNTAX 88.901`. An
argument past the last one on the syntax line raises `SYNTAX 88.922`, also when
the arguments before it are omitted places that are not required. As [for the
other builtins](r:bif.index.call.count), a trailing omitted place adds nothing
to the count. An argument that such a page calls a string and that is an object
other than a string is replaced by the string that `request` with the argument
`STRING` answers, as [for the other builtins](r:conv.string.object), but there
is no fallback to the `STRING` method: an object whose `request` answers no
string, such as one with no `MAKESTRING` method, raises `SYNTAX 88.909`,
whatever its `STRING` method answers. A call that has an argument past the last
one on the syntax line and an argument before it that is omitted or fails its
own check raises the error of one of them, as [the precedence
rule](r:conv.error.precedence) says.

> **Note.** The RexxUtil functions follow this rule too, as [their
> rule](r:util.index.args) says, and the example raises the errors with them.

```rexx
call try "SysFileExists()"
call try "SysFileExists(, )"
call try "SysTempFileName('envzq???', , 'x')"
call try "SysFileExists(.told~new)"
call try "SysFileExists('/', , ) SysFileExists(.mutablebuffer~new('/'))"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
::class told
::method string
  return 'a/b'
```

```output
88.901
88.901
88.922
88.909
1 1
```

r[bif.index.call.convert]
A builtin's conversion of every argument that its page calls a string and
that is an object other than a string is part of its checks. A call that has
no fault converts those arguments from left to right before it checks any
argument. When the call has a fault, which error it raises, and whether and to
how many arguments it sends `STRING`, are unspecified, as [the precedence
rule](r:conv.error.precedence) says.

```rexx
say substr('abcdef', .c~new('n'), .c~new('length'))
::class c
::method init
  expose tag
  use arg tag
::method string
  expose tag
  say 'STRING' tag
  return 2
```

```output
STRING n
STRING length
bc
```

## Words

r[bif.index.words.split]
The builtins that count words split a string into words the same way. A
word is a run of one or more characters, none of them
[whitespace](r:conv.string.whitespace), that has whitespace or an end of
the string on each side. The words of a string are numbered from 1, left to
right. Whitespace before the first word, between two words and after the
last belongs to no word, so the null string and a string of only whitespace
have no words. Every other character, line feed and `'00'x` among them, can
be part of a word.

```rexx
say words(' a'||'09'x||'b  c ') words('') words('  '||'09'x)
say word('one  two', 2) c2x(word('a'||'0a000c'x||'b c', 1))
```

```output
3 0 0
two 610A000C62
```

> **Note.** The ANSI draft (9.3.26 and the other word builtins) separates
> words by a set of blank characters that it leaves to the configuration: the
> blank and any others the configuration names. ooRexx fixes that set as the
> blank and the horizontal tab, and so does this book.

r[bif.index.words.number]
Where a word builtin's page calls an argument a word number, that argument
is a [position](r:conv.position.check) that counts words: the word number
`n` names word `n` of the string as [the word rule](r:bif.index.words.split)
numbers them. A word number greater than the number of words in the string
is not an error, for every value that passes its check; it names no word,
and the builtin's page says what the builtin answers then.

```rexx
say '['word('a b', 3)']' wordindex('a b', 3) wordlength('a b', 999999999999999999),
    wordpos('a', 'a b', 3)
signal on syntax name e
say wordindex('a b', 0)
e: say condition('o')~code
```

```output
[] 0 0 0
40.14
```

## Answers that are counts

r[bif.index.count.answer]
A builtin whose page links this rule answers a count: of characters, of words
or of occurrences, or a position, which counts characters or words up to the
one it names. Such a builtin writes it as a whole number in decimal digits
only: no sign, no leading zero, no period and no exponent, and `0` for zero.
The caller's NUMERIC DIGITS setting plays no part, so the answer is exact
however many digits it has.

```rexx
numeric digits 3
say wordindex(copies(' ', 1000) || 'a', 1) wordlength(copies('z', 1234), 1),
    wordpos('y', copies('x ', 1200) || 'y') wordpos('q', 'a b')
say compare(copies('a', 1500) || 'b', copies('a', 1500) || 'c') countstr('a', copies('a', 1500))
say verify(copies('a', 1200) || 'b', 'a') verify(copies('a', 1300), '', 'N', 1234),
    verify('ab', 'ab')
```

```output
1001 1234 1201 0
1501 1500
1201 1234 0
```

> **Note.** The reference manual does not say how these answers are written or
> whether NUMERIC DIGITS applies to them; this rule matches ooRexx.

r[bif.index.count.answer.deviation.4]
correxxt does not specify whether the answer of a builtin that answers a
count is the same object as another string of equal value: as an equal number
the program already holds, such as the `start` argument of a call that answers
it, or a literal such as `'1201'`, or the equal answer of another call.
Through `identityHash`, or as a key of an `IdentityTable`, the answer may be
either, and a program can rely only on the value, which is equal under `==`.
ooRexx differs: it often answers a new object where correxxt answers the
existing one.

```rexx
w = copies('x ', 1200) || 'y'
n = 1200 + 1
say (wordpos('y', w, n) == n) (wordindex(copies(' ', 1200) || 'a', 1) == '1201'),
    (wordlength(copies('z', 1201), 1) == wordpos('y', w))
v = copies('a', 1300)
say (verify(v, '', 'N', n) == n) (verify(copies('a', 1200) || 'b', 'a') == '1201')
```

```output alike
1 1 1
1 1
```

## Bit-by-bit functions

r[bif.index.bit.args]
BITAND, BITOR and BITXOR take the same arguments: `string1`, `string2` and
`pad`. Each runs as a [String method](r:class.string.builtins), and `string1`,
its first argument, is the receiver; `string2` and `pad` become the message's
arguments, in that order. `string1` and `string2` are
[strings](r:conv.string.null) and `pad` is a [pad](r:conv.pad). Only `string1`
is required, `string2` and `pad` are optional, and the argument count is
checked by the [builtin call rules](r:bif.index.call.count): one is required
and three is the most.

```rexx
say c2x(bitor('a0'x)) c2x('a0'x~bitxor('01'x)) c2x('a0'x~bitand('f0'x, '00'x))
signal on syntax name a
say bitand()
a: say condition('o')~code
signal on syntax name b
say bitor('a', 'b', 'c', 'd')
b: say condition('o')~code
signal on syntax name c
say bitxor(, 'b')
c: say condition('o')~code
```

```output
A0 A1 A0
40.3
40.4
40.5
```

r[bif.index.bit.pad.check]
A `pad` that is present is checked as [a pad](r:conv.pad) whether or not the
call needs it: a `pad` that is not one character long raises `SYNTAX 40.23`
even when the operands are equally long or both null, where no character of
it would be used. The null string is not a pad, as
[an empty argument](r:conv.arg.empty) is not omitted.

```rexx
signal on syntax name a
say bitand('a', 'b', '')
a: say condition('o')~code
signal on syntax name b
say bitor('', '', '')
b: say condition('o')~code
signal on syntax name c
say bitxor('ab', 'cd', 'xy')
c: say condition('o')~code
say c2x(bitor('ab', 'cd', 'x')) '['bitxor('', '', 'x')']'
```

```output
40.23
40.23
40.23
6366 []
```

r[bif.index.bit.bytes]
Each character of the result is made from the characters at the same
position in the two operands: bit `k` of it is the function's operation on
bit `k` of each, for each of the eight bits of a character, and nothing else
about the operands matters. Every character code is an operand like any
other. A string of digits is the characters of its digits, not a number, so
NUMERIC DIGITS plays no part.

```rexx
numeric digits 1
say c2x(bitxor(12, 5)) c2x(bitand('ff80'x, '80ff'x)) c2x(bitor('00ff'x, 'f00f'x))
```

```output
0432 8080 F0FF
```

r[bif.index.bit.nopad]
When `pad` is omitted, the answer is as long as the longer operand. The
characters of the shorter one are combined with the characters at the same
positions of the longer, and the characters of the longer beyond the end of
the shorter are copied into the answer unchanged, whichever of the two is
the longer.

```rexx
say c2x(bitand('ff00ff'x, '0f'x)) c2x(bitand('0f'x, 'ff00ff'x))
say c2x(bitxor('ab', 'a')) c2x(bitor('a', 'ab'))
```

```output
0F00FF 0F00FF
0062 6162
```

r[bif.index.bit.pad]
When `pad` is present, copies of `pad` are appended to the shorter operand
until the two are equally long, and the two are then combined character by
character. The answer is as long as the longer
operand, and each character of it beyond the end of the shorter operand is
the operation applied to the longer's character and `pad`.

```rexx
say c2x(bitand('ff00ff'x, '0f'x, 'f0'x)) c2x(bitand('0f'x, 'ff00ff'x, 'f0'x))
say c2x(bitxor('ab', 'a', ' ')) c2x(bitor('a', 'ab', ' '))
```

```output
0F00F0 0F00F0
0042 6162
```

r[bif.index.bit.string2-default]
An omitted `string2` is the null string, and a `string2` given as the null
string behaves the same. The answer is then `string1` itself when `pad` is
omitted, and with a `pad` it is each character of `string1` combined with
`pad`.

```rexx
say c2x(bitand('abc')) c2x(bitor('abc', '')) c2x(bitxor('abc', , 'ff'x))
say c2x(bitand('abc', , '0f'x)) c2x(bitor('abc', '', '0f'x))
```

```output
616263 616263 9E9D9C
010203 6F6F6F
```

r[bif.index.bit.commutative]
Exchanging the first two arguments does not change the answer, with a `pad`
or without one.

```rexx
say (bitand('abcd', 'ef') == bitand('ef', 'abcd')),
    (bitor('abcd', 'ef', 'x') == bitor('ef', 'abcd', 'x'))
say (bitxor('abc', 'z', 'q') == bitxor('z', 'abc', 'q')) (bitxor('', 'z') == bitxor('z', ''))
```

```output
1 1
1 1
```

r[bif.index.bit.deviation.4]
correxxt does not specify whether the answer of a bit-by-bit function is the
same object as another string of equal value: as `string1` itself when the
answer equals it, as in `bitor(s)`, or as an equal string produced some other
way, such as a literal. Through `identityHash`, or as a key of an
`IdentityTable`, the answer may be either, and a program can rely only on the
value, which is equal under `==`. ooRexx differs: it often answers a new
object where correxxt answers the existing one.

```rexx
s = 'ab' || 'cd'
say (bitor(s) == s) (bitand('', s) == 'abcd') (bitand('a', 'a') == 'a')
```

```output alike
1 1 1
```

## Conversion functions

> **Note.** B2X, C2D, C2X, D2C, D2X, X2B, X2C and X2D convert between the
> characters of a string, a number written in decimal, and a string of
> hexadecimal or binary digits. The rules below are the ones that more than
> one of them follows; a function's page links the ones it uses and states the
> rest.

r[bif.index.conv.digits]
In an argument that is a [string](r:conv.string.object) of binary digits,
the digits are `0` and `1`. In an argument that is a string of
hexadecimal digits, the digits are
`0` to `9` and the letters `A` to `F`, each in either case, and the two
cases may be mixed. Any character other than a digit that is not
[whitespace](r:conv.string.whitespace) raises `SYNTAX 93.934` in a binary
string and `SYNTAX 93.933` in a hexadecimal string. A sign, a period, a
letter past `F`, a decimal digit above 1 in a binary string, line feed and
`'00'x` are all such characters.

```rexx
say b2x('0110') x2c('4a4B') x2b('aF')
signal on syntax name a
say b2x('102')
a: say condition('o')~code
signal on syntax name b
say b2x('1' || '0a'x)
b: say condition('o')~code
signal on syntax name c
say x2c('4G')
c: say condition('o')~code
signal on syntax name d
say x2c('-4')
d: say condition('o')~code
```

```output
6 JK 10101111
93.934
93.934
93.933
93.933
```

r[bif.index.conv.digits.null]
The null string is a valid digit string, binary or hexadecimal: it has no
digits. B2X, X2B and X2C answer the null string for it, and X2D answers 0.

```rexx
say '['b2x('')']' '['x2b('')']' '['x2c('')']' x2d('')
```

```output
[] [] [] 0
```

r[bif.index.conv.groups]
A digit string may have whitespace between its digits, which is not read as
part of the number. A run of any number of blanks and tabs, in any mix,
counts as one gap. A gap is allowed only where the digits that follow it,
up to the end of the string, can be read in whole units:
a multiple of 4 binary digits (the digits of one hexadecimal digit) in a
binary string, and a multiple of 2 hexadecimal digits (the digits of one
character) in a hexadecimal string. The first group of digits, before the
first gap, may have any number of digits. A gap that does not fall at such a
boundary raises `SYNTAX 93.977` in a binary string and `SYNTAX 93.976` in a
hexadecimal string.

```rexx
say b2x('10 0101 1100') b2x('1  1111') b2x('1111' || '09'x || ' 0000')
say x2c('4a 4B') c2x(x2c('4 4a4b')) x2d('1 23 45')
signal on syntax name a
say b2x('11 11')
a: say condition('o')~code
signal on syntax name b
say b2x('1 111 1')
b: say condition('o')~code
signal on syntax name c
say x2c('4A 4')
c: say condition('o')~code
signal on syntax name d
say x2c('1 2 3')
d: say condition('o')~code
```

```output
25C 1F F0
JK 044A4B 74565
93.977
93.977
93.976
93.976
```

r[bif.index.conv.groups.edge]
A digit string that starts or ends with whitespace raises `SYNTAX 93.932` in
a binary string and `SYNTAX 93.931` in a hexadecimal string, as does a
string that has only whitespace and so no digit. The null string is not
such a string.

```rexx
signal on syntax name a
say b2x(' 1111')
a: say condition('o')~code
signal on syntax name b
say b2x('1111 ')
b: say condition('o')~code
signal on syntax name c
say b2x('  ')
c: say condition('o')~code
signal on syntax name d
say x2c(' 41')
d: say condition('o')~code
signal on syntax name e
say x2b('41' || '09'x)
e: say condition('o')~code
signal on syntax name f
say x2d('  ')
f: say condition('o')~code
```

```output
93.932
93.932
93.932
93.931
93.931
93.931
```

> **Note.** The reference manual says whitespace may not lead or trail, and
> that groups are at 4-digit boundaries for binary strings and at byte
> boundaries for hexadecimal ones. When a string has more than one of the
> faults above (such as a non-digit and a misplaced gap), this book does not
> say which of the errors is raised; the examples above have one fault each.

r[bif.index.conv.length]
Where a conversion function takes a length `n`, it is an optional
[whole-number argument](r:conv.whole.form) whose value must not be negative
([a length](r:conv.length.check)): a negative `n` raises `SYNTAX 40.13`, and
an `n` of 0 is allowed. An omitted `n` is not the same as an `n` of 0, and
the null string is not omitted. Its unit is the character in C2D and D2C and the
hexadecimal digit in D2X and X2D.

```rexx
signal on syntax name a
say c2d('a', -1)
a: say condition('o')~code
signal on syntax name b
say d2x(65, -1)
b: say condition('o')~code
signal on syntax name c
say c2d('a', '')
c: say condition('o')~code
signal on syntax name d
say d2c(65, 'x')
d: say condition('o')~code
say c2d('a') c2d('a', 0) c2d('a', '-0') '['d2c(65, 0)']' '['d2x(65, 0)']'
```

```output
40.13
40.13
40.12
40.12
97 0 0 [] []
```

r[bif.index.conv.signed.read]
When C2D or X2D is given an `n`, the string is read as a signed number of
exactly `n` units. It is first made `n` units long: units are removed from
its left when it is longer, and `'00'x` units (zero digits in X2D) are
added there when it is shorter. The result is then
read as a two's-complement number: when the leftmost bit of the leftmost
unit is set, the number is negative, and its value is the unsigned value minus
256\*\*`n` in C2D and 16\*\*`n` in X2D. An `n` of 0 answers 0. Without an `n`,
the string is read as a number with no sign, whatever its leftmost bit,
and the answer is never negative.

```rexx
say c2d('93'x) c2d('93'x, 1) c2d('93'x, 2) c2d('e3a1'x, 1) c2d('e3a1'x, 2)
say c2d('ff5a'x, 1) c2d('0107'x, 0) c2d('', 3)
say x2d('93') x2d('93', 2) x2d('93', 3)
say x2d('e3a1', 2) x2d('e3a1', 3) x2d('e3a1', 4)
```

```output
147 -109 147 -95 -7263
90 0 0
147 -109 147
-95 929 -7263
```

r[bif.index.conv.signed.write]
When D2C or D2X is given an `n`, the answer is exactly `n` units long. It
is the number's remainder on division by 256\*\*`n` in D2C and 16\*\*`n` in
D2X, a remainder that is never negative, written with `'00'x` units (`0`
digits in D2X) on its left to make `n` units. For a number that needs more
than `n` units the leftmost ones are lost, so -257 with an `n` of 1 is
`'FF'x`. An `n` of 0 answers the null string.
Without an `n`, a non-negative number is written in as few units as it
takes, and at least one, so that no `'00'x` (or `0`) stands on its left
unless the number is 0; a negative number raises `SYNTAX 93.927`.

```rexx
say c2x(d2c(72)) c2x(d2c(65, 3)) c2x(d2c(-65, 3)) c2x(d2c(321, 1))
say c2x(d2c(-129, 1))
say d2x(65) d2x(65, 4) d2x(-65, 4) d2x(321, 2) d2x(-129, 2)
say c2x(d2c(0)) d2x(0) c2x(d2c(256)) d2x(256) c2x(d2c(-256, 1)),
    c2x(d2c(-256, 2))
say c2x(d2c(-257, 1)) d2x(-4097, 2) c2x(d2c(-65537, 2))
signal on syntax name a
say d2c(-1)
a: say condition('o')~code
signal on syntax name b
say d2x(-65)
b: say condition('o')~code
```

```output
48 000041 FFFFBF 41
7F
41 0041 FFBF 41 7F
00 0 0100 100 00 FF00
FF FF FFFF
93.927
93.927
```

r[bif.index.conv.decimal]
The decimal argument of D2C and D2X is a [string](r:conv.string.object)
written as a Rexx number, with optional whitespace around it and after its
sign, a period and an exponent, whose value is a whole number of at most
NUMERIC DIGITS digits, the digits counted being those of the value written
as a whole number with no leading zero: `'1.0E9'`, `'1E9'` and `'1000000000'`
all have ten, and `'0001.000'` has one.
Each of these raises `SYNTAX 93.929` in D2C and `SYNTAX 93.928` in D2X: a
string that is not a number, the null string among them; a number with a
nonzero fractional part, when it is written with no more digits than
NUMERIC DIGITS; and a whole number with more digits than NUMERIC DIGITS.
The value is the number however it is written: `6.5E1` and `65.0` are 65.
This book does not specify a number written with more digits than
NUMERIC DIGITS and a nonzero fractional part.

```rexx
say c2x(d2c(' 65 ')) c2x(d2c('+65')) c2x(d2c('6.5E1')) c2x(d2c('65.0')),
    d2x('0.65E2')
signal on syntax name a
say d2c('x')
a: say condition('o')~code
signal on syntax name b
say d2x('')
b: say condition('o')~code
signal on syntax name c
say d2c('65.5')
c: say condition('o')~code
signal on syntax name d
say d2x('1234567890')
d: say condition('o')~code
numeric digits 3
signal on syntax name e
say d2c(1000)
e: say condition('o')~code
signal on syntax name f
say d2x('1.0E3')
f: say condition('o')~code
say d2x(999) d2x('1E2') d2x('-0') d2x('0099.90E1')
```

```output
41 41 41 41 41
93.929
93.928
93.929
93.928
93.929
93.928
3E7 64 0 3E7
```

r[bif.index.conv.decimal.order]
A D2C or D2X call checks the form of `n` ([whole-number
form](r:conv.whole.form), `SYNTAX 40.12`), the sign of `n` (`SYNTAX 40.13`)
and the decimal argument ([the decimal rule](r:bif.index.conv.decimal)). A
call that fails more than one of these checks raises the error of one of
them, as [the precedence rule](r:conv.error.precedence) says.

```rexx
signal on syntax name a
say d2c(65, 'y')
a: say condition('o')~code
signal on syntax name b
say d2c(65, -1)
b: say condition('o')~code
signal on syntax name c
say d2x('1.5', -1)
c: say wordpos(condition('o')~code, '40.13 93.928') > 0
```

```output
40.12
40.13
1
```

r[bif.index.conv.digits-limit]
The answer of C2D and X2D is a whole number written in decimal digits, with
a leading `-` when it is negative, no leading zero, no period and no
exponent, and `0` for zero. If the answer has more digits than NUMERIC
DIGITS, the call raises `SYNTAX 93.936` in C2D and `SYNTAX 93.935` in X2D,
instead of rounding it; the sign is not a digit. An answer with exactly
NUMERIC DIGITS digits is allowed.

```rexx
say c2d('3b9ac9ff'x) c2d(copies('00'x, 20) || '01'x) x2d('0' || 'ff'),
    x2d('f6', 2)
signal on syntax name a
say c2d('3b9aca00'x)
a: say condition('o')~code
signal on syntax name b
say x2d('3b9aca00')
b: say condition('o')~code
numeric digits 3
say c2d('03e7'x) c2d('fc19'x, 2) x2d('3e7') x2d('fc19', 4)
signal on syntax name c
say c2d('03e8'x)
c: say condition('o')~code
signal on syntax name d
say c2d('fc18'x, 2)
d: say condition('o')~code
```

```output
999999999 1 255 -10
93.936
93.935
999 -999 999 -999
93.936
93.936
```

> **Note.** The ANSI draft (9.6.1 to 9.6.11) differs from this book in the
> codes of the argument errors. It raises `40.24` for a binary string and
> `40.25` for a hexadecimal one that is not valid, where this book has the
> 93.9xx codes above; `40.12` for a decimal argument
> that is not a whole number, where D2C and D2X raise 93.929 and 93.928; and
> `40.13` for a negative `n`, as this book does, or a negative decimal
> argument without an `n`, where this book raises 93.927. It raises `40.35`
> for an answer that does not fit NUMERIC DIGITS, where C2D raises 93.936 and
> X2D 93.935.
> The draft also checks the hexadecimal string of X2D when `n` is 0, which
> raises an error there for a string with a bad character; this book
> answers 0 without examining the string.

r[bif.index.conv.deviation.4]
correxxt does not specify whether the answer of a conversion function is the
same object as another string of equal value, such as a literal, the argument
itself when the answer equals it, or the equal answer of another call. Through
`identityHash`, or as a key of an `IdentityTable`, the answer may be either,
and a program can rely only on the value, which is equal under `==`. ooRexx
differs: it often answers a new object where correxxt answers the existing
one.

```rexx
s = '6' || '1'
say (b2x('10000') == '10') (c2x('a') == s) (x2c(s) == 'a')
say (d2c(97) == 'a') (c2d('') == 0) (c2d(s) == 13873)
```

```output alike
1 1 1
1 1 1
```

## Numbers

> **Note.** ABS, SIGN, TRUNC, FORMAT, MAX and MIN take a number as their first
> argument, which is the receiver when they run as String methods. The rules
> below say which strings are numbers, how a number is rounded to NUMERIC
> DIGITS, and how a result is written; the pages link to them instead of
> restating them.

r[bif.index.num.arg]
The number argument must be a string of the [whole-number
form](r:conv.whole.form), which is also the form of a Rexx number, but its
value need not be whole. Any other string raises `SYNTAX 40.11` ([the number
rule](r:conv.method.number)), the null string and a string of only whitespace
among them. An argument that is an
object other than a string is first [replaced by a
string](r:conv.string.object), as any string argument is, and that string must
be a number.

```rexx
say abs(' + 2.50E1 ') abs('.5') abs('5.') abs('-' || '09'x || ' 7')
say abs(.mutablebuffer~new('-7')) abs(.array~of('-4'))
signal on syntax name a
say abs('')
a: say condition('o')~code
signal on syntax name b
say abs('1 E1')
b: say condition('o')~code
signal on syntax name c
say sign('0x1')
c: say condition('o')~code
signal on syntax name d
say trunc('5' || '0a'x)
d: say condition('o')~code
signal on syntax name e
say format(.array~new)
e: say condition('o')~code
```

```output
25.0 0.5 5 7
7 4
40.11
40.11
40.11
40.11
40.11
```

> **Note.** The ANSI draft raises the same `SYNTAX 40.11` for a string that
> does not have the form of a number.

r[bif.index.num.limit]
A nonzero number is a number only within the exponent range of the
language, which the next three conditions describe. Each failing number
raises `SYNTAX 40.11`: one whose written exponent, the digits after `E`
without the sign, has a value above 999999999; one whose first nonzero digit
stands at a power of ten above 999999999; and one whose last written digit
stands at a power of ten below -999999999. This book does not specify a
zero written with an exponent above 999999999.

```rexx
say abs('1e999999999') abs('12345e-999999999') abs('1e0000000001')
signal on syntax name a
say abs('1e1000000000')
a: say condition('o')~code
signal on syntax name b
say abs('12.3e999999999')
b: say condition('o')~code
signal on syntax name c
say abs('1.1e-999999999')
c: say condition('o')~code
signal on syntax name d
say abs('0.1e1000000000')
d: say condition('o')~code
```

```output
1E+999999999 1.2345E-999999995 10
40.11
40.11
40.11
40.11
```

r[bif.index.num.round]
Before it is used, the number is rounded to NUMERIC DIGITS significant
digits, as the sum `number + 0` would round it. Digits beyond the first
NUMERIC DIGITS significant ones are dropped, and the last kept digit is
raised by one when the first dropped digit is 5 or more, so the magnitude
rounds up and a negative number rounds away from zero. Leading zeros are not
significant, a number with fewer significant digits is not extended, and the
zeros it ends in after the point are kept. A number whose value is zero is
rounded to `0`, with no sign and no decimal places, however it was written.

```rexx
numeric digits 3
say abs('1.2349') abs('1.9996') abs('-0.0012350') abs(' 001.50 ')
say abs('-0.000') abs('0e5') abs('+0.00') abs('1234.5') abs('-125')
numeric digits 1
say abs('0.45') abs('0.55') abs('25') abs('-4.9')
```

```output
1.23 2.00 0.00124 1.50
0 0 0 1.23E+3 125
0.5 0.6 3E+1 5
```

r[bif.index.num.overflow]
The rounding of the rule above can carry into a new first digit, one power
of ten higher than the first digit of the number. When that power is above
999999999, the call raises `SYNTAX 42.901`, although the number is within
the [limits](r:bif.index.num.limit) before it is rounded. SIGN raises it
too, for the same numbers, although its answer does not otherwise depend on
NUMERIC DIGITS. In MAX and MIN it is the rounding of any number of the list,
as [the list rule](r:bif.index.num.pick) says. The same holds for the method
forms of these calls. A call that also fails another check raises the error of
one of them, as [the precedence rule](r:conv.error.precedence) says.

```rexx
numeric digits 1
say abs('94e999999998') sign('94e999999998')
signal on syntax name a
say abs('99999e999999995')
a: say condition('o')~code
signal on syntax name b
say sign('-95e999999998')
b: say condition('o')~code
signal on syntax name c
say format('99999e999999995', 0)
c: say condition('o')~code
signal on syntax name d
say format('99999e999999995', -1)
d: say wordpos(condition('o')~code, '42.901 40.13') > 0
numeric digits 9
signal on syntax name e
say abs('9.999999995e999999999')
e: say condition('o')~code
```

```output
9E+999999999 1
42.901
42.901
42.901
1
42.901
```

```rexx
numeric digits 1
signal on syntax name a
say trunc('99999e999999995')
a: say condition('o')~code
signal on syntax name b
say max('95e999999998')
b: say condition('o')~code
signal on syntax name c
say min('95e999999998', 'x')
c: say wordpos(condition('o')~code, '42.901 40.11') > 0
signal on syntax name d
say '99999e999999995'~abs
d: say condition('o')~code
signal on syntax name e
say '95e999999998'~sign
e: say condition('o')~code
signal on syntax name f
say '99999e999999995'~format
f: say condition('o')~code
signal on syntax name g
say '99999e999999995'~trunc
g: say condition('o')~code
signal on syntax name h
say '95e999999998'~max('x')
h: say wordpos(condition('o')~code, '42.901 93.904') > 0
```

```output
42.901
42.901
1
42.901
42.901
42.901
42.901
1
```

r[bif.index.num.write]
A rounded number is written in plain or in scientific notation, depending on
a trigger value `T` that is NUMERIC DIGITS unless a page gives another. In
plain notation the digits are written in full, a point separates the integer
part from the decimal part when the number has decimal places, and a number
of magnitude below 1 starts `0.`. Let `W` be the count of digits before the
point in that notation and `S` the count of digits after it. A number of
magnitude 1 or more, and zero, is written plain when `W` is at most `T`; a
nonzero number of magnitude below 1 is written plain when `S` is at most
twice `T`; any other number is written in
[scientific notation](r:bif.index.num.sci). A negative number has a `-` before
its first character.

```rexx
say abs(123456789) abs(1234567890) abs('-0.000000000000000001'),
    abs('0.0000000000000000001')
numeric digits 3
say abs(123) abs(1234) abs('0.000001') abs('0.0000012') abs('0.000012')
say abs('-1234.5') abs('0.000000') abs('12.30')
say '['format(0, , , 1, 0)']' '['format(0, , , 1, 1)']' '['format('0.5', , , 1, 1)']'
```

```output
123456789 1.23456789E+9 0.000000000000000001 1E-19
123 1.23E+3 0.000001 1.2E-6 0.000012
1.23E+3 0 12.3
[0   ] [0] [0.5]
```

r[bif.index.num.sci]
Scientific notation writes the digits of the rounded number, the first
nonzero digit first, with a point after the first digit when there is a
second, then `E`, the sign of the exponent (`+` or `-`), and the exponent
as a number without leading zeros. The exponent is the power of ten of the
first digit. Under NUMERIC FORM SCIENTIFIC, which is the setting at the start
of a program, that is all. Under NUMERIC FORM ENGINEERING the exponent is
instead the multiple of 3 at or below the power of ten of the first digit, so
that one to three digits stand before the point, and the digits are
extended with zeros as far as the point needs.

```rexx
say abs('-1234567890') abs('1e11') abs('0.0000000123') abs('1e-19')
numeric form engineering
say abs('-1234567890') abs('2e11') abs('1.5e-19') abs('12345678e10')
```

```output
1.23456789E+9 1E+11 0.0000000123 1E-19
1.23456789E+9 200E+9 150E-21 123.45678E+15
```

> **Note.** The reference manual gives the [writing rule](r:bif.index.num.write)
> in its chapter on numbers, as the form of every arithmetic result. The ANSI
> draft keeps its test of the digits before the point but replaces the test
> of the digits after it: its arithmetic (7.4.10) writes a result in
> exponential form when more than five zeros follow the point before the first
> digit, whatever NUMERIC DIGITS is, and its FORMAT (9.4.2) decides again, with
> the same limit of five zeros, when `expp` or `expt` is given. So under the
> default NUMERIC DIGITS of 9 the ANSI draft writes `'0.0000000123' + 0` as
> `1.23E-8`, where ooRexx, which this book follows, writes `0.0000000123`.

> **Note.** MAX and MIN take a list of numbers instead of one, and the next two
> rules are theirs.

r[bif.index.num.list]
The arguments of a call that takes a list of numbers are each a
[number](r:bif.index.num.arg) that the call checks before it compares anything:
an argument that is not a number, a number outside the [exponent
range](r:bif.index.num.limit) included, raises `SYNTAX 40.11`, the first and a
later one alike. Sent as a message, a receiver that is not a number raises
`SYNTAX 93.943` and a later argument that is not one `SYNTAX 93.904`. A call
with more than one argument that is not a number raises the error of one of
them, as [the precedence rule](r:conv.error.precedence) says. The list has no
upper limit on its length. Its argument count is checked by the [builtin
call rules](r:bif.index.call.count), with one required argument and no most, so
a call with no arguments raises `SYNTAX 40.3` and no call raises `SYNTAX 40.4`;
an omitted first argument raises `SYNTAX 40.5`. A function call that omits an
argument after the first but passes one after it raises `SYNTAX 40.5` too, as
the rules of [MAX](r:bif.max.omitted) and [MIN](r:bif.min.omitted) say.

```rexx
say max(31,7,-4,19,22,-8,0,13,5,26,-15,9,17,2,28,-1,11,24,6,3,20,14,-9,25,12),
    max(5,)
signal on syntax name a
say max()
a: say condition('o')~code
signal on syntax name b
say max(, 4)
b: say condition('o')~code
signal on syntax name c
say min('one', 2, 3)
c: say condition('o')~code
signal on syntax name d
say min(2, 'three', 'one')
d: say condition('o')~code
signal on syntax name e
say min(2, 3, .nil)
e: say condition('o')~code
signal on syntax name f
say max('x', 3, 'y')
f: say condition('o')~code
signal on syntax name g
say max(3, '')
g: say condition('o')~code
signal on syntax name h
say max(1, '1e1000000000')
h: say condition('o')~code
signal on syntax name i
say max('1e1000000000', 1)
i: say condition('o')~code
```

```output
31 5
40.3
40.5
40.11
40.11
40.11
40.11
40.11
40.11
40.11
```

r[bif.index.num.pick]
A call that picks one number from a list [rounds](r:bif.index.num.round) every
number to NUMERIC DIGITS digits first. A number that the rounding takes [above
the range](r:num.limits.overflow) raises `SYNTAX 42.901`, wherever it stands in
the list and whichever number would be the answer. The call then takes the
first as the candidate and goes through the others in order, replacing the
candidate by that number when the call's own test between the candidate and
that number holds. The call answers the candidate,
[written](r:bif.index.num.write) as that rule says with NUMERIC DIGITS as the
trigger. The test compares the two rounded numbers as the `<` and `>` operators
do, [their error at the end of the range](r:num.comparison.range) included, so
two numbers that NUMERIC FUZZ makes equal are equal here: the candidate stays,
and the answer has its written form, the number of its decimal places included.
So a call whose list has only one number answers that number rounded and
written.

```rexx
numeric digits 3
say max(1.0, 1.00) max(1.00, 1.0) min(1.0, 1.00) min(1.00, 1.0)
say max(1.0004, 1.0) min(1.0004, 1.0) min(1.0, 1.0004)
say max('+7') min(' 0.00 ') max(-1234567) min(12.3456)
numeric fuzz 1
say max(1.04, 1.01) min(1.04, 1.01) max(1.01, 1.04) min(1.01, 1.04)
say max(1.04, 1.09) min(1.04, 1.09)
numeric fuzz 0
numeric digits 1
say max(1, 9.4e999999999)
signal on syntax name a
say max(1, 9.9e999999999)
a: say condition('o')~code
signal on syntax name b
say min(1, 9.9e999999999)
b: say condition('o')~code
signal on syntax name c
say max(1, 2, 9.9e999999999)
c: say condition('o')~code
numeric digits 2
numeric fuzz 1
signal on syntax name d
say max(9.9e999999999, 1e999999998)
d: say condition('o')~code
```

```output
1.0 1.00 1.0 1.00
1.00 1.00 1.0
7 0 -1.23E+6 12.3
1.04 1.04 1.01 1.01
1.09 1.04
9E+999999999
42.901
42.901
42.901
42.901
```

## Date and time

> **Note.** DATE and TIME answer the current date or time, or convert a date
> or a time from one format to another. The rules here hold for both.

r[bif.index.dt.letter]
Where an argument of DATE or TIME names an option or a format, only its first
character counts, as a letter in either case; the rest of the argument is
ignored, so `Standard`, `s` and `s9` all name S. The argument is not
trimmed: one that begins with a blank names nothing, and neither does the
null string. A first character that is not one of the letters the page
allows for that argument raises `SYNTAX 40.904`.

```rexx
say date('Standard', '1 Jan 2000') date('s9', '1 Jan 2000') date('s', '20000101', 'Standard')
say time('Civil', '13:05:09') time('c', '13:05:09', 'N')
signal on syntax name a
say date(' S')
a: say condition('o')~code
signal on syntax name b
say date('')
b: say condition('o')~code
signal on syntax name c
say time('Q')
c: say condition('o')~code
signal on syntax name d
say time('N', '13:05:09', 'Q')
d: say condition('o')~code
```

```output
20000101 20000101 20000101
1:05pm 1:05pm
40.904
40.904
40.904
40.904
```

r[bif.index.dt.convert]
A call of DATE or TIME with a `string` is a conversion: it reads `string` in
the format that `informat` names (N when `informat` is omitted) and answers
it in the format that `option` names (N when `option` is omitted). A
conversion does not ask the clock, except where a page says it does. A
`string` that is not valid in `informat` raises `SYNTAX 40.19`, or the code
that its page gives, as DATE does [with an `isep`](r:bif.date.sep.in). An
`informat` with no `string` raises `SYNTAX 40.5`, since a call that omits
`string` asks for the current value and has nothing to read.

```rexx
say date('E', '20000229', 'S') time('C', '13:05:09') date(, '29 Feb 2000') time(, '13:05:09')
signal on syntax name a
say date('S', , 'S')
a: say condition('o')~code
signal on syntax name b
say time('N', , 'N')
b: say condition('o')~code
signal on syntax name c
say time('N', 'noon')
c: say condition('o')~code
signal on syntax name d
say date('S', '2000-02-29')
d: say condition('o')~code
signal on syntax name e
say date('S', '2000-02-29', 'N', , '-')
e: say condition('o')~code
```

```output
29/02/00 1:05pm 29 Feb 2000 13:05:09
40.5
40.5
40.19
40.19
40.44
```

> **Note.** The ANSI draft (9.8.1, 9.8.5) raises `SYNTAX 40.19` for an
> `informat` that has no `string`; ooRexx raises 40.5, and so does this book.

r[bif.index.dt.stamp]
A clause has one moment, whatever DATE and TIME are asked in it: the clock is
read at the first call of either, and every later call in the clause answers
for that moment. The dates and times, the offset from UTC, and the elapsed
time of the TIME clock all belong to it, however long the clause takes to run.
A clause that continues over several lines is one clause. The next clause
reads the clock again.

```rexx
a = time('F') syssleep(0.1) time('F')
say word(a, 1) == word(a, 3)
b = time('F'),
    syssleep(0.1) time('F')
say word(b, 1) == word(b, 3)
c = time('F'); x = syssleep(0.1); d = time('F')
say c \== d
say (date('F') == time('F')) (date('T') == time('T')) (date('S') == date('S', time('T'), 'T'))
```

```output
1
1
1
1 1 1
```

r[bif.index.dt.stamp.scope]
A routine or a method that a clause calls reads the clock for itself, in
each of its own clauses. Its readings are not seen by the clause that called
it, and the reading of that clause is not seen by it, so a clause that
calls a slow function still has one moment for its own calls.

```rexx
a = time('F') slow() time('F')
say (word(a, 1) == word(a, 3)) (word(a, 1) == word(a, 2))
a = time('F') .o~new~m time('F')
say (word(a, 1) == word(a, 3)) (word(a, 1) == word(a, 2))
a = time('F') routine_slow() time('F')
say (word(a, 1) == word(a, 3)) (word(a, 1) == word(a, 2))
exit
slow:
call syssleep 0.1
return time('F')
::routine routine_slow
call syssleep 0.1
return time('F')
::class o
::method m
call syssleep 0.1
return time('F')
```

```output
1 0
1 0
1 0
```

## Streams

> **Note.** The input and output builtins read and write streams. A stream is a
> source of characters, a destination for them, or both: a file, or one of the
> three standard streams. The rules here hold for every stream builtin; the
> pages link to them instead of restating them. The examples keep their files
> in the current directory under names of their own, and delete them.

r[bif.index.stream.name]
A stream builtin names its stream with a string, its `name` argument. For a
file the name is the file's name, taken from the current directory when it is
not absolute. While the stream
is open, a name denotes the same stream, whichever stream builtin it is given
to, so what one builtin writes another reads. This holds in the main program
and in one call of a method, and in the routines that either of them calls.
Each call of a method has streams of its own, which a routine called from it
shares, so a name that the method uses is not the stream that the main
program, a routine called from the main program or another call of the method
uses under that name.

```rexx
f = 'spec-streams-name.tmp'
call sysfiledelete f
call lineout f, 'first'
call charout f, 'second'
say linein(f) '/' charin(f, , 3)
call sysfiledelete f
```

```output
first / sec
```

```rexx
f = 'spec-streams-name2.tmp'
call sysfiledelete f
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call stream f, 'C', 'CLOSE'
say 'main' linein(f)
o = .o~new
say 'call 1' o~two(f)
say 'call 2' o~two(f)
say 'main' linein(f)
call stream f, 'C', 'CLOSE'
call sysfiledelete f
::class o
::method two
  use arg f
  return linein(f) linein(f)
```

```output
main one
call 1 one two
call 2 one two
main two
```

r[bif.index.stream.std]
The names `STDIN`, `STDOUT` and `STDERR` denote the standard input, output
and error streams, each with a colon after it or without one and with its
letters in any case. A null string or an omitted `name` denotes the default
stream of the builtin: the standard input for a builtin that reads, the
standard output for a builtin that writes.

```rexx
call charout 'stdout', 'one '
call charout 'Stdout:', 'two '
call charout , 'three '
call charout '', 'four'
say
say '['charin()']' '['charin('')']' '['charin('Stdin:')']' '['linein()']'
```

```output
one two three four
[] [] [] []
```

> **Note.** The examples run with an empty standard input, so every read of it
> ends at once.

r[bif.index.stream.transient]
A standard stream that is connected to a pipe is transient: it has no
positions. A start or line number that passes [the argument
rule](r:bif.index.stream.args)'s checks raises `SYNTAX 93.958` when it is
given to a transient stream. CHAROUT given the name `STDIN` and a valid start
is the exception: the call [fails as any write to the standard input
does](r:bif.charout.fail), with NOTREADY and the number of
characters it did not write as its answer. The examples of this book run with a
pipe as standard input and as standard output. What a standard stream that is
connected to anything but a pipe or a file does with a start is not specified.

```rexx
signal on syntax name a
say charin(, 1)
a: say condition('o')~code
signal on syntax name b
say linein(, 2)
b: say condition('o')~code
signal on syntax name c
say charout(, 'x', 5)
c: say condition('o')~code
signal on syntax name d
say charin(, 0, -1)
d: say wordpos(condition('o')~code, '40.13 40.14') > 0
```

```output
93.958
93.958
93.958
1
```

r[bif.index.stream.transient.named]
A stream that a name opens is transient too when the name is a named pipe (a
FIFO) or a character device, such as `/dev/null`. A start or line number given
to it raises `SYNTAX 93.958` as for a standard stream, whether or not the
stream was open before, and so does a `SEEK` of it ([Deviation
80](r:bif.stream.deviation.80)).

```rexx
signal on syntax name a
say charin('/dev/null', 1)
a: say condition('o')~code
signal on syntax name b
say linein('/dev/zero', 1)
b: say condition('o')~code
signal on syntax name c
say charout('/dev/null', 'x', 3)
c: say condition('o')~code
signal on syntax name d
say lineout('/dev/null', 'x', 1)
d: say condition('o')~code
```

```output
93.958
93.958
93.958
93.958
```

r[bif.index.stream.transient.message.deviation.325]
On Windows, the writer of a named pipe can send messages. A program can open the
pipe by the name of its machine, as `\\server\pipe\name`, or on that machine as
`\\.\pipe\name`. Under both names LINEIN and CHARIN read every character of a
message, in order, whatever the length of the message and however many
characters the call takes, and CHARS and LINES answer 1 for a message and take
nothing from it (Deviation 325). Under the name of the machine, ooRexx's first
read of a message longer than 4096 bytes fails with `ERROR:22`, and the 4096
bytes that it took are lost to the later reads. There CHARS and LINES answer 0
and lose the start of the message too, and on a stream opened with `NOBUFFER`
they do so for a shorter message as well.

r[bif.index.stream.counted]
On a standard output that is a file, CHAROUT's start and LINEOUT's line number
are the write position, as for any file. Where that file is open for writing
only, its lines cannot be found, and LINEOUT goes by the lines that have been
written. On the program's own standard output, each SAY and each LINEOUT with a
string is one line, whatever line ends its string holds. That is what SAY and
`.STDOUT` write, and CHAROUT and LINEOUT without a name or with the name
`STDOUT`. What a CHAROUT, a command or a stream that the program makes writes
there is no line. The line after the last one, and any later one, is where the
last one ended, also after a SEEK, and it writes over what has been written
behind that since. Any other line is the start of the file, from which the lines
are counted anew.

r[bif.index.stream.counted.seek]
A `SEEK` of the program's own standard output that names neither `READ` nor
`WRITE` has these lines counted anew, wherever it went: line 2 and any later
line are then where the last line that was written before ended. If a CHAROUT
has written to that output before, no line is known, and every line is the start
of the file until a LINEOUT has written there.

r[bif.index.stream.counted.own]
A stream that the program makes for such a standard output has the lines of its
own LINEOUTs alone. When a query of the write position's line has told the
program the line of such a stream, a later line is the stream's write position,
and it writes over what other output has been written behind that since.

r[bif.index.stream.counted.error]
On a standard error that is a file, CHAROUT's start and LINEOUT's line number
are the write position too, and all that the program writes there goes on from
there, its trace and its error reports as well. Where the lines of that file
cannot be found, each stream on it, `.STDERR` among them, has the lines of its
own LINEOUTs alone. A standard output or error that the system appends to,
as after `>>` in a shell, takes each write at its end wherever the write
position was, and the write position is behind that write then.

```rexx
p = 'spec-stderr-position.rex'
o = 'spec-stderr-position.out'
call SysFileDelete p
call SysFileDelete o
call lineout p, "call charout 'stderr', 'abcdef'"
call lineout p, "say .stderr~query('position') .stderr~query('position write')"
call lineout p, "call charout 'stderr', 'X', 2"
call lineout p, "say stream('stderr', 'c', 'query position write')"
call lineout p, "say .stderr~seek(5) .stderr~state"
call lineout p, "call charout 'stderr', 'Y'"
call lineout p, "h = .stream~new('HANDLE:2')"
call lineout p, "say h~seek('4 write') h~query('position write')"
call lineout p, "call charout 'stderr', 'Z'"
call lineout p
address system 'rexx' p '2>' o
say charin(o, 1, 9)
call charout o
call SysFileDelete p
call lineout p, "do i = 1 to 3; call lineout 'stderr', i; end"
call lineout p, "call lineout 'stderr', 'X', 5"
call lineout p, "call lineout 'stderr', 'Y', 1"
call lineout p, "call lineout 'stderr', 'Z'"
call lineout p
address system 'rexx' p '2>' o
do while lines(o) > 0
  say linein(o)
end
call lineout o
call SysFileDelete p
call SysFileDelete o
```

```output
1 7
3
5 READY
4 4
aXcZYf
Y
Z
3
X
```

```rexx
p = 'spec-stderr-append.rex'
o = 'spec-stderr-append.out'
call SysFileDelete p
call SysFileDelete o
call lineout o, 'before'
call lineout o
call lineout p, "call charout 'stderr', 'abc'"
call lineout p, "say .stderr~query('position write')"
call lineout p, "call charout 'stderr', 'X', 2"
call lineout p, "say .stderr~query('position write')"
call lineout p
address system 'rexx' p '2>>' o
do while lines(o) > 0
  say linein(o)
end
call lineout o
call SysFileDelete p
call SysFileDelete o
```

```output
11
12
before
abcX
```

r[bif.index.stream.counted.line-seek]
A `SEEK` by line of the standard output or error that is a file, through any
stream on it, answers 0 and moves no position, and the stream's state stays
`READY`: the next output goes where it would have gone without it.

```rexx
p = 'spec-stdout-line-seek.rex'
o = 'spec-stdout-line-seek.out'
call SysFileDelete p
call SysFileDelete o
call lineout p, "s = .stream~new('stdout')"
call lineout p, "s~charout('T1', 1)"
call lineout p, "say 'T2'"
call lineout p, "a = .stdout~seek('2 line') s~seek('1 write line') s~state"
call lineout p, "say 'T7'"
call lineout p, "say a"
call lineout p
address system 'rexx' p '1<>' o
do while lines(o) > 0
  say linein(o)
end
call stream o, 'c', 'close'
call SysFileDelete p
call SysFileDelete o
```

```output
T1T2
T7
0 0 READY
```

r[bif.index.stream.shared]
Where a program writes through a `HANDLE:1` stream and through another stream on
the same file, it is not specified which output comes first in the file, nor
whether one stays when the other goes back over it ([Deviation
272](r:bif.stream.deviation.272)).

r[bif.index.stream.open]
A stream builtin opens its stream when it first uses it, and the program does
no opening of its own. A file is opened for reading and for writing, each as
far as the file allows; an operation that the file does not allow has the
NOTREADY outcome that its page gives. A file that does not exist is created by
a write, and a read of it creates nothing: it finds no characters and raises
the [NOTREADY condition](r:bif.index.stream.notready). A stream just opened
has its read position at the first character and its write position after the
last, so a write adds to the data a file already holds.

```rexx
f = 'spec-streams-open.tmp'
call sysfiledelete f
say '['charin(f)']' (stream(f, 'c', 'query exists') == '')
call charout f, 'abc'
call charout f
call charout f, 'def'
say charin(f, 1, 6) (stream(f, 'c', 'query exists') \== '')
call sysfiledelete f
```

```output
[] 1
abcdef 1
```

r[bif.index.stream.positions]
A file that is open has two positions in it, counted in characters from 1:
the read position, where the next read starts, and the write position,
where the next write starts. A read moves the read position past what it
read and leaves the write position where it was; a write moves the write
position past what it wrote and leaves the read position where it was. A
start (or line number) that a call gives sets the position that the call
uses, before it reads or writes. A write at a position inside the data
replaces the characters there.

```rexx
f = 'spec-streams-pos.tmp'
call sysfiledelete f
call charout f, 'abc'
say charin(f, , 1)
call charout f, 'd'
say charin(f, , 3)
call charout f, 'XY', 2
call charout f, 'Z'
say charin(f, 1, 4)
call sysfiledelete f
```

```output
a
bcd
aXYZ
```

r[bif.index.stream.lifetime]
A stream stays open, with its positions, until the program closes it or ends.
The streams that a call of a method opened are closed when the call returns,
so what the call wrote is in the file then. What it wrote to a name that the
code which called it also has open is not specified. Every other call shares
the streams of the code that called it: an internal routine, a `::ROUTINE`, an
`INTERPRET` string, and a program run by `CALL`, by a function call or by
`::REQUIRES`. A stream that such a call opens and leaves open stays open after
it returns, with its positions, as the third example shows.
[CHAROUT given only a name](r:bif.charout.close) closes a stream; the pages of
the other stream builtins name their forms. The next use of a closed name
opens the stream again: the read position is at the start and the write
position at the end of the data, and the characters written before the close
are in the file. A standard stream is closed in the same way, by
[`CLOSE`](r:bif.stream.close) and by CHAROUT or LINEOUT given neither a string
nor a start or line: its state is then `UNKNOWN`, and the next stream builtin
that reads from it, writes to it, counts what is left in it (CHARS or LINES)
or opens it opens it again on the same input or output, so that later reads
and writes carry on, as the fourth example shows. On the standard input ooRexx
differs, as [Deviation 98](r:bif.index.stream.lifetime.deviation.98) says.

```rexx
f = 'spec-streams-life.tmp'
call sysfiledelete f
call charout f, 'abc'
say charin(f, , 2) charin(f)
call charout f
say charin(f)
call charout f, 'd'
call charout f
say charin(f, 1, 9)
call sysfiledelete f
```

```output
ab c
a
abcd
```

```rexx
f = 'spec-streams-method.tmp'
call sysfiledelete f
.spec_writer~new~w(f)
say 'size after call' stream(f, 'C', 'QUERY SIZE')
call sysfiledelete f
::class spec_writer
::method w
  use arg f
  call lineout f, 'from method'
```

```output
size after call 12
```

```rexx
f = 'spec-streams-called.tmp'
p = 'specstreamscallee.rex'
call sysfiledelete f
call sysfiledelete p
call lineout p, 'use arg f; call charout f, "abc"; say charin(f, 1, 1)'
call lineout p
call specstreamscallee f
say stream(f, 'S') charin(f)
call charout f, 'd'
say charin(f, 1, 9)
call sysfiledelete f
call sysfiledelete p
```

```output
a
READY b
abcd
```

```rexx
say 'one'
call charout
say charout('STDOUT') lineout('stdout:') charout('') lineout()
call lineout 'stdout'
call charout 'stderr'
say 'two'
```

```output
one
0 0 0 0
two
```

r[bif.index.stream.lifetime.deviation.98]
A close of the standard input is a logical one, as for a file: the [lifetime
rule](r:bif.index.stream.lifetime) holds for it too. A call of CHAROUT or
LINEOUT that gives neither a string nor a start or line, and the name of the
standard input, writes nothing, answers 0, raises no NOTREADY and closes the
stream. In ooRexx, the same call of CHAROUT answers 0 and that of LINEOUT 1,
the state is then `ERROR`, and NOTREADY is raised. A `CLOSE` of the standard
input has the same outcome on both until the program first reads from it;
after a read, ooRexx can lose the input that the program had not read yet.

```rexx
call on notready name nr
say charout('STDIN') lineout('stdin:') stream('STDIN')
exit
nr: say 'notready'
return
```

```output
0 0 UNKNOWN
```

r[bif.index.stream.notready]
A call that cannot read, or write, as many characters as it was asked to
raises the NOTREADY condition. That happens at the end of the data, when the
stream cannot be opened, and when a write fails. `condition('D')` in a trap
for it is the name of the stream, and `condition('C')` is `NOTREADY`. For a
file the name is the spelling that the first call to name the stream gave. A
later call that names the same file in another way, such as `./x` for `x` or
an absolute path, gets that spelling again, until a `CLOSE` ends the stream.
For the standard input it is `STDIN`, whatever the spelling of the name in the
call and also when the call gave none. The condition is not an error: when it
is not trapped, or after a [`CALL ON`](r:cond.notready.call) trap returns, the
call goes on and answers what its page says. A trap by
[`SIGNAL ON NOTREADY`](r:cond.notready.signal) abandons the clause that raised
it, like any other condition. Reading the standard output or the standard
error by name, with CHARIN or LINEIN and a count that is not 0, is a read the
stream does not allow, whatever the stream is connected to, and raises
NOTREADY too (see [Deviation 99](r:bif.index.stream.notready.deviation.99));
`condition('D')` is `STDOUT` or `STDERR`, whatever the spelling of the name,
with or without the colon. CHARS and LINES of them raise nothing and answer 0.

```rexx
f = 'spec-streams-nr.tmp'
call sysfiledelete f
call charout f, 'ab'
call charout f
x = charin(f, 1, 5)
say '[' || x || ']'
signal on notready name trapped
x = charin(f)
say 'not reached'
trapped: say condition('c') condition('d') x
call on notready name std
x = charin('Stdin:')
x = linein()
call sysfiledelete f
exit
std: say condition('d')
return
```

```output
[ab]
NOTREADY spec-streams-nr.tmp ab
STDIN
STDIN
```

```rexx
call on notready name h
f = 'spec-streams-nr2.tmp'
x = linein('./'f, 1, 1)
x = linein(f, 1, 1)
x = linein(directory()'/'f, 1, 1)
call stream f, 'C', 'CLOSE'
x = linein(f, 1, 1)
x = linein('./'f, 1, 1)
exit
h: say condition('d')
return
```

```output
./spec-streams-nr2.tmp
./spec-streams-nr2.tmp
./spec-streams-nr2.tmp
spec-streams-nr2.tmp
spec-streams-nr2.tmp
```

```rexx
call on notready name std
x = charin('stdout')
x = linein('Stderr:')
say chars('stdout') lines('stderr')
exit
std: say condition('c') condition('d')
return
```

```output
NOTREADY STDOUT
NOTREADY STDERR
0 0
```

r[bif.index.stream.notready.deviation.99]
A read of the standard output or the standard error reads nothing and raises
NOTREADY whatever the stream is connected to, a file that is open for reading
as well as for writing included. ooRexx reads from such a stream when it is
open for reading, and answers the characters it finds there.

```rexx
call on notready name std
say '[' || charin('Stdout', , 2) || ']'
say '[' || linein('stderr:') || ']'
exit
std: say condition('d')
return
```

```output alike
[]
STDOUT
[]
STDERR
```

r[bif.index.stream.line-end]
A line of a stream ends at the first line feed (`'0a'x`) after its start.
When the character before that line feed is a carriage return (`'0d'x`), the
carriage return belongs to the line end as well. The line end is not part of
the line. Every other character is part of the line, a carriage return
included when no line feed follows it directly. The last line of a stream
may have no line end. Everything that counts the characters of a stream
counts a line end as the one or two characters it is.

```rexx
f = 'spec-streams-eol.tmp'
call sysfiledelete f
call charout f, 'a' || '0a'x || 'b' || '0d0a'x || 'c' || '0d'x || 'd' || '0d0d0a'x || 'e'
call charout f
say chars(f)
do 4
  say c2x(linein(f))
end
say chars(f)
call sysfiledelete f
```

```output
12
61
62
630D640D
65
0
```

r[bif.index.stream.args]
A start, a count and a line number are [whole-number
arguments](r:conv.whole.form) with the [value](r:bif.index.stream.value) that
the next rule gives; they are not checked as the position and length arguments
of [the String methods](r:conv.method) are. The count of arguments is checked
by the [call rules](r:bif.index.call.count). The form and the value of such an
argument raise `SYNTAX 40.12`, a count that is negative raises `SYNTAX 40.13`,
a count that the builtin's page does not allow raises the error that page
names, and a [start](r:bif.index.stream.start) or line number that is below 1
raises `SYNTAX 40.14`. These checks are made before the stream is looked at,
so a stream that cannot be opened does not hide them. A call that fails more
than one of these checks raises the error of one of them, as [the precedence
rule](r:conv.error.precedence) says.

```rexx
f = 'spec-streams-args.tmp'
call charout f, 'abc'
signal on syntax name a
say charin(f, 1, 'x')
a: say condition('o')~code
signal on syntax name b
say charin(f, 0, -1)
b: say wordpos(condition('o')~code, '40.13 40.14') > 0
signal on syntax name c
say charin(f, 0, 1)
c: say condition('o')~code
signal on syntax name d
say charin(f, 1, -1)
d: say condition('o')~code
call charout f
call sysfiledelete f
```

```output
40.12
1
40.14
40.13
```

r[bif.index.stream.value]
The value of a start, a count or a line number is its number rounded to 20
significant digits; when the first digit dropped is 5 or more, the magnitude
rounds up, otherwise down. The caller's NUMERIC DIGITS setting plays no part.
If the rounded value has a fractional part other than zero, or is more than
2\*\*63 - 1, which is 9223372036854775807, or is less than -2\*\*63, which is
-9223372036854775808, the argument raises `SYNTAX 40.12`; otherwise its value
is that integer. This is not the rule of
[the conventions](r:conv.whole.digits), which rounds to 18 digits and refuses
10\*\*18 and more.

```rexx
f = 'spec-streams-value.tmp'
call sysfiledelete f
call charout f, 'abc'
call charout f
n = 0
call on notready name nr
x = charin(f, 1000000000000000000, 1)
say '[' || x || ']' n
x = charin(f, 9223372036854775807, 1)
say '[' || x || ']' n
numeric digits 3
say charin(f, '1.99999999999999999999', 1) charin(f, '3.00000000000000000004', 1)
signal on syntax name a
say charin(f, 9223372036854775808, 1)
a: say condition('o')~code
signal on syntax name b
say charin(f, '2.0000000000000000001', 1)
b: say condition('o')~code
signal on syntax name c
say charin(f, 1, '1.00000000000000000005')
c: say condition('o')~code
call sysfiledelete f
exit
nr: n = n + 1
return
```

```output
[] 1
[] 2
b c
40.12
40.12
40.12
```

r[bif.index.stream.start]
A start, or line number, below 1 raises `SYNTAX 40.14`, and `-0` is 0. It is
checked before the stream is opened, so a stream that cannot be opened raises
it too.

```rexx
f = 'spec-streams-start.tmp'
call sysfiledelete f
call charout f, 'abc'
signal on syntax name a
say charin(f, '-0', 1)
a: say condition('o')~code
signal on syntax name b
say charout(f, 'x', 0)
b: say condition('o')~code
signal on syntax name c
say charin('spec-no-dir/x', 0)
c: say condition('o')~code
call charout f
call sysfiledelete f
```

```output
40.14
40.14
40.14
```
