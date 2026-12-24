---
element: "NOSTRING"
kind: concept
rexxref: "Conditions and Condition Traps; Conditions and Condition Traps > Condition Information > Descriptive Strings; Conditions and Condition Traps > Condition Information > Additional Object Information; Conditions and Condition Traps > Action Taken when a Condition Is Trapped"
---

# NOSTRING

NOSTRING is the condition of needing the string value of an object that does
not provide one. Most values a program handles are strings or answer as
strings, and the interpreter converts them without notice. An object of a
class that has no way to give a string is different: Rexx can still print it
or join it to text, but it first tells the program, so that a program that
trusts its values to be text can stop at the point where one is not. This page
specifies which uses of an object raise NOSTRING, what the condition holds,
which traps answer it and what a clause does when nothing does.

## When it is raised

r[cond.nostring.raise]
NOSTRING is raised when a clause needs the string value of an object that is
not a string, and [`request`](r:class.object.request) with the argument
`STRING`, sent to the object, answers no string: an object with no
`MAKESTRING` method does so, and so does one whose `MAKESTRING` or own
`request` answers `.nil` or another object that is not a string, whatever its
`STRING` method answers. An object whose `request` is private, or whose
`MAKESTRING` or `STRING` method is private and would be sent, raises no
NOSTRING at the uses listed below: the message is refused, as [the
conventions](r:conv.string.object) say for builtin arguments, and the clause
raises `SYNTAX 97.2`. A string, a number and an instance of a subclass of
`String` never raise it, and neither does an object whose `request` answers a
string, as `Object` does with the answer of `MAKESTRING`. The uses that raise
it include the three concatenation operators (the explicit `||`, the abuttal
and the blank), the operand of SAY, the source of `PARSE VALUE`, the text that
INTERPRET runs, an operand of an arithmetic or comparison operator whose left
operand is a string, the tail of a compound variable, and an argument of a
builtin function that is to be a string. A function of a library that follows
[the native call rule](r:bif.index.call.native) raises `SYNTAX 88.909` for it
instead. Sending the message `STRING` to the object raises nothing, because the
object is then not converted. Which other positions convert, such as the
arguments of method calls, is not specified. What a builtin does with such an
argument when no trap answers is [the object rule of the
conventions](r:conv.string.object). The [comparison rule](r:expr.comparison.stem)
also describes the NOSTRING condition for a right operand that is an instance
of `Stem` itself. The table below has one row for each
object and one column for each of six uses, `N` where NOSTRING is raised and
`-` where it is not.

```rexx
objs = .array~of(.object~new, .made~new, .string.sub~new('xy'), 42)
say 'cols: || abuttal blank ~string parse upper'
do k = 1 to 4
  line = k
  do j = 1 to 6
    line = line probe(j, objs[k])
  end
  say line
end
exit
::routine probe
  use arg j, o
  signal on nostring name n
  select
    when j = 1 then x = 'a' || o
    when j = 2 then x = 'a'o
    when j = 3 then x = 'a' o
    when j = 4 then x = o~string~length
    when j = 5 then parse value o with x .
    when j = 6 then x = upper(o)
  end
  return '-'
n: return 'N'
::class made
::method makestring
  return 'made'
::class string.sub subclass string
```

```output
cols: || abuttal blank ~string parse upper
1 N N N - N N
2 - - - - - -
3 - - - - - -
4 - - - - - -
```

> **Note.** The next program tries the other positions and the private
> methods. A comparison or an arithmetic operator with the object on its left
> is a message to the object, so the operands here stand to the right of a
> string.

```rexx
do j = 1 to 8
  say probe(j)
end
exit
::routine probe
  use arg j
  signal on syntax name s
  signal on nostring name n
  select
    when j = 1 then x = 1 + .object~new
    when j = 2 then x = ('a' = .object~new)
    when j = 3 then do; t = .object~new; a.t = 5; end
    when j = 4 then x = 'a' || .ps~new
    when j = 5 then x = 'a' || .pm~new
    when j = 6 then x = sysfileexists(.object~new)
    when j = 7 then parse value .ps~new with x .
    when j = 8 then do; t = .pm~new; a.t = 5; end
  end
  return j 'nothing'
n: return j 'NOSTRING'
s: return j 'SYNTAX' condition('o')~code
::class ps
::method string private
  return 'x'
::class pm
::method makestring private
  return 'x'
```

```output
1 NOSTRING
2 NOSTRING
3 NOSTRING
4 SYNTAX 97.2
5 SYNTAX 97.2
6 SYNTAX 88.909
7 SYNTAX 97.2
8 SYNTAX 97.2
```

> **Note.** The last program gives objects their own `request`: one that
> answers `.nil`, one that answers a string and one that answers another
> object. The columns are `||`, the length of `~string`, and `upper`; `N` and
> the description show a raised NOSTRING.

```rexx
objs = .array~of(.rn~new, .rs~new, .ro~new)
do k = 1 to 3
  line = k
  do j = 1 to 3
    line = line probe(j, objs[k])
  end
  say line
end
exit
::routine probe
  use arg j, o
  signal on nostring name n
  select
    when j = 1 then x = 'a' || o
    when j = 2 then x = o~string~length
    when j = 3 then x = upper(o)
  end
  return '-'
n: return 'N' condition('d')
::class rn
::method request
  return .nil
::method string
  return 'told'
::class rs
::method request
  return 'x'
::class ro
::method request
  return .object~new
::method string
  return 'told'
```

```output
1 N told - N told
2 - - -
3 N told - N told
```

r[cond.nostring.information]
The description of a NOSTRING condition is the text that the [`STRING`
method](r:class.object.string) of the object answers when that is a string,
and its `ADDITIONAL` entry is the object. When the answer is an object that is
not a string but has a string value, such as an array, the description is that
value. When the answer has no string value, the description is the default
string value of the object, as [the answer rule](r:conv.string.answer) says.
The condition object has the
entries that every condition has, `ADDITIONAL` and `POSITION`, and neither
`RC` nor `CODE`, as [the entries rule](r:cond.information.object) lists them.
The text is the one that the object would have as its string value when no
trap answers, as [the untrapped rule](r:cond.nostring.untrapped) says.

```rexx
signal on nostring name n
say 'start'
say .object~new
say 'not reached'
n: say 'say:' condition('c') '['condition('d')']' sigl
signal on nostring name n2
interpret .object~new
n2: say 'interpret:' condition('c') '['condition('d')']'
o = condition('o')
say o~hasindex('ADDITIONAL') o~hasindex('POSITION') o~hasindex('CODE'),
    o~hasindex('RC') o~additional~class
signal on nostring name n3
x = 'a' || .plain~new
n3: say 'plain:' '['condition('d')']'
signal on nostring name n4
x = 'a' || .told~new
n4: say 'told:' '['condition('d')']' condition('o')~additional~class
signal on nostring name n5
x = 'a' || .badmake~new
n5: say 'badmake:' '['condition('d')']' condition('o')~additional~class
signal on nostring name n6
x = 'a' || .arr~new
n6: say 'arr:' '['condition('d')']' condition('o')~additional~class
::class plain
::class told
::method string
  return 'told text'
::class badmake
::method makestring
  return .nil
::method string
  return 'bad text'
::class arr
::method string
  return .array~of('arr text')
```

```output
start
say: NOSTRING [an Object] 3
interpret: NOSTRING [an Object]
1 1 0 0 The Object class
plain: [a PLAIN]
told: [told text] The TOLD class
badmake: [bad text] The BADMAKE class
arr: [arr text] The ARR class
```

## Which traps answer it

r[cond.nostring.trap]
NOSTRING is answered by SIGNAL ON NOSTRING and by SIGNAL ON ANY, and by no
CALL trap: CALL ON NOSTRING is `SYNTAX 25.1`, as [the CALL
rule](r:instr.call.on) says, and a CALL ON ANY trap does not see it, as [the
choice rule](r:cond.traps.choice) says. A SIGNAL trap ends the clause that
needed the string, so the clause makes none of its changes, and sets `SIGL` to
the line of that clause. The condition is raised in the code that needed the
string and goes no further, so the trap of a caller does not answer a NOSTRING
that a routine raised, as [the propagation
rule](r:cond.information.propagate.only) says.

```rexx
signal on syntax name s
interpret 'call on nostring name h'
s: say condition('c') condition('o')~code
call on any name h
x = 'kept'
signal on nostring name n
x = 'a' || .object~new
say 'not reached'
n: say 'trapped' x condition('c') sigl
signal on any name a
y = 'a' || .object~new
a: say 'ANY' condition('c') '['y']'
signal on nostring name main
call r
say 'back from r'
exit
main: say 'main trap'
h: say 'not called'
  return
::routine r
  z = 'a' || .object~new
  say 'in r' z
```

```output
SYNTAX 25.1
trapped kept NOSTRING 7
ANY NOSTRING [Y]
in r aan Object
back from r
```

## When nothing traps it

r[cond.nostring.untrapped]
A NOSTRING that neither its own trap nor the ANY trap answers is ignored, as
[the untrapped rule](r:cond.index.untrapped) says: the clause goes on and uses
as the string value of the object the text that its `STRING` method answers
when that is a string, and the string value of that answer when it is another
object that has one, such as an array, and the default string value of the
object when the answer has none ([the answer rule](r:conv.string.answer)). The
[::OPTIONS](r:dir.options.condition) directive can turn an untrapped NOSTRING
into a SYNTAX condition, and its rule specifies that.

```rexx
say 'a' || .plain~new
say 'b' || .told~new
say .badmake~new
say length(.told~new) 'c' .told~new
say 'd' || .arr~new
::class plain
::class told
::method string
  return 'told text'
::class badmake
::method makestring
  return .nil
::method string
  return 'bad text'
::class arr
::method string
  return .array~of('arr text')
```

```output
aa PLAIN
btold text
bad text
9 c told text
darr text
```

r[cond.nostring.stem]
A stem has no string value of its own. A stem variable's value or a `Stem`
object in a position that needs a string offers NOSTRING with the stem as
`ADDITIONAL`. Its description, and the text used where NOSTRING is not
trapped, is the stem's string representation: a string default itself, the
name of a default that is any other object, and the stem's own name where it
has no default. [Parsing](r:instr.parse.stem) states the same for a stem that
is the source of PARSE.

```rexx
signal on nostring name n1
t.1 = 'element'
say 'a' || t.
n1: say 'NOSTRING' '['condition('d')']' condition('o')~additional~class
signal on nostring name n2
u. = 'dflt'
say length(u.)
n2: say 'NOSTRING' '['condition('d')']'
signal on nostring name n3
v. = .plain~new
parse var v. w
n3: say 'NOSTRING' '['condition('d')']'
exit
::class plain
```

```output
NOSTRING [T.] The Stem class
NOSTRING [dflt]
NOSTRING [a PLAIN]
```

> **Note.** Where NOSTRING is not trapped, a stem whose default is an Array
> reads as the Array's name, not as its items.

```rexx
s. = .array~of(1)
say s.
x = s.
say length(x) 'x' x
say s.~string
```

```output
an Array
8 x an Array
an Array
```

r[cond.nostring.stem.number]
A stem that is read as a number or as a truth value offers no NOSTRING of its
own: it is read through its default. That is the case for an operand of an
arithmetic operator, the left operand of `&`, `|` and `&&`, the operand of a
prefix `\`, the value of NUMERIC DIGITS and NUMERIC FUZZ, an argument that
a built-in function or a method reads as a whole number, such as the length
of SUBSTR, POS, LASTPOS or VERIFY, the count of COPIES or the arguments of
BEEP, and the numbers after the first that MAX
and MIN compare, as functions or as methods. The right operand of `&`, `|`
and `&&` needs its string, as do the conditions of IF, WHEN, WHILE and
UNTIL.

```rexx
s. = 2
t. = 1
signal on nostring name n
say s. + 1 (1 + s.) substr('abcd', s.) copies('x', s.) pos('a', 'banana', 1, s.)
say (s. = 2) (\t.) (t. & 0)
numeric digits s.
say digits()
say 0 | t.
exit
n: say 'NOSTRING' condition('d')
```

```output
3 3 bcd xx 2
1 0 0
2
NOSTRING 1
```
