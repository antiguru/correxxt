---
element: "Numeric comparison"
kind: concept
ansi: "7.4.7, 7.4.10"
rexxref: "Numbers and Arithmetic > Numeric Comparisons"
deviations: [53, 175]
---

# Numeric comparison

A comparison operator compares two values, and the language has two ways to do
it: as numbers or as text. This page says when the operator compares numbers,
how two numbers compare under NUMERIC DIGITS and NUMERIC FUZZ, and which
condition a comparison can raise. What the operators are called and how text
is compared, with its blank padding and its order of characters, belongs to
[the expressions chapter](../expressions/comparison.md).

## Numbers or text

r[num.comparison.when]
A normal comparison, which is `=`, `<`, `>` and the operators made from them
and from `\`, compares its operands as numbers when both are
[numbers](r:num.index.form) and as text when either is not. A string whose
exponent is out of [range](r:num.limits.not-number) is not a number, so it
compares as text. A strict comparison, which is `==`, `<<`, `>>` and the
operators made from them, always compares as text, so it tells two numbers of
equal value apart when their written forms differ. No comparison raises an
error for a string that is not a number.

```rexx
say (1 = 1.0) (1 == 1.0) ('1e2' = 100) ('1e2' == 100) (' 7 ' = 7) (' 7 ' == 7)
say ('10' < '9') ('10' << '9') ('10' < '9a') ('10' < 'x') (1 = 'x') ('' = 0)
say ('1e1000000000' < '2') (1e5 < 2) ('0x10' = 16) ('1,000' = 1000)
```

```output
1 0 1 0 1 0
0 1 1 1 0 0
1 0 0 0
```

## Comparing two numbers

r[num.comparison.numeric]
Two numbers compare as the sign of their difference. The difference is the one
that [the rule for `-`](r:num.arithmetic.addsub) gives, calculated at NUMERIC
DIGITS minus NUMERIC FUZZ digits, and the numbers are equal when it is zero,
the first is the lesser when it is negative and the greater when it is
positive. So the numbers are equal when that difference vanishes in the
rounding, which tolerates a small difference in the digits beyond the
precision, counted from the higher first digit of the two, and the values need
not be exactly equal. Zero is equal to zero in any form, and no number is equal
to zero except zero, however small it is.

```rexx
say (1.000000001 = 1) (1.00000001 = 1) (1 < 1.00000001) (1 > 1.000000001)
say (123456789 = 123456790) (1234567890 = 1234567891),
    (1234567890 = 1234567895)
say (0 = -0) (0 = 0.00) (0 < 1e-999999999) (1e-999999999 = 0)
say (9e999999999 > -9e999999999) (9e999999999 = -9e999999999)
numeric digits 3
say (1234 = 1233) (1234 < 1233) (1234 <= 1233) (1234 \= 1233) (1234 == 1233)
say (1234 = 1240) (1234 = 1250) (1234 < 1250) (1234 < 1260)
say (1000 = 1004) (1000 = 1005) (100 = 100.4) (100 = 100.5),
    (0.001234 = 0.001233)
```

```output
1 0 1 0
0 1 0
1 1 1 0
1 0
1 0 1 0 0
0 0 1 1
1 0 1 0 1
```

r[num.comparison.range]
A comparison of two numbers raises `SYNTAX 42.901` in two cases, whichever
operator it has and whichever side a number stands on. In both, the numbers
have the same sign, neither is zero, and the larger is the one farther from
zero. In the first case, the first digit of the smaller number stands more than
NUMERIC DIGITS minus NUMERIC FUZZ places below the first digit of the larger,
and the larger, [rounded](r:bif.index.num.round) to NUMERIC DIGITS digits, is
[above the range](r:num.limits.overflow); NUMERIC FUZZ plays no part in that
rounding. In the second case, the first digits are no farther apart than that,
and the difference that [the comparison rule](r:num.comparison.numeric) takes
is above the range. No other comparison raises an error for the range: not one
of numbers with different signs, not one with zero, not one at the lower end of
the range, and neither a comparison of text nor a strict comparison.

```rexx
numeric digits 1
say (9.4e999999999 > 1) (9.9e999999999 > -1) (9.9e999999999 > 0),
    (9.9e999999999 = 9.9e999999999) (9.9e999999999 > 9.4e999999999)
say (9.9e999999999 == 1) (9.9e999999999 >> 1) (9.9e999999999 > 'x')
call compare 1, 0, '9.9e999999999', 1
call compare 1, 0, '-9.9e999999999', -1
call compare 3, 1, '9.99e999999999', 1
call compare 3, 1, '9.999e999999999', 1
call compare 2, 1, '9.9e999999999', '1e999999998'
call compare 2, 1, '9.9e999999999', '9e999999998'
call compare 2, 1, '9.9e999999999', '1e999999997'
call compare 9, 0, '1e-999999999', '2e-999999999'
exit
compare: procedure
  parse arg digits, fuzz, a, b
  numeric digits digits
  numeric fuzz fuzz
  signal on syntax
  say digits fuzz a b':' (a > b) (a < b)
  return
syntax:
  say digits fuzz a b':' condition('o')~code
  return
```

```output
1 1 1 1 1
0 1 0
1 0 9.9e999999999 1: 42.901
1 0 -9.9e999999999 -1: 42.901
3 1 9.99e999999999 1: 1 0
3 1 9.999e999999999 1: 42.901
2 1 9.9e999999999 1e999999998: 42.901
2 1 9.9e999999999 9e999999998: 1 0
2 1 9.9e999999999 1e999999997: 1 0
9 0 1e-999999999 2e-999999999: 0 1
```

## Fuzz

r[num.comparison.fuzz]
NUMERIC FUZZ widens the tolerance of [the comparison
rule](r:num.comparison.numeric): each unit of it lets a difference ten times
as large vanish in the rounding. It acts on comparisons alone: arithmetic
still works at NUMERIC DIGITS. Equality under a fuzz is not transitive, since
each pair is judged by the difference of the two and not through a third
number. The builtins that pick one of several numbers use [the same
test](r:bif.index.num.pick), and a strict comparison is unaffected because it
compares text.

```rexx
numeric digits 3
numeric fuzz 1
say (100 = 104) (100 = 105) (100 = 99) (1.00 = 1.04) (1.00 = 1.05)
say (100 < 104) (100 <= 104) (100 > 104) (100 >= 104) (100 == 104)
say (1000 = 1049) (1000 = 1050) (104 = 108) (100 = 108)
say (1.00 + 0.04) max(1.00, 1.04) (1.00 = 1.04)
numeric fuzz 0
say (100 = 104) (1.00 = 1.04)
```

```output
1 0 1 1 0
0 1 0 1 0
1 0 1 0
1.04 1.00 1
0 0
```

## Lost digits

r[num.comparison.lostdigits]
When a normal comparison compares two numbers, an operand with more digits than
NUMERIC DIGITS minus NUMERIC FUZZ raises the
[LOSTDIGITS](r:cond.lostdigits.information) condition. The digits are counted
as [the arithmetic rule](r:num.arithmetic.lostdigits) counts them, and when
both operands have too many, which of them the condition is raised for is
unspecified, as [the precedence rule](r:conv.error.precedence) says. A strict
comparison raises nothing, and neither does a comparison of text. When the
condition is not trapped the comparison goes on and gives its answer.

```rexx
numeric digits 3
signal on lostdigits name a
say 1234 = 1
a: say condition('c') condition('d')
numeric fuzz 1
signal on lostdigits name b
say 123 = 124
b: say condition('d')
signal on lostdigits name c
say 12 = 12
say (123 == 123) ('1234x' = '1234') (1234 < 'x')
c: say 'done'
```

```output
LOSTDIGITS 1234
123
1
1 0 1
done
```

## Deviations

r[num.comparison.deviation.53]
A comparison of two numbers under a NUMERIC FUZZ above zero checks both
operands for LOSTDIGITS whatever their signs and whether or not one of them is
zero. ooRexx does not check when the signs differ or when an operand is zero,
and answers the comparison. It checks every pair when NUMERIC FUZZ is 0.

```rexx
numeric digits 3
numeric fuzz 1
signal on lostdigits name a
say 123 = 0
a: say condition('d')
signal on lostdigits name b
say 123 > -1
b: say condition('d')
```

```output
123
123
```

r[num.comparison.deviation.175]
A numeric comparison counts the digits of an operand that an earlier operation
produced as [the arithmetic rule](r:num.arithmetic.deviation.175) does: those
of the number it is written as, its trailing zeros included (Deviation
175). ooRexx counts the significant digits of the form it
keeps, so below it answers `1` to both comparisons. A strict comparison
compares the strings and counts no digits, on both.

```rexx
numeric digits 20
v = '1E3' + 0
numeric digits 3
signal on lostdigits name a
say v > 5
a: say 'LOSTDIGITS' condition('D')
signal on lostdigits name b
say v = 1E3
b: say 'LOSTDIGITS' condition('D')
say v >> 5
```

```output
LOSTDIGITS 1000
LOSTDIGITS 1000
0
```
