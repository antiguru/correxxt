---
element: "LogicalWrapper"
kind: class
rexxref: "ooRexx Extensions Library Reference > Logical Values (Package \"logicalwrapper.cls\")"
---

# LogicalWrapper

A logical value is the string `1` or `0`, so a program cannot tell the answer of
a comparison from a number. A `LogicalWrapper` is a logical value that can be
told: it acts as its string wherever a program uses it, and `isA` finds that it
is one. A writer of a data format that has logical values, such as JSON, needs
that difference. The class comes from the package `logicalwrapper.cls`, which
defines no other public class and no public routine.

## The two instances

r[pkg.logicalwrapper.instances]
The class attributes `true` and `false` answer the two instances of the class,
which stand for `1` and `0`. The same call answers the same object each time.
There are no other instances: `new` is a private method, and sending it from
outside the class raises `SYNTAX 97.2`. The superclass is `Object`, and the class
inherits [`Comparable`](r:class.comparable.creation).

```rexx
t = .LogicalWrapper~true
say t~class~id t~isA(.LogicalWrapper) '1'~isA(.LogicalWrapper)
say t~identityHash == .LogicalWrapper~true~identityHash
say t~identityHash == .LogicalWrapper~false~identityHash
do class over .LogicalWrapper~superclasses
  say class~id
end
signal on syntax
say .LogicalWrapper~new(1)
syntax: say condition('o')~code
::requires "logicalwrapper.cls"
```

```output
LogicalWrapper 1 0
1
0
Object
Comparable
97.2
```

r[pkg.logicalwrapper.of]
The class method `of` takes one argument, which is required, and answers the
instance that stands for it. The argument is a `LogicalWrapper` or an object
whose string value is exactly `1` or `0`, and any other raises `SYNTAX 34.901`,
a number equal to 1 that is written differently included.

```rexx
say .LogicalWrapper~of(3 > 2) .LogicalWrapper~of(0)
say .LogicalWrapper~of(.LogicalWrapper~true)~class~id
do value over 2, '1.0', '', .nil
  call try value
end
exit
try: procedure
  signal on syntax
  say .LogicalWrapper~of(arg(1))
  return
syntax: say condition('o')~code
  return
::requires "logicalwrapper.cls"
```

```output
1 0
LogicalWrapper
34.901
34.901
34.901
34.901
```

r[pkg.logicalwrapper.subclass]
A subclass has two instances of its own, which its `true`, `false` and `of`
answer. The class method `activate` makes them. The interpreter sends it to each
class when the class is made ([the activate rule](r:class.class.activate)), and
a subclass that overrides it forwards the message to its superclass. What the
instances of a class are after a program has sent it `activate` is unspecified.

```rexx
say .Switch~true~class~id .Switch~of(0)~describe .Switch~true~describe
say .Switch~true~isA(.LogicalWrapper) .LogicalWrapper~true~isA(.Switch)
say .Switch~of(.LogicalWrapper~true)~class~id
say .Switch~true = .LogicalWrapper~true
::requires "logicalwrapper.cls"
::class Switch subclass LogicalWrapper
::method describe
  if self~value then return 'on'
  return 'off'
```

```output
SWITCH off on
1 0
SWITCH
1
```

## Acting as the string

r[pkg.logicalwrapper.string]
The methods `value`, `string`, `makeString` and `defaultName` answer the string
`1` or `0`, and `hashCode` answers what that string's `hashCode` answers. An
instance therefore serves wherever [a string value](r:conv.string.object) is
taken: as a condition, an operand, an argument of a builtin function, a tail and
an index of a collection.

```rexx
t = .LogicalWrapper~true
f = .LogicalWrapper~false
if t, \f then say 'as a condition'
say t f t || f length(t) datatype(f, 'O') max(t, f)
s.1 = 'as a tail'
say s.t
say .Set~of(1)~hasIndex(t) .Table~of((t, 'as an index'))[1]
say .Array~of(t, f)~sort~makeString('L', ',')
::requires "logicalwrapper.cls"
```

```output
as a condition
1 0 10 1 1 1
as a tail
1 as an index
0,1
```

r[pkg.logicalwrapper.unknown]
A message the class has no method for goes to the string, so the arithmetic and
logical operators and the methods of `String` work on an instance and answer
what they answer for the string: a plain string, never a `LogicalWrapper`. The
class does this in its `unknown` method, so `hasMethod` answers 0 for the name of
such a method. A message that a string does not understand either raises
`SYNTAX 97.1`. A program that sends `unknown` itself gives it the name of the
message and an array of its arguments. The method checks neither: without the
array the message has one argument, and without the name it is a message that no
string understands.

```rexx
t = .LogicalWrapper~true
f = .LogicalWrapper~false
say (t & f) (t | f) (t && t) (\t)
say (t + 1) (-t) (t > f) (t >= 5) (t >> 0)
say t~c2x t~length t~abbrev(1)
say (t & t)~isA(.LogicalWrapper) t~hasMethod('LENGTH')
say t~unknown('LENGTH', .array~new) code('t~unknown("LENGTH")') code('t~unknown')
say code('t~nothingLikeThis')
exit
code:
signal on syntax name failed
interpret 'x =' arg(1)
return 'ok'
failed: return condition('o')~code
::requires "logicalwrapper.cls"
```

```output
0 1 0 0
2 -1 1 0 1
31 1 1
0 0
1 93.902 97.1
97.1
```

## Comparing

r[pkg.logicalwrapper.compareto]
`compareTo` takes one argument, which is required, and compares the instance's
string with the string value of the argument, as the operators `=` and `<` of a
string do ([comparison](r:num.comparison.numeric)). It answers 0 where the two
are equal, -1 where the instance's is the lesser, and 1 where it is the
greater. An argument that has no string value, such as `.nil`, raises
`SYNTAX 88.909`. The operator `=` answers whether `compareTo` answers 0, and `\=`,
`<>` and `><` answer the opposite.

```rexx
t = .LogicalWrapper~true
say t~compareTo(0) t~compareTo(1.0) t~compareTo(5) t~compareTo('abc')
say (t = 1) (t = 1.0) (t = ' 1 ') (t = 'true') (t \= 0) (t <> 1) (t >< 1)
call try "t~compareTo(.nil)"
call try "t = .nil"
call try "t~compareTo"
exit
try: procedure expose t
  signal on syntax
  interpret 'x =' arg(1)
  return
syntax: say condition('o')~code
  return
::requires "logicalwrapper.cls"
```

```output
1 0 -1 -1
1 1 1 0 1 0 0
88.909
88.909
93.901
```

r[pkg.logicalwrapper.strict]
The operator `==` answers whether the instance's string and the argument are
strictly equal, as `==` of the string does, and `\==` answers the opposite. Both
compare the values and not the objects, so an instance is strictly equal to an
instance of another class with the same value; `identityHash` and `isA` tell such
objects apart. An argument without a string value is not equal and raises no
error.

```rexx
t = .LogicalWrapper~true
say (t == 1) (t == 1.0) (t == .nil) (t \== 1) (t \== .nil)
say t == .Switch~true
say 1 == t
::requires "logicalwrapper.cls"
::class Switch subclass LogicalWrapper
```

```output
1 0 0 0 1
1
1
```
