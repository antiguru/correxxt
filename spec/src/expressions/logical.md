---
element: "Logical operators"
kind: concept
ansi: "7.4.2, 7.4.8, 7.4.9"
rexxref: "General Concepts > Terms, Expressions, and Operators > Operators > Logical"
---

# Logical operators

The logical operators combine the values `0` and `1`, which are the values
that a comparison answers and that [`IF`](r:instr.if.value) and
[`WHILE`](r:instr.do.while) test for. There are three infix operators, `&`,
`|` and `&&`, and one prefix operator, `\`. They work on strings, and a string
is a logical value only when it is exactly `0` or exactly `1`. This page gives
their truth tables, the error for any other operand, and the order in which
their operands are evaluated and checked.

## Operators

r[expr.logical.operators]
The operator `&` is true when both operands are `1`, the operator `|` is true
when at least one is, and `&&` is true when exactly one is. The prefix `\` is
true when its operand is `0`. Each answers the string `1` or `0`. The three
infix operators rank in [two levels](r:expr.index.precedence), `&` above `|`
and `&&`, and `|` and `&&` share one level.

```rexx
say '& ' (0 & 0) (0 & 1) (1 & 0) (1 & 1)
say '| ' (0 | 0) (0 | 1) (1 | 0) (1 | 1)
say '&&' (0 && 0) (0 && 1) (1 && 0) (1 && 1)
say '\ ' (\ 0) (\ 1) (\ \ 1)
say (1 | 1 & 0) ((1 | 1) & 0) (1 && 1 | 1) (1 | 1 && 1)
```

```output
&  0 0 0 1
|  0 1 1 1
&& 0 1 1 0
\  1 0 1
1 0 1 0
```

r[expr.logical.value]
An operand of a logical operator must be a string that is exactly `0` or
exactly `1`, with no other characters in it. Any other operand raises
`SYNTAX 34.901`, and the check does not take the number form into account:
`01`, `1.0`, `+1`, `1e0`, `0e0`, a string with a blank before or after the
digit, the null string and every other number and text are refused. The
results of comparisons and of the logical operators are logical values, and so
is the value of an arithmetic operator when it comes out as `0` or `1`.

```rexx
call try '1 & 1'
call try '1 & 2'
call try '"01" | 0'
call try '"1.0" | 0'
call try '" 1" & 1'
call try '"" | 1'
call try '"a" && 1'
call try '\ 2'
call try '\ "0.0"'
call try '(1 - 1) | (3 - 2)'
call try '(1.0 - 1) | (1.0 - 0.0)'
call try '(2 > 1) & (0 = 0.0)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
1 & 1 => 1
1 & 2 => 34.901
"01" | 0 => 34.901
"1.0" | 0 => 34.901
" 1" & 1 => 34.901
"" | 1 => 34.901
"a" && 1 => 34.901
\ 2 => 34.901
\ "0.0" => 34.901
(1 - 1) | (3 - 2) => 1
(1.0 - 1) | (1.0 - 0.0) => 34.901
(2 > 1) & (0 = 0.0) => 1
```

## Evaluation

r[expr.logical.order]
Both operands of `&`, `|` and `&&` are evaluated, from left to right, before
either is checked, so no operator stops early. A function call in the right
operand runs even when the left operand has already decided the answer, and an
error in the right operand is raised before a left operand that is not a
logical value is found out. Two bad operands raise the same error as one, so
the order in which they are checked is not specified.

```rexx
say (0 & f(1)) (1 | f(2)) (1 && f(3))
call try '"x" & 1/0'
call try '"x" & f(4)'
call try '"x" | "y"'
call try '1 | "y"'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
f: say 'f' arg(1); return arg(1) > 0
```

```output
f 1
f 2
f 3
0 1 0
"x" & 1/0 => 42.3
f 4
"x" & f(4) => 34.901
"x" | "y" => 34.901
1 | "y" => 34.901
```

r[expr.logical.prefix]
The prefix `\` takes the one term after it, as [the prefix
rule](r:expr.index.prefix) says, so `\ 1 = 1` is `(\ 1) = 1`, and a comparison
to be negated is put in parentheses. A `\` with no term after it raises
`SYNTAX 35.901`. The character is an operator only in front of a term or as
the first character of a comparison operator, so an infix `\` such as in
`1 \ 1` raises `SYNTAX 35.1`. The sign may be written `'AA'x` or `'AC'x`, as
[the not rule](r:lex.operators.not) says. Both errors are found when the
program is read, so a program file with one of them [exits with `256` minus
the error number](r:lex.index.read-first) before it runs a clause, and the
text of an [INTERPRET instruction](r:instr.interpret.whole) raises them as
ordinary conditions.

```rexx
say (\ 1 = 1) (\ (1 = 1)) (\ 0 > 1) (\ \ 0 = 0)
call try 'say \'
call try 'say 1 \ 1'
exit
try:
  signal on syntax name bad
  interpret arg(1)
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
0 0 0 1
say \ => 35.901
say 1 \ 1 => 35.1
```

```rexx
say 'not reached'
say \
```

```output rc=221
```

```rexx
say 'not reached'
say 1 \ 1
```

```output rc=221
```

r[expr.logical.object]
A logical operator is a message to its left operand, as [the operator
rule](r:expr.messages.operator) says, so an object on the left that does not
define it raises `SYNTAX 97.1`, and a string on the left checks the string
that [the conversion rule](r:conv.string.object) makes of the right operand as
a logical value. A right operand that is an object is therefore refused with
`34.901` unless that string is `0` or `1`.

```rexx
call try '.nil & 1'
call try '1 | .nil'
call try '\ .nil'
call try '1 & .one~new'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class one
::method makestring
  return '1'
```

```output
.nil & 1 => 97.1
1 | .nil => 34.901
\ .nil => 97.1
1 & .one~new => 1
```

## Answers used as truth values

r[expr.logical.truth]
An answer to a message that an instruction or a built-in method uses as a truth
value is read as [the value of an IF](r:instr.if.value) is read. An answer that
is not a string counts as the string that [the conversion
rule](r:conv.string.object) makes of it, an instance of a subclass of `String`
counts as its own characters, and that string must be exactly `0` or exactly
`1`, as [the value rule](r:expr.logical.value) says. Any other answer raises
`SYNTAX 34`, with the minor code that the rule of the instruction or method
names. The `.true` object, the string `1` and an object that converts to `1` are
therefore read alike, and `' 1'`, `'1.0'`, `.nil` and a plain object are refused
alike. The rules that read an answer this way include IF, WHEN, the `WHILE` and
`UNTIL` of a loop, `GUARD ... WHEN`, the `==` that `SELECT CASE` and a CATCH
code send, the `available` of `DO ... OVER`, a security manager's answer, the
lookups of a collection by `==`, and what a collection operation asks its
argument with `isA` or the receiver with `hasIndex`. A message that answers
nothing is not a truth value either: wherever its answer is read so, it raises
`SYNTAX 91.999`, as it does where an IF reads it. The logical operators do not
read their left operand this way: an operator is a message to its left operand,
as [the object rule](r:expr.logical.object) says, so an object there is sent the
operator, and one that does not define it raises `SYNTAX 97.1`.

```rexx
answers = .array~of(.true, '1', '0', ' 1', '1.0', .nil, .one~new)
do a over answers
  .local~answer = a
  say left('['a~string']', 16) iftest() itemtest()
end
exit
iftest: procedure
  signal on syntax name ifbad
  if .liar~new == 1 then return 'IF:1'
  return 'IF:0'
ifbad: return 'IF:'condition('o')~code
itemtest: procedure
  signal on syntax name itembad
  return 'hasItem:'.array~of(1)~hasItem(.liar~new)
itembad: return 'hasItem:'condition('o')~code
::class liar
::method '=='
  return .local~answer
::class one
::method makestring
  return 1
```

```output
[1]              IF:1 hasItem:1
[1]              IF:1 hasItem:1
[0]              IF:0 hasItem:0
[ 1]             IF:34.1 hasItem:34.901
[1.0]            IF:34.1 hasItem:34.901
[The NIL object] IF:34.1 hasItem:34.901
[an ONE]         IF:1 hasItem:1
```

```rexx
.local~o = .silent~new('a')
s.k = 'a'
r = .relation~new~~put('a', 'k')
do lookup over ".array~of('a')~index(.o)", ".list~of('a')~hasItem(.o)", -
    ".table~new~~put('x', 'a')~hasIndex(.o)", ".bag~of('a')~allAt(.o)", -
    ".directory~new~~put('a', 'k')~index(.o)", "s.~hasItem(.o)", -
    "r~removeItem(.o, 'k')", ".array~of(.o)~hasItem('a')"
  call try lookup
end
exit
try: procedure expose s. r
  signal on syntax name bad
  interpret 'x =' arg(1)
  say arg(1) '=>' x
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class silent subclass string
::method '=='
  return
```

```output
.array~of('a')~index(.o) => 91.999
.list~of('a')~hasItem(.o) => 91.999
.table~new~~put('x', 'a')~hasIndex(.o) => 91.999
.bag~of('a')~allAt(.o) => 91.999
.directory~new~~put('a', 'k')~index(.o) => 91.999
s.~hasItem(.o) => 91.999
r~removeItem(.o, 'k') => 91.999
.array~of(.o)~hasItem('a') => 0
```
