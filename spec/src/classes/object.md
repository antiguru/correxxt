---
element: "Object"
kind: class
rexxref: "Builtin Classes > Fundamental Classes > Object Class; Builtin Classes > Fundamental Classes > Object Class > new (Class Method); Builtin Classes > Fundamental Classes > Object Class > Comparison Methods; Builtin Classes > Fundamental Classes > Object Class > Concatenation Methods; Builtin Classes > Fundamental Classes > Object Class > class; Builtin Classes > Fundamental Classes > Object Class > copy; Builtin Classes > Fundamental Classes > Object Class > defaultName; Builtin Classes > Fundamental Classes > Object Class > hashCode; Builtin Classes > Fundamental Classes > Object Class > hasMethod; Builtin Classes > Fundamental Classes > Object Class > identityHash; Builtin Classes > Fundamental Classes > Object Class > init; Builtin Classes > Fundamental Classes > Object Class > instanceMethod; Builtin Classes > Fundamental Classes > Object Class > instanceMethods; Builtin Classes > Fundamental Classes > Object Class > isA; Builtin Classes > Fundamental Classes > Object Class > isInstanceOf; Builtin Classes > Fundamental Classes > Object Class > isNil; Builtin Classes > Fundamental Classes > Object Class > objectName; Builtin Classes > Fundamental Classes > Object Class > objectName=; Builtin Classes > Fundamental Classes > Object Class > request; Builtin Classes > Fundamental Classes > Object Class > run (Private Method); Builtin Classes > Fundamental Classes > Object Class > send; Builtin Classes > Fundamental Classes > Object Class > sendWith; Builtin Classes > Fundamental Classes > Object Class > setMethod (Private Method); Builtin Classes > Fundamental Classes > Object Class > start; Builtin Classes > Fundamental Classes > Object Class > startWith; Builtin Classes > Fundamental Classes > Object Class > string; Builtin Classes > Fundamental Classes > Object Class > unsetMethod (Private Method)"
deviations: [4, 28, 32, 33, 36, 105, 107, 109, 110, 118, 183, 206, 319]
---

# Object

`Object` is the root of the class hierarchy: every class has it among its
ancestors, so every object understands the methods of this page, and every
class but those that `Class~new` makes understands its class method `new`. The
page specifies each of them: what it accepts, in which order it checks, what
it answers, and which messages it sends to its receiver or to its arguments,
so that a class which overrides a method that another one sends can predict
what happens.

The names that a program gives an object, its string value and its default
name belong to [the chapter index](index.md); the rules below link to them.
How a message finds a method, and what `setMethod` and `unsetMethod` do to
that search, belong to [the method search](methods.md). The examples that show
an error use a small routine `try` that sends the message in its argument and
prints either the answer or the error code, as the builtin pages do.

## Class methods

r[class.object.new]
The class method `new` makes an object of the class that received the message
and sends it `init` with the arguments of `new`, as [the new
rule](r:class.index.new) says. The arguments keep their places: an argument
that is omitted in the middle of the list is omitted in the message to `init`,
and omitted places at the end add nothing to the argument count, as [the count
rule](r:class.index.args.count) says. The answer of `new` is the new object,
whatever `init` answers. Every class that a directive, `subclass` or
`mixinClass` made has this method, mixin classes and abstract classes
included, and an abstract class refuses it as [the abstract
rule](r:dir.class.abstract) says. The class that `Class~new` makes is the one
exception, and [its page rule](r:class.class.new) says what it answers.

```rexx
o = .dd~new(1, , 3)
o = .dd~new(1, )
o = .dd~new(, )
o = .dd~new(, 2)
say .dd~new(7)~class~id .object~new~class~id
call try '.object~new(1)'
call try '.abs~new'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r~class~id
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class dd
::method init
  say 'init' arg() arg(1, 'e') arg(2, 'e') arg(3, 'e')
::class abs abstract
```

```output
init 3 1 0 1
init 1 1 0 0
init 0 0 0 0
init 2 0 1 0
init 1 1 0 0
DD Object
.object~new(1) => 93.902
.abs~new => 98.989
```

r[class.object.new.own-kind]
The instances of a built-in class other than `Object` are objects of a kind of
their own, which only the `new` of that class makes. The `new` of `Object`
raises `SYNTAX 93.967` for such a class and for every class made from one, and
sends no `init`. A message reaches it past the `new` of the class where its
scope is `Object`, or is `Class` for a class with the metaclass `Class`. The
metaclasses are among these classes, as they are made from `Class`. The classes
of the library that are written in Rexx and made from `Object`, such as `File`,
are not.

```rexx
do class over .array, .table, .stem, .string, .message, .circularQueue
  call try class, .class
end
call try .list~subclass('MyList'), .object
call try .set~mixinClass('SetMixin'), .object
call try .meta, .object
call try .plain, .object
call try .plain, .class
exit
try:
  use arg class, scope
  signal on syntax name bad
  o = .Message~new(class, .array~of('NEW', scope))~send
  say class~id 'made' o
  return
bad: say class~id condition('o')~code
  return
::class meta subclass class
::class plain
::method init
  say 'init'
```

```output
Array 93.967
Table 93.967
Stem 93.967
String 93.967
Message 93.967
CircularQueue 93.967
MyList 93.967
SetMixin 93.967
META 93.967
init
PLAIN made a PLAIN
init
PLAIN made a PLAIN
```

## Methods

### Making and copying

r[class.object.init]
The `init` method of `Object` accepts no argument and answers no value; it
changes nothing. A class that declares its own `init` replaces it, and reaches
it with a scoped send to `super`. `new` sends `init` as [the new
rule](r:class.index.new) says, and a program may send it again at any time, as
[the init rule](r:class.index.new.init-again) says. With any argument the
method raises `SYNTAX 93.902`.

```rexx
call try '.object~new~init'
call try '.object~new~init(1)'
call try '.object~new~init(, )'
call try 'r = .object~new~init'
say .keep~new(5)~kept
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class keep
::attribute kept
::method init
  expose kept
  use arg kept
  self~init:super
```

```output
.object~new~init => no error
.object~new~init(1) => 93.902
.object~new~init(, ) => no error
r = .object~new~init => 91.999
5
```

r[class.object.copy]
`copy` answers a new object of the same class. The copy has the object
variables of the receiver, each holding the same object that the receiver's
variable holds, so the copy is shallow, and it has the same methods, the
receiver's own methods included, and the same name. The copy has its own table
of the object's own methods, holding the same method objects, and the
variables of those methods are copied as the others are, so a change to one
object's own methods or to those variables does not reach the other. It does
not send `init`, and takes no argument: with one it raises `SYNTAX 93.902`. A
subclass of `Object` whose instances hold more than variables, as the
collection classes do, defines its own `copy` on its page. A class object
cannot be copied, as [the copy rule](r:class.class.copy) says.

```rexx
a = .box~new
a~items = .array~of(1, 2)
a~n = 5
a~objectName = 'boxed'
a~give('GREET', 'return "hello from" self~objectName')
b = a~copy
say b~class~id (b == a) (b~items == a~items) b~n b~objectName b~greet
b~n = 6
b~items~append(3)
say a~n b~n a~items~items
b~give('ONLYB', 'return "only b"')
say a~hasMethod('onlyb') b~hasMethod('onlyb')
a~give('SETF', 'expose f; f = arg(1)')
a~give('GETF', 'expose f; return f')
a~setf('fa')
c = a~copy
c~setf('fc')
say a~getf c~getf
call try 'a~copy(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::attribute items
::attribute n
::method init
  say 'init'
::method give
  use arg name, src
  self~setMethod(name, src)
```

```output
init
BOX 0 1 5 boxed hello from boxed
5 6 3
0 1
fa fc
a~copy(1) => 93.902
```

### Comparison and joining

r[class.object.eq]
The methods `=` and `==` answer 1 when the argument is the receiver itself and
0 otherwise. They take one argument: none raises `SYNTAX 93.903` and two raise
`93.902`. Neither is defined in terms of another message: a class that
declares `==` changes what `==` answers and leaves `=`, `\=`, `\==`, `<>` and
`><` as they were, as [the default rule](r:expr.messages.default) says of the
equality messages. The operators `=` and `==` of an expression send these
messages ([the operator rule](r:expr.messages.operator)).

```rexx
a = .box~new
b = .box~new
say (a = a) (a == a) (a = b) (a == b) (a~"="(a)) (a~"=="(b))
x = .strict~new
y = .strict~new
say (x = y) (x == y) (x \== y) (x \= y) (x <> y) (x >< y)
call try 'a~"="'
call try 'a~"=="(1, 2)'
call try 'a~"="(,)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class strict
::method "=="
  return 1
```

```output
1 1 0 0 1 0
0 1 1 1 1 1
a~"=" => 93.903
a~"=="(1, 2) => 93.902
a~"="(,) => 93.903
```

r[class.object.ne]
The methods `\=`, `\==`, `<>` and `><` answer 1 when the argument is not the
receiver itself and 0 when it is. They take one argument, as [the equality
rule](r:class.object.eq) says of `=`, and none of them sends `=` or `==`, nor
is any of them changed by a class that declares `=` or `==`.

```rexx
a = .box~new
b = .box~new
say (a \= b) (a \== b) (a <> b) (a >< b)
say (a \= a) (a \== a) (a <> a) (a >< a)
c = .loose~new
say (c \= c) (c \== c) (c <> c) (c >< c) (c = c) (c == c)
call try 'a~"\="'
call try 'a~"<>"(1, 2)'
call try 'a~"><"(,)'
call try 'a~"\=="'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class loose
::method "="
  return 0
::method "=="
  return 0
```

```output
1 1 1 1
0 0 0 0
0 0 0 0 0 0
a~"\=" => 93.903
a~"<>"(1, 2) => 93.902
a~"><"(,) => 93.903
a~"\==" => 93.903
```

r[class.object.concat]
The methods `||`, the one blank and the null string answer a new string: the
string value of the receiver, then (for the blank method) one blank, then the
string value of the argument. The string value of the receiver is found as [the
string rule](r:class.index.string) says, and the same goes for
the argument; `.nil` has the string value `The NIL object`. The three methods
take one argument: none raises `SYNTAX 93.903` and two raise `93.902`. The
receiver is read before a missing argument is found, so a receiver that is no
string offers [NOSTRING](r:cond.nostring.raise) first. They are the messages
that the concatenation operators send ([the operator
rule](r:expr.messages.operator)), and a class that declares one of them
changes only that operator.

```rexx
a = .box~new
a~objectName = 'bx'
s = .shown~new
say a~"||"('!') '|' a~" "('!') '|' a~""('!') '|'
say a~"||"(s) '|' s~" "(a) '|' s~""(.nil)
say .both~new~"||"('.') '|' .both~new~" "(.both~new)
o = .own~new
say (o || 'x') '|' (o 'x') '|' (o'x') '|' o~"||"('y') '|' o~" "('y')
call try 'a~"||"'
call try 'a~" "'
call try 'a~""'
call try 'a~"||"(1, 2)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class shown
::method string
  return 'S'
::class own
::method "||"
  return 'OVERRIDE'
::class both
::method string
  return 'from string'
::method makestring
  return 'from makestring'
```

```output
bx! | bx ! | bx! |
bxS | S bx | SThe NIL object
from makestring. | from makestring from makestring
OVERRIDE | an OWN x | an OWNx | OVERRIDE | an OWN y
a~"||" => 93.903
a~" " => 93.903
a~"" => 93.903
a~"||"(1, 2) => 93.902
```

```rexx
a = .object~new
call try a, .array~new
call try a, .array~of('b')
call try a, .array~of('b', 'c')
call try 'x', .array~new
exit
try: procedure
  use arg receiver, args
  do name over .array~of('||', ' ', '')
    say attempt(receiver, name, args)
  end
  return
attempt: procedure
  use arg receiver, name, args
  signal on syntax name bad
  signal on nostring name ns
  return receiver~sendWith(name, args)
bad: return condition('o')~code
ns: return 'NOSTRING' condition('d')
```

```output
NOSTRING an Object
NOSTRING an Object
NOSTRING an Object
NOSTRING an Object
NOSTRING an Object
NOSTRING an Object
93.902
93.902
93.902
93.903
93.903
93.903
```

### Class, names and strings

r[class.object.class]
`class` answers the class of the receiver: the class that made it, or, for an
object that `enhanced` made, the class that received `enhanced`. For a class
object it answers the metaclass of the class (see [the class-side
rule](r:class.methods.class-side)). The method takes no argument and raises
`SYNTAX 93.902` with one. `isA`, `isInstanceOf` and `request` do not send it,
so a class that declares `class` changes none of them.

```rexx
a = .box~new
say a~class~id (a~class == .box) .box~class~id .meta~class~id
say 'abc'~class~id (12)~class~id .array~new~class~id .sub~new~class~id
say .metaed~class~id .metaed~class~class~id
e = .box~enhanced(.directory~new)
say e~class~id (e~class == .box)
say .liar~new~class~id .liar~new~isA(.liar) .liar~new~isInstanceOf(.liar)
call try 'a~class(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class sub subclass box
::class meta subclass class
::class metaed metaclass meta
::class liar
::method class
  return .box
```

```output
BOX 1 Class Class
String String Array SUB
META Class
BOX 1
BOX 1 1
a~class(1) => 93.902
```

r[class.object.defaultname]
`defaultName` answers the default name of the receiver and takes no argument,
as [the default name rule](r:class.index.defaultname) says. An object that
`enhanced` made has the default name `enhanced`, one blank and the id of its
class, in the case the id was written in: `enhanced K`. That name is also its
`objectName` and its string value until a name is set, and a copy of the
object keeps both names.

```rexx
e = .k~enhanced(.directory~new)
say e~defaultName '|' e~objectName '|' e
say .k~new~defaultName '|' .sub~enhanced(.directory~new)~defaultName
e~objectName = 'chosen'
say e~defaultName '|' e~objectName '|' e~copy~objectName
say e~copy~defaultName
::class k
::class sub subclass k
```

```output
enhanced K | enhanced K | enhanced K
a K | enhanced SUB
enhanced K | chosen | chosen
enhanced K
```

r[class.object.objectname]
`objectName` answers the name of the receiver: the name set with
`objectName=`, and the answer of `defaultName` when no name was set, as [the
name rule](r:class.index.objectname) says. It takes no argument. The `string`
method of an object sends it `objectName` ([the sends
rule](r:class.index.sends)), so an override shows in the string value of an
object whose `request` with the argument `STRING` answers no string;
`objectName` sends `defaultName` only
while no name has been set.

```rexx
a = .plain~new
b = .named~new
say a~objectName '|' b~objectName '|' a '|' b
a~objectName = 'chosen'
say a~objectName '|' a~defaultName '|' a
call try 'a~objectName(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class plain
::class named
::method defaultName
  say 'defaultName sent'
  return 'dflt'
```

```output
defaultName sent
defaultName sent
a PLAIN | dflt | a PLAIN | dflt
chosen | a PLAIN | chosen
a~objectName(1) => 93.902
```

r[class.object.objectname-set]
`objectName=` sets the name of the receiver to the string value of its
argument, under the checks of [the name rule](r:class.index.objectname): an
argument that is not a string, and whose `request` with the argument `STRING`
answers no string, raises `SYNTAX 88.909`, and one argument is required
(`93.903`, none). Sent as
a message it answers no value. Only the receiver gets the name, and the name
survives `copy`. A String that is no instance of a subclass and no enhancement
is refused, as [Deviation 36](r:class.object.deviation.36) states.

```rexx
a = .plain~new
b = .plain~new
a~objectName = 'first'
c = a~copy
c~objectName = 'second'
say a~objectName b~objectName c~objectName
call try 'a~"OBJECTNAME="(.nil)'
call try 'a~"OBJECTNAME="'
call try 'a~"OBJECTNAME="("x")'
call try 'a~"OBJECTNAME="("x", "y")'
call try 'a~"OBJECTNAME="(.ms~new)'
say a~objectName
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class plain
::class ms
::method makestring
  return 'madestring'
```

```output
first a PLAIN second
a~"OBJECTNAME="(.nil) => 88.909
a~"OBJECTNAME=" => 93.903
a~"OBJECTNAME="("x") => 91.999
a~"OBJECTNAME="("x", "y") => 93.902
a~"OBJECTNAME="(.ms~new) => 91.999
madestring
```

r[class.object.string]
`string` answers a string that shows the receiver, which is its `objectName`,
as [the string rule](r:class.index.string) says, and takes no argument. `say`,
the joining operators and the builtin functions use it for an object whose
`request` with the argument `STRING` answers no string, as the `request` of
`Object` does for an object with no `MAKESTRING` method. A class that declares
`string` shows its instances in
another way without changing their names.

```rexx
a = .plain~new
b = .shown~new
say a~string '|' b~string '|' a '|' b '|' b~objectName
a~objectName = 'nm'
say a~string '|' a
call try 'a~string(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class plain
::class shown
::method string
  return 'shown!'
```

```output
a PLAIN | shown! | a PLAIN | shown! | a SHOWN
nm | nm
a~string(1) => 93.902
```

### Identity

r[class.object.hashcode]
`hashCode` answers a string, the hash code of the receiver, and takes no
argument. It answers the same string every time for one object. The collection
classes that hash their indexes use it together with `==`, as their pages
specify, so a class which declares `==` has to declare `hashCode` so that
objects which are equal under `==` have hash codes that are the same string, by
strict comparison. For `Object` the hash code belongs to the identity of the
receiver; its form and its digits are not specified, and two different objects
may have the same one. Equal strings have equal hash codes ([Deviation
4](r:class.object.deviation.4)).

```rexx
a = .box~new
b = .box~new
h = a~hashCode
say h~class~id (h == a~hashCode)
say .fixed~new~hashCode '|' .fixed~new~hashCode
say ('ab' || 'c')~hashCode == 'abc'~hashCode
call try 'a~hashCode(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class fixed
::method hashCode
  return 'ABCD'
```

```output
String 1
ABCD | ABCD
1
a~hashCode(1) => 93.902
```

r[class.object.identityhash]
`identityHash` answers an integer that identifies the receiver, written as
digits with an optional leading minus sign, that may have more digits than
`NUMERIC DIGITS` allows, and takes no argument. One object answers the same
number every time, and objects that exist at the same time answer different
numbers. The number is not specified further: its size and its sign are not.
The method is not changed by a `hashCode` or `==` that the class declares. The
identity collection classes compare objects by the identity that it reports,
without sending it, so a class that declares `identityHash` does not change
them. Whether equal strings or equal numbers that were built separately have
one identity is not specified ([Deviation 4](r:class.object.deviation.4)).

```rexx
a = .fixed~new
b = .fixed~new
x = a~identityHash
say (x == a~identityHash) (x == b~identityHash) (a~copy~identityHash == x)
say (a~identityHash == b~identityHash) (verify(x, '-0123456789') == 0)
call try 'a~identityHash(1)'
it = .identitytable~new
k = .key~new
it[k] = 1
say it[k] it~hasIndex(.key~new)
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class fixed
::method hashCode
  return 'ABCD'
::method "=="
  return 1
::class key
::method identityHash
  say 'identityHash sent'
  return 7
```

```output
1 0 0
0 1
a~identityHash(1) => 93.902
1 0
```

r[class.object.isnil]
`isNil` answers 1 for the object `.nil` and 0 for every other object, and
takes no argument. It does not compare the receiver with `=` or `==`, so a
class that declares those does not change it.

```rexx
say .nil~isNil .object~new~isNil 'x'~isNil .object~isNil
say .noisy~new~isNil
call try '.nil~isNil(1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class noisy
::method "="
  say 'sent ='
  return 1
::method "=="
  say 'sent =='
  return 1
```

```output
1 0 0 0
0
.nil~isNil(1) => 93.902
```

### Asking about methods and classes

r[class.object.hasmethod]
`hasMethod` answers 1 when a message with the given name finds a method of the
receiver, and 0 when it does not. The name is compared in upper case. The
search is the one of [the search rule](r:class.methods.search) made for the
name, over the receiver's own methods and the classes of its order, with these
differences: it makes no check of access, so a `PRIVATE` or `PACKAGE` method
counts; a name that is hidden counts as not found; and `UNKNOWN` plays no
part, so an object whose `UNKNOWN` answers every message still answers 0 for a
name that has no method. A class receiver is searched in its class-side order,
so `hasMethod` shows [which side](r:class.index.sides) a name is on. The
argument is a string, or an object whose `request` with the argument `STRING`
answers one; any
other object, `.nil` included, raises `SYNTAX 88.909`, and no argument raises
`93.903`. A second argument raises `93.902`.

```rexx
a = .box~new
say a~hasMethod('copy') a~hasMethod('COPY') a~hasMethod('Nosuchzz')
say a~hasMethod('secret') a~hasMethod('visible') a~hasMethod('init')
say a~hasMethod(.name~new) .catchall~new~hasMethod('anything')
a~give('OWN', 'return 1')
say a~hasMethod('own') .box~new~hasMethod('own')
a~hide('OWN')
say a~hasMethod('own')
say .box~hasMethod('new') .box~new~hasMethod('new') .box~hasMethod('give')
call try 'a~hasMethod'
call try 'a~hasMethod(.nil)'
call try 'a~hasMethod(.object~new)'
call try 'a~hasMethod("A", "B")'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::method secret private
  return 1
::method visible
  return 1
::method give
  use arg name, src
  self~setMethod(name, src)
::method hide
  use arg name
  self~setMethod(name)
::class name
::method makestring
  return 'visible'
::class catchall
::method unknown
  return 1
```

```output
1 1 0
1 1 1
1 0
1 0
0
1 0 0
a~hasMethod => 93.903
a~hasMethod(.nil) => 88.909
a~hasMethod(.object~new) => 88.909
a~hasMethod("A", "B") => 93.902
```

r[class.object.instancemethod]
`instanceMethod` answers the method object that a message of the given name
finds for the receiver, and `.nil` when the search finds no method or finds a
name that is hidden. The search is that of
[`hasMethod`](r:class.object.hasmethod): the receiver's own methods first,
then the classes of its order, in upper case, with no access check. The answer
is the method object that the class holds, so two requests for one method
answer the same object, and a method object of a class table is the one
`method` of `Class` answers, also where the receiver is a class object that
finds an instance method of its metaclass or of `Object`. A name that finds nothing is not an error. The
argument is checked as for `hasMethod`: none raises `SYNTAX 93.903`, `.nil`
raises `88.909`, and a second argument raises `93.902`.

```rexx
a = .box~new
m = a~instanceMethod('hello')
say m~class~id m~source[1]~strip
say (m == a~instanceMethod('HELLO')) (m == .box~method('hello'))
say a~instanceMethod('secret')~isPrivate a~instanceMethod('nosuchzz')~isNil
say a~instanceMethod('copy')~class~id,
  (a~instanceMethod('copy')~scope == .object)
say .sub~new~instanceMethod('hello')~source[1]~strip
a~give('OWN', 'return "own"')
say a~instanceMethod('own')~source[1] .box~new~instanceMethod('own')~isNil
a~hide('OWN')
say a~instanceMethod('own')~isNil
.sub~define('HELLO')
say .sub~new~instanceMethod('hello')~isNil .sub~new~hasMethod('hello')
call try 'a~instanceMethod'
call try 'a~instanceMethod(.nil)'
call try 'a~instanceMethod("hello", 1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::method hello
  return 'hello'
::method secret private
  return 1
::method give
  use arg name, src
  self~setMethod(name, src)
::method hide
  use arg name
  self~setMethod(name)
::class sub subclass box
```

```output
Method return 'hello'
1 1
1 1
Method 1
return 'hello'
return "own" 1
1
1 0
a~instanceMethod => 93.903
a~instanceMethod(.nil) => 88.909
a~instanceMethod("hello", 1) => 93.902
```

```rexx
m = .box~instanceMethod('hello')
say (m == .meta~method('hello')) (m == .lid~instanceMethod('hello'))
say m~annotation('level')
say (.array~instanceMethod('subclass') == .class~method('subclass')),
  (.box~instanceMethod('hasMethod') == .object~method('hasMethod'))
say (.box~instanceMethod('size') == .box~method('size'))
.meta~define('later', .method~new('later', 'return 1'))
say .meta~new('tin')~instanceMethod('later')~source[1]
exit
::class meta subclass class
::method hello
  return 'hello'
::annotate method hello level 3
::class box metaclass meta
::method size
::method size class
::class lid metaclass meta
```

```output
1 1
3
1 1
0
return 1
```

r[class.object.instancemethods]
`instanceMethods` answers a supplier whose indexes are method names in upper
case and whose items are method objects. It lists names that exist when it is
sent, and a later change to a class or to the receiver does not reach the
supplier. The order of its entries is not specified (Deviation
33). Without an argument it lists
every method of the receiver's own methods and of every class of its order, so a
name that more than one of them holds is listed once for each. With a class that
is in the order of the receiver as its argument, it lists the methods of that
class's table, and with `.nil` the receiver's own methods. With any other
argument, a number or a string or a class outside the order included, the
supplier has no entries. A table entry that hides a name is not listed; the name
is still listed from every other table of the order that holds a method for it,
so the listing does not show what the search finds. The argument may be given
once: a second raises `SYNTAX 93.902`. For a class receiver the order is the
[class-side one](r:class.methods.class-side).

```rexx
call show .box~new~instanceMethods(.box), 'box'
call show .sub~new~instanceMethods(.sub), 'sub'
call show .sub~new~instanceMethods(.box), 'sub as box'
call show .sub~new~instanceMethods(.mix), 'sub as mix'
call show .box~new~instanceMethods(.sub), 'box as sub'
call show .box~new~instanceMethods(.nil), 'box own'
call show .box~new~instanceMethods(1), 'number'
call show .box~new~instanceMethods('BOX'), 'string'
call show .box~instanceMethods(.box), 'class box'
call show .cm~instanceMethods(.cm), 'class cm'
call show .cm~new~instanceMethods(.cm), 'cm object'
o = .sub~new
o~give('OWN', 'return 1')
call show o~instanceMethods(.nil), 'own'
t = o~instanceMethods(.sub)
.sub~define('M3', 'return 3')
call show t, 'snapshot'
call show .sub~new~instanceMethods(.sub), 'after'
n = 0
t = .sub~new~instanceMethods
do while t~available
  if t~index == 'HELLO' then n = n + 1
  t~next
end
say 'HELLO listed' n 'times'
h = .sub~new
h~hide('HELLO')
n = 0
t = h~instanceMethods
do while t~available
  if t~index == 'HELLO' then n = n + 1
  t~next
end
say 'hidden HELLO listed' n 'times' h~hasMethod('hello')
exit
show:
  t = arg(1)
  a = .array~new
  do while t~available
    a~append(t~index'='t~item~class~id)
    t~next
  end
  say arg(2)':' a~items a~sort~makestring('l', ' ')
  return
::class box
::method hello
  return 'box hello'
::method give
  use arg name, src
  self~setMethod(name, src)
::method hide
  self~setMethod(arg(1))
::class mix mixinclass object
::method mixed
  return 1
::class sub subclass box inherit mix
::method hello
  return 'sub hello'
::method m2
  return 2
::class cm
::method only class
  return 1
```

```output
box: 3 GIVE=Method HELLO=Method HIDE=Method
sub: 2 HELLO=Method M2=Method
sub as box: 3 GIVE=Method HELLO=Method HIDE=Method
sub as mix: 1 MIXED=Method
box as sub: 0 
box own: 0 
number: 0 
string: 0 
class box: 0 
class cm: 1 ONLY=Method
cm object: 0 
own: 1 OWN=Method
snapshot: 2 HELLO=Method M2=Method
after: 3 HELLO=Method M2=Method M3=Method
HELLO listed 2 times
hidden HELLO listed 2 times 0
```

r[class.object.instancemethods.class]
The `Class` object is the one class object whose listing from `Object` holds
the methods that `Object` has for its instances and not the class methods of
`Object`: it lists no `NEW` from `Object`, while every other class object, a
subclass of `Class` among them, lists it, and the `NEW` of `Class` stays in
its listing.

```rexx
do c over .array~of(.class, .meta, .string)
  say c~id':' count(c~instanceMethods(.object), 'NEW'),
    count(c~instanceMethods(.object), 'COPY') count(c~instanceMethods, 'NEW')
end
exit
count:
  t = arg(1)
  n = 0
  do while t~available
    if t~index == arg(2) then n = n + 1
    t~next
  end
  return n
::class meta subclass class
```

```output
Class: 0 1 1
META: 1 1 2
String: 1 1 2
```

r[class.object.isa]
`isA` answers 1 when the argument is the class of the receiver, or a class in
the order of that class: a superclass, an ancestor, or an inherited mixin
class. The argument must be a class: another object raises `SYNTAX 88.914`, no
argument `88.901`, and a second argument `93.902`. For a class object the
order is its class-side order, so `.sub~isA(.class)` and `.sub~isA(.object)`
are 1, while `.sub~isA(.sub)` and `.sub~isA(.box)` are 0. The method is
independent of [`isInstanceOf`](r:class.object.isinstanceof): neither sends
the other.

```rexx
a = .sub~new
say a~isA(.sub) a~isA(.box) a~isA(.object) a~isA(.mix) a~isA(.other),
  a~isA(.class)
say .sub~isA(.class) .sub~isA(.object) .sub~isA(.sub) .sub~isA(.box)
say 'abc'~isA(.string) 'abc'~isA(.comparable),
  .array~new~isA(.orderedcollection)
say .twist~new~isA(.twist) .twist~new~isInstanceOf(.twist)
call try 'a~isA'
call try 'a~isA(1)'
call try 'a~isA(.nil)'
call try 'a~isA("SUB")'
call try 'a~isA(.box, 1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class mix mixinclass object
::class sub subclass box inherit mix
::class other
::class twist
::method isInstanceOf
  return 'overridden'
```

```output
1 1 1 1 0 0
1 1 0 0
1 1 1
1 overridden
a~isA => 88.901
a~isA(1) => 88.914
a~isA(.nil) => 88.914
a~isA("SUB") => 88.914
a~isA(.box, 1) => 93.902
```

r[class.object.isinstanceof]
`isInstanceOf` answers 1 under the same conditions as
[`isA`](r:class.object.isa), with the same checks of its argument, and is not
changed by a class that declares `isA`.

```rexx
a = .sub~new
say a~isInstanceOf(.sub) a~isInstanceOf(.box) a~isInstanceOf(.mix),
  a~isInstanceOf(.other)
say .sub~isInstanceOf(.class) .sub~isInstanceOf(.sub)
say .twist~new~isInstanceOf(.twist) .twist~new~isA(.twist)
call try 'a~isInstanceOf'
call try 'a~isInstanceOf(1)'
call try 'a~isInstanceOf(.box, 1)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class box
::class mix mixinclass object
::class sub subclass box inherit mix
::class other
::class twist
::method isA
  return 'overridden'
```

```output
1 1 1 0
1 0
1 overridden
a~isInstanceOf => 88.901
a~isInstanceOf(1) => 88.914
a~isInstanceOf(.box, 1) => 93.902
```

### Conversion

r[class.object.request]
`request` answers the receiver converted to the kind of object that its
argument names, or `.nil`. The argument is a string, taken in upper case. The
method first asks whether the receiver has a method named `MAKE` followed by
that name; if it has, `request` sends that message to the receiver with no
argument and answers what it answers, whatever that is, and the answer is not
checked: a method may answer `.nil` or an object of another class. The message
is checked for access as if the code that sent `request` had sent it, as for
[`send`](r:class.object.send): a `PRIVATE` method runs when `request` is sent
by code that [the access rule](r:dir.method.access) lets send it, a method of
a subclass included, and raises `SYNTAX 97.2` otherwise, and a `PACKAGE`
method raises `97.3` when `request` is sent from another package. When there
is no such method, `UNKNOWN` plays no part, the method compares the name with
the id of the receiver's class, without regard to case: when they are equal it
answers the receiver itself, and otherwise `.nil`. The id is that of the class
of the receiver only, not of its superclasses. The argument is checked as for
`hasMethod`: none raises `93.903`, `.nil` and objects without a string value
`88.909`, and a second argument `93.902`.

```rexx
o = .doc~new
say o~request('string') '|' o~request('Array')~class~id '|',
  o~request('doc')~class~id
say o~request('nosuchzz') '|' o~request('') '|' o~request('object')
say .sub~new~request('doc') '|' .sub~new~request('sub')~class~id
say .doc~new~request('plain') '|' .doc~new~request('lazy')
say .doc~new~request('wild')~class~id
say .catchall~new~request('anything')
say 'abc'~request('string') '|' 12~request('integer') '|',
  'x'~request('string')~class~id
call try 'o~request'
call try 'o~request(.nil)'
call try 'o~request(.object~new)'
call try 'o~request("string", 1)'
call try 'o~request("secret")'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class doc
::method makestring
  return 'as string'
::method makearray
  return .array~of(1, 2)
::method makeplain
  return 'made plain'
::method makelazy
  return .nil
::method makewild
  return .object~new
::method makesecret private
  return 1
::class sub subclass doc
::class catchall
::method unknown
  return 'unknown was run'
```

```output
as string | Array | DOC
The NIL object | The NIL object | The NIL object
The NIL object | SUB
made plain | The NIL object
Object
The NIL object
abc | The NIL object | String
o~request => 93.903
o~request(.nil) => 88.909
o~request(.object~new) => 88.909
o~request("string", 1) => 93.902
o~request("secret") => 97.2
```

r[class.object.request.access]
The access check of `request` is that of the code that sent it. In the
example, a class in a package of its own has a method that sends `request`
and reaches the `PRIVATE` and `PACKAGE` methods, and the program of another
package does not.

```rexx
f = 'spec-class-object-request-zq.tmp'
call sysfiledelete f
call lineout f, '::class doc public'
call lineout f, '::method makepk package'
call lineout f, '  return "pk ran"'
call lineout f, '::method makesecret private'
call lineout f, '  return "secret ran"'
call lineout f, '::method inner'
call lineout f, '  signal on syntax name b'
call lineout f, '  return self~request(arg(1))'
call lineout f, 'b: return condition("o")~code'
call lineout f
src = .array~of('o = .doc~new', -
  'say o~inner("pk") o~inner("secret")', -
  'signal on syntax name b', -
  'say o~request("pk")', -
  'b: say condition("o")~code', -
  'signal on syntax name c', -
  'say o~request("secret")', -
  'c: say condition("o")~code', -
  '::requires "'f'"')
p = .package~new('spec-class-object-request-main', src)
call sysfiledelete f
```

```output
pk ran secret ran
97.3
97.2
```

r[class.object.request.sends]
`request` sends one message to its receiver: `MAKE` followed by the upper case
name of its argument, with no argument, when the receiver has a method of that
name (see [`hasMethod`](r:class.object.hasmethod)). It sends nothing else to
the receiver: it does not send `class`, so a class that declares `class` does
not change which id is compared, and it sends no `UNKNOWN`. `request` sends
nothing to the argument other than what the
[string conversion](r:conv.string.object) sends.

```rexx
o = .watch~new
r = o~request('watch')
say (r == o)
r = o~request('abc')
say r
r = o~request('other')
say r
l = .liar~new
r = l~request('liar')
say (r == l)
r = l~request('box')
say r
::class watch
::method makeabc package
  say 'makeabc sent' arg()
  return 'ABC'
::method class
  say 'class sent'
  return .watch
::method unknown
  say 'unknown sent' arg(1)
  return 'u'
::class liar
::method class
  return .box
::class box
```

```output
1
makeabc sent 0
ABC
The NIL object
1
The NIL object
```

### Sending messages

r[class.object.send]
`send` sends the message that its first argument names to the receiver, with
the remaining arguments as the arguments of that message, in order, and
answers what the message answers. An omitted argument stays omitted in the
message, and omitted places at the end add nothing to the argument count. The
message is an ordinary one: it is found by
[the search rule](r:class.methods.search) and so also goes to `UNKNOWN` when
nothing is found, raises NOMETHOD (`SYNTAX 97.1` when untrapped) when there is
no `UNKNOWN`, and is checked for access as if the code that called `send` had
sent it, so `send('secret')` from outside the class raises `97.2` for a
private method that no `UNKNOWN` takes. The name is taken in upper case, and a
number literal such as `12`, or a number that arithmetic made, names the
message of its digits, as the same characters in quotes do. The first argument
is a string, or an array of two items, the name and a class, which starts the
search at that class as [the scoped send rule](r:class.methods.scoped.send)
says. An object that is not a string is sent `request` with the argument
`ARRAY`, and the answer is used as the two-item form, whatever the class of
the first argument is ([the sends rule](r:class.object.send.sends); an
instance of a subclass of `String` is read as
[Deviation 109](r:class.object.deviation.109) states). When the first argument
is neither a string nor an array and the array conversion gives no array, it
is read as [a string argument](r:class.index.string)
([Deviation 183](r:class.object.deviation.183)). `.nil` and objects that supply
neither form raise `SYNTAX 93.972`. An array of another size raises `93.946`,
an array whose first item is missing `88.901`
and one whose first item has no string value `88.909`, and no argument
`88.901`. The null string is a name
like any other: it names the abuttal method
([the joining rule](r:class.object.concat)), so `send('', 'x')` joins and
`send('')` raises that method's `93.903`. An array whose second item is not a
class raises `88.914`. A message that answers nothing makes `send` answer
nothing.

```rexx
o = .w~new
say o~send('route', 'Chur', 'Bern')
say o~send('RouTe', 'Chur', 'Bern')
say o~send('count') '|' o~send('count', 1, , 3) '|' o~send('count', 1, )
say o~send(.array~of('route', .w), 'Genf', 'Thun')
u = .watcher~new
say u~send('nosuchzz', 1, 2)
say o~send('inside', 'secret') o~send('pack')
say o~send(12, 'a') o~send(3 + 9, 'b') o~send('12', 'c')
call try 'o~send'
call try 'o~send(.nil)'
call try 'o~send("", "x")'
call try 'o~send("")'
call try 'o~send("nosuchzz")'
call try 'o~send(.array~of("count"))'
call try 'o~send(.array~of("count", .w, 3))'
call try 'o~send(.array~of(.nil, .w))'
call try 'o~send(.array~of(.object~new, .w))'
call try 'o~send(.array~new(2)~~put(.w, 2))'
call try 'o~send("secret")'
call try 'o~send("nothing")'
call try 'o~send(.array~of("count", 1))'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method route
  use strict arg start, goal
  return 'from' start 'to' goal
::method count
  return arg() '|' arg(1, 'e') arg(2, 'e') arg(3, 'e')
::method secret private
  return 'secret ran'
::method pack package
  return 'pack ran'
::method inside
  return self~send(arg(1))
::method nothing
::method 12
  return 'ran 12' arg(1)
::class watcher
::method unknown
  return 'unknown' arg(1) arg(2)~items
```

```output
from Chur to Bern
from Chur to Bern
0 | 0 0 0 | 3 | 1 0 1 | 1 | 1 0 0
from Genf to Thun
unknown NOSUCHZZ 2
secret ran pack ran
ran 12 a ran 12 b ran 12 c
o~send => 88.901
o~send(.nil) => 93.972
o~send("", "x") => a Wx
o~send("") => 93.903
o~send("nosuchzz") => 97.1
o~send(.array~of("count")) => 93.946
o~send(.array~of("count", .w, 3)) => 93.946
o~send(.array~of(.nil, .w)) => 88.909
o~send(.array~of(.object~new, .w)) => 88.909
o~send(.array~new(2)~~put(.w, 2)) => 88.901
o~send("secret") => 97.2
o~send("nothing") => 91.999
o~send(.array~of("count", 1)) => 88.914
```

r[class.object.send.sends]
`send` sends a first argument that is not a string the message `request` with
the argument `ARRAY`; the same holds for `sendWith`, `startWith` and `start`,
at the call, and for the message name of [`Message~new`](r:class.message.new),
at `new`. The answer of `request` is read as the previous rule says, and any
string conversion follows before the method reads another argument. The
conversion order differs by method. `send` and `start` send `request` first.
`sendWith` checks the number of its arguments, then sends `request` to the name, then sends
`request` to the second argument. `startWith` checks the number of its
arguments and that the second is there, sends `request` to the second
argument, and then to the name, so an error in the array leaves the name
unasked. `Message~new` sends `request` to the name after checking the target,
before the option and its arguments are read. A first argument that is a string
is sent nothing. The first example shows the messages for an instance of an
`Array` subclass and for an object that is no array but answers one. The second
shows that a `List`, and an object that answers an array to `makeArray`, name a
message too.

```rexx
o = .w~new
call try 'o~sendWith(.duck~new, .logged~new)'
call try 'o~startWith(.duck~new, .logged~new)~result'
call try 'o~sendWith(.duck~new, .logged~new, 3)'
call try 'o~send(.larr~of("count", .w), 9)'
call try 'o~send(.wrong~new, 6)'
call try 'o~send(.none~new, 6)'
call try 'o~send(.larr~of("count"), 6)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method count
  return 'count got' arg()
::class duck
::method request
  say 'duck request' arg(1)
  return .array~of('count', .w)
::class wrong
::method request
  if arg(1) == 'ARRAY' then return 'count'
  return .nil
::class none
::class larr subclass array
::method request
  say 'larr request' arg(1)
  forward class (super)
::class logged
::method request
  say 'logged request' arg(1)
  return .array~of(1, 2)
```

```output
duck request ARRAY
logged request ARRAY
o~sendWith(.duck~new, .logged~new) => count got 2
logged request ARRAY
duck request ARRAY
o~startWith(.duck~new, .logged~new)~result => count got 2
o~sendWith(.duck~new, .logged~new, 3) => 93.902
larr request ARRAY
o~send(.larr~of("count", .w), 9) => count got 1
o~send(.wrong~new, 6) => 93.972
o~send(.none~new, 6) => 93.972
larr request ARRAY
o~send(.larr~of("count"), 6) => 93.946
```

```rexx
o = .w~new
say o~send(.list~of('count', .w))
say o~send(.holder~new)
say .message~new(o, .list~of('count', .w))~send
::class w
::method count
  return 'w count'
::class holder
::method makearray
  return .array~of('count', .w)
```

```output
w count
w count
w count
```

r[class.object.sendwith]
`sendWith` is `send` with the arguments of the message in an array. The first
argument names the message as for [`send`](r:class.object.send). The second
argument is an array, or an object that answers an array to the message
`request` with the argument `ARRAY`, which is what `sendWith` sends it; an
object that answers anything but an array, including `.nil`, and an array of
more than one dimension, raise `SYNTAX 88.913`. The items of the array are the
arguments in order; a place of a sparse array that holds nothing is an omitted
argument, and the argument count is the position of the last item that is
present. Both arguments are required (`88.901`, one missing) and a third raises
`93.902`. A call whose two arguments are both in error raises the error of one
of them, as [the precedence rule](r:conv.error.precedence) says.

```rexx
o = .w~new
say o~sendWith('route', .array~of('Chur', 'Bern'))
say o~sendWith('count', .array~of(1, , 3))
say o~sendWith('count', .array~new(3)~~put(5, 2))
say o~sendWith('count', .array~new(3))
say o~sendWith('count', .list~of(1, 2))
say o~sendWith('count', .holder~new)
say o~sendWith('count', 'abc')
call try 'o~sendWith'
call try 'o~sendWith("count")'
call try 'o~sendWith("count", .nil)'
call try 'o~sendWith("count", .object~new)'
call try 'o~sendWith("count", .array~new(2, 2))'
call try 'o~sendWith("count", .array~new, 3)'
call try 'o~sendWith("nosuchzz", .nil)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method route
  use strict arg start, goal
  return 'from' start 'to' goal
::method count
  return arg() '|' arg(1, 'e') arg(2, 'e') arg(3, 'e')
::class holder
::method makearray
  return .array~of('x', 'y', 'z')
```

```output
from Chur to Bern
3 | 1 0 1
2 | 0 1 0
0 | 0 0 0
2 | 1 1 0
3 | 1 1 1
1 | 1 0 0
o~sendWith => 88.901
o~sendWith("count") => 88.901
o~sendWith("count", .nil) => 88.913
o~sendWith("count", .object~new) => 88.913
o~sendWith("count", .array~new(2, 2)) => 88.913
o~sendWith("count", .array~new, 3) => 93.902
o~sendWith("nosuchzz", .nil) => 88.913
```

r[class.object.sendwith.sends]
`sendWith` sends its second argument the message `request` with the argument
`ARRAY`, once, before it sends the message that the first argument names. A
class whose `request` or `makeArray` is overridden shows it, and the answer of
`request` is checked as the previous rule says. An instance of a subclass of
`List` is sent it as well ([Deviation 118](r:class.object.deviation.118)).

```rexx
o = .w~new
say o~sendWith('count', .logged~new)
::class w
::method count
  return 'count got' arg()
::class logged
::method request
  say 'request' arg(1)
  forward class (super)
::method makearray
  say 'makearray sent'
  return .array~of(1, 2)
```

```output
request ARRAY
makearray sent
count got 2
```

r[class.object.start]
`start` makes a message object for the message that its first argument names,
with the remaining arguments, and starts it so that it is run by another
activity, while the sender goes on. It answers the message object at once and
does not wait for the message to run. The name and the arguments are checked
by `start` as `send` does, with the same errors raised at the call to `start`,
except that the null string is a name like any other, so `start('')` answers a
message object; an error in the message itself, such as a name with no method
or the abuttal method's missing argument, is not raised by `start`: the
message object keeps it, and it is raised when the result is asked for. The
access check is that of [Deviation 105](r:dir.method.deviation.105). How the
message is scheduled is specified by [the ordering
rule](r:conc.activities.order) of the concurrency chapter, and what the
message object offers with the `Message` class; the examples show only results
that no scheduling changes.

```rexx
o = .w~new
m = o~start('route', 'Chur', 'Bern')
say m~class~id m~result
m = o~start(.array~of('count', .w), 1, , 3)
say m~result
m = o~start('nothing')
say m~result~isNil
m = o~start('nosuchzz')
say m~class~id o~start('')~class~id
signal on syntax name late
x = m~result
say 'no error'
late: say 'raised by result:' condition('o')~code
signal off syntax
call try 'o~start'
call try 'o~start(.nil)'
call try 'o~start(.array~of("count"))'
call try 'o~start(.array~of("count", 1))'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r~class~id
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method route
  use strict arg start, goal
  return 'from' start 'to' goal
::method count
  return arg() '|' arg(1, 'e') arg(2, 'e') arg(3, 'e')
::method nothing
```

```output
Message from Chur to Bern
3 | 1 0 1
1
Message Message
raised by result: 97.1
o~start => 88.901
o~start(.nil) => 93.972
o~start(.array~of("count")) => 93.946
o~start(.array~of("count", 1)) => 88.914
```

r[class.object.startwith]
`startWith` is `start` with the arguments of the message in an array: the first
argument names the message, the second is an array or an object that answers
one to `request('ARRAY')`, which is how the arguments are read, as for
[`sendWith`](r:class.object.sendwith). It answers the message object at once.
The errors of the array are raised at the call, with two differences from
`sendWith`: an object that answers no array raises `SYNTAX 98.913`, where
`sendWith` raises `88.913`, and a missing array raises `93.903`, where
`sendWith` raises `88.901`. With no argument at all the error is `88.901`.

```rexx
o = .w~new
m = o~startWith('route', .array~of('Chur', 'Bern'))
say m~class~id m~result
m = o~startWith('count', .array~of(1, , 3))
say m~result
call try 'o~startWith'
call try 'o~startWith("count")'
call try 'o~startWith("count", .nil)'
call try 'o~startWith("count", 1, 2)'
call try 'o~startWith(.nil, .array~new)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r~class~id
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method route
  use strict arg start, goal
  return 'from' start 'to' goal
::method count
  return arg() '|' arg(1, 'e') arg(2, 'e') arg(3, 'e')
```

```output
Message from Chur to Bern
3 | 1 0 1
o~startWith => 88.901
o~startWith("count") => 93.903
o~startWith("count", .nil) => 98.913
o~startWith("count", 1, 2) => 93.902
o~startWith(.nil, .array~new) => 93.972
```

r[class.object.startwith.sends]
`startWith` sends the message `request` with the argument `ARRAY` to its
second argument, once, at the call, and not when the message runs. An instance
of a subclass of `List` is sent it as well
([Deviation 118](r:class.object.deviation.118)).

```rexx
o = .w~new
m = o~startWith('count', .logged~new)
say 'started'
say m~result
::class w
::method count
  return 'count got' arg()
::class logged
::method request
  say 'request' arg(1)
  forward class (super)
::method makearray
  say 'makearray sent'
  return .array~of(1, 2)
```

```output
request ARRAY
makearray sent
started
count got 2
```

### The receiver's own methods

r[class.object.setmethod]
`setMethod` gives the receiver a method of its own, as [the object method
rule](r:class.methods.object) says, and answers no value. It is private, with
the restriction that [the access rule](r:class.methods.object.access) gives.
The first argument is the name and is required (`SYNTAX 88.901`); an object
that is no string and whose `request` with the argument `STRING` answers no
string raises `88.909`. The second is the method: a method object, a string
that holds the source of a method, or an array, whose items are read as [the
source rule](r:class.method.new.source) reads them, so an item that gives no
string raises `SYNTAX 93.952`. These are instances of `Method`, `String` and
`Array` themselves; an instance of a subclass of one of them, `Method`
included, is converted as any other object is. Any other object is sent
`request` with the argument `ARRAY`, and the array it answers is used; when it
answers no array, it is sent `request` with the argument `STRING`, and a string
answer is used as the source ([the sends
rule](r:class.object.setmethod.sends)). `.nil`, and an object whose `request`
with `STRING` answers `.nil`, raise `SYNTAX 93.974`, so a subclass of `Method`
that declares neither `MAKEARRAY` nor `MAKESTRING` is refused. When that
`request` answers an object that is not a string, the result is not specified.
The method that the receiver gets runs the code of a method object that is
given, with the scope that [the scope rule](r:class.methods.object.scope) says.
It is not specified whether the method object that the receiver holds is the
argument itself or a copy of it, and what scope the argument object answers
afterwards is not specified either. A call that fails more than one check, the
number of arguments among them, raises the error of one of them, as [the
precedence rule](r:conv.error.precedence) says. With no second argument the
name is hidden for the receiver. The third argument is the scope, `FLOAT` or
`OBJECT` as [the scope rule](r:class.methods.object.scope) says; another value
raises `88.916`, and `.nil` raises `88.909`. A fourth argument raises `93.902`.
A source that does not translate raises the translation error from `setMethod`.
The code of a method made from a source runs with the scope `FLOAT`, whose
object variables are separate from those of any class: the methods that the
receiver got by `setMethod` with `FLOAT`, by `run` and by `enhanced` share one
set, which is kept for the receiver.

```rexx
o = .w~new
call try 'o~sm("A1", "return 1")'
call try 'x = o~smv'
say o~a1
call try 'o~sm("a2", .method~new("", "return 2"))'
say o~a2
call try 'o~sm("a3", .array~of("x = 3", "return x + 30"))'
say o~a3
call try 'o~sm("a4", "return 4", "float")'
call try 'o~sm("a5", "return 5", "Object")'
call try 'o~sm("a6", "return 6", "x")'
call try 'o~sm("a6", "return 6", .nil)'
call try 'o~sm("a7", .list~of("return 7"))'
say o~a7
call try 'o~sm("a8")'
say o~hasMethod('a8') o~hasMethod('a1')
call try 'o~sm("a9", .nil)'
call try 'o~sm("a9", .object~new)'
call try 'o~sm("a9", "return 1", "FLOAT", 4)'
call try 'o~sm'
call try 'o~sm(.nil)'
call try 'o~sm("a9", "if then")'
call try 'o~sm("a9", .lmeth~new("", "return 1"))'
m = .method~new("", 'return "mobj"')
o~sm('M1', m)
o~sm('M1b', m)
say o~m1 o~m1b
o~sm('SETX', 'expose x; x = 41; return x')
o~sm('GETX', 'expose x; return x + 1')
say o~setx o~getx o~x
call try 'o~setMethod("outside", "return 1")'
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::attribute x
::method init
  expose x
  x = 'class x'
::method sm
  if arg() = 0 then self~setMethod
  else if arg() = 1 then self~setMethod(arg(1))
  else if arg() = 2 then self~setMethod(arg(1), arg(2))
  else if arg() = 3 then self~setMethod(arg(1), arg(2), arg(3))
  else self~setMethod(arg(1), arg(2), arg(3), arg(4))
::method smv
  return self~setMethod('V', 'return 1')
::class lmeth subclass method
```

```output
o~sm("A1", "return 1") => no error
x = o~smv => 91.999
1
o~sm("a2", .method~new("", "return 2")) => no error
2
o~sm("a3", .array~of("x = 3", "return x + 30")) => no error
33
o~sm("a4", "return 4", "float") => no error
o~sm("a5", "return 5", "Object") => no error
o~sm("a6", "return 6", "x") => 88.916
o~sm("a6", "return 6", .nil) => 88.909
o~sm("a7", .list~of("return 7")) => no error
7
o~sm("a8") => no error
0 1
o~sm("a9", .nil) => 93.974
o~sm("a9", .object~new) => 93.974
o~sm("a9", "return 1", "FLOAT", 4) => 93.902
o~sm => 88.901
o~sm(.nil) => 88.909
o~sm("a9", "if then") => 35.929
o~sm("a9", .lmeth~new("", "return 1")) => 93.974
mobj mobj
41 42 class x
o~setMethod("outside", "return 1") => 97.2
```

```rexx
o = .o~new
o~doit(.array~of(.ms~new))
say o~m
::class o
::method doit
  self~setMethod('m', arg(1))
::class ms
::method makestring
  return 'return "from ms"'
```

```output
from ms
```

r[class.object.setmethod.private]
The method objects of `run`, `setMethod` and `unsetMethod`, which are
private, answer 1 to `isPrivate`.

```rexx
say .object~new~instanceMethod('RUN')~isPrivate,
  .object~method('SETMETHOD')~isPrivate,
  .object~method('UNSETMETHOD')~isPrivate
```

```output
1 1 1
```

r[class.object.setmethod.sends]
`setMethod` sends the message `request` with the argument `ARRAY`, once, to a
second argument that is not an instance of `Method`, `String` or `Array`
itself, and uses the array it answers. When that answers no array, it sends
`request` with the argument `STRING`, once, and uses a string answer as the
source. It sends nothing to the receiver.

```rexx
o = .w~new
o~sm('M', .logged~new)
say o~m
o~sm('N', .src~new)
say o~n
::class w
::method sm
  self~setMethod(arg(1), arg(2))
::class logged
::method request
  say 'request' arg(1)
  forward class (super)
::method makearray
  say 'makearray sent'
  return .array~of('return "made by array"')
::class src subclass logged
::method makestring
  say 'makestring sent'
  return 'return "made by string"'
::method makearray
  return .nil
```

```output
request ARRAY
makearray sent
made by array
request ARRAY
request STRING
makestring sent
made by string
```

r[class.object.unsetmethod]
`unsetMethod` takes the name off the receiver again, as [the object method
rule](r:class.methods.object) says, and answers no value. It is private with
the restriction of [the access rule](r:class.methods.object.access). The
argument is the name, required (`SYNTAX 88.901`), and a value that is no string
raises `88.909`. A second argument raises `93.902`, and with the name missing
too the call raises one of the two errors, as [the precedence
rule](r:conv.error.precedence) says. The name is taken in upper case. A name
for which the receiver has no method of its own is not an error and changes
nothing, and so does a name that only a class holds: the class's method stays.
A name that `setMethod` replaced twice is taken off with one `unsetMethod`. A
method that [`enhanced`](r:class.methods.enhanced) added to the receiver is not
taken off by it, and the receiver keeps it.

```rexx
o = .w~new
o~sm('A1', 'return "first"')
o~sm('A1', 'return "second"')
say o~a1
o~um('a1')
say o~hasMethod('a1')
call try 'o~um("a1")'
call try 'x = o~umv'
call try 'o~um("nosuchzz")'
call try 'o~um("base")'
say o~base
o~sm('BASE', 'return "own base"')
say o~base
o~um('BASE')
say o~base
e = .w~enhanced(.directory~new~~put('return "added"', 'EXTRA'))
e~um('extra')
say e~extra e~hasMethod('extra')
call try 'o~um'
call try 'o~um(.nil)'
call try 'o~um("a1", 2)'
call try 'o~um(2, 2)'
call try 'o~unsetMethod("outside")'
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method base
  return 'class base'
::method sm
  self~setMethod(arg(1), arg(2))
::method um
  if arg() = 0 then self~unsetMethod
  else if arg() = 1 then self~unsetMethod(arg(1))
  else self~unsetMethod(arg(1), arg(2))
::method umv
  return self~unsetMethod('A1')
```

```output
second
0
o~um("a1") => no error
x = o~umv => 91.999
o~um("nosuchzz") => no error
o~um("base") => no error
class base
own base
class base
added 1
o~um => 88.901
o~um(.nil) => 88.909
o~um("a1", 2) => 93.902
o~um(2, 2) => 93.902
o~unsetMethod("outside") => 97.2
```

r[class.object.run]
`run` runs a method on the receiver once and answers what that method answers.
It is private, with the restriction of [the access
rule](r:class.methods.object.access). The first argument is the method: a
method object, a string that holds the source of a method, or an array of
strings, one for each line, which `run` turns into a method as `setMethod` does
([the argument rule](r:class.object.setmethod)), with the same conversions and
the same errors for a value that is no method or fails to translate, and
`SYNTAX 88.901` when the argument is missing. The method is not kept. The
second argument is an option, whose first letter counts and the rest is
ignored: `I` passes the remaining arguments to the method one for each, in
order, with omitted ones omitted, and `A` passes the items of the third
argument, converted as [`sendWith`](r:class.object.sendwith) converts its
array: a missing array raises `SYNTAX 88.901`, and one that converts to no
array, or to an array of more than one dimension, raises `88.913`. A sparse
array's empty places are omitted arguments. Without an option the method gets
no arguments, and arguments after an omitted option raise `88.901`. Any other
option, the null string included, raises `SYNTAX 93.915`; `.nil` raises
`88.909`. A call that fails more than one of these checks raises the error of
one of them, as [the precedence rule](r:conv.error.precedence) says. The code
runs with the scope `FLOAT`: its object variables are those of `setMethod`'s
floating methods, not those of any class. When the method answers nothing,
`run` answers nothing.

```rexx
o = .w~new
say o~go('return "plain" arg()')
say o~go('return arg() "|" arg(1) arg(2)', 'I', 'a', 'b')
say o~go('return arg() "|" arg(1) arg(2)', 'individual', 'a', 'b')
say o~go('return arg() "|" arg(1) arg(2)', 'Array', .array~of('a', 'b'))
say o~go('return arg() "|" arg(1, "e") arg(2, "e") arg(3, "e")', 'a', -
  .array~of(1, , 3))
say o~go('return arg() "|" arg(1, "e") arg(2, "e")', 'i', 1, )
say o~go('return arg()', 'A', .array~new)
say o~go('return arg()', 'A', .list~of(1, 2, 3))
say o~go(.array~of('x = 5', 'return x * 2'))
say o~go(.method~new('', 'return "method object"'))
say o~go('expose v; v = 7; return v')
say o~go('expose v; return v + 1')
say o~v
say o~go('return self~class~id')
call try 'o~run("return 1")'
call try 'o~go'
call try 'o~go(.nil)'
call try 'o~go("return 1", "x")'
call try 'o~go("return 1", "")'
call try 'o~go("return 1", .nil)'
call try 'o~go("return 1", "A")'
call try 'o~go("return 1", "A", .nil)'
call try 'o~go("return 1", "A", .array~new(2, 2))'
call try 'o~go2("return arg()", 1)'
call try 'o~go("return 1", "x", .nil)'
call try 'o~go(.lmeth~new("", "return 1"))'
call try 'o~go("return 1", "I", 1, 2)'
call try 'o~go("if then")'
call try 'o~go("say 1")'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::attribute v
::method init
  expose v
  v = 'class v'
::method go
  if arg() = 0 then return self~run
  if arg() = 1 then return self~run(arg(1))
  if arg() = 2 then return self~run(arg(1), arg(2))
  if arg() = 3 then return self~run(arg(1), arg(2), arg(3))
  return self~run(arg(1), arg(2), arg(3), arg(4))
::method go2
  return self~run(arg(1), , arg(2))
::class lmeth subclass method
```

```output
plain 0
2 | a b
2 | a b
2 | a b
3 | 1 0 1
1 | 1 0
0
3
10
method object
7
8
class v
W
o~run("return 1") => 97.2
o~go => 88.901
o~go(.nil) => 93.974
o~go("return 1", "x") => 93.915
o~go("return 1", "") => 93.915
o~go("return 1", .nil) => 88.909
o~go("return 1", "A") => 88.901
o~go("return 1", "A", .nil) => 88.913
o~go("return 1", "A", .array~new(2, 2)) => 88.913
o~go2("return arg()", 1) => 88.901
o~go("return 1", "x", .nil) => 93.915
o~go(.lmeth~new("", "return 1")) => 93.974
o~go("return 1", "I", 1, 2) => 1
o~go("if then") => 35.929
1
o~go("say 1") => 91.999
```

r[class.object.run.sends]
`run` sends the message `request` with the argument `ARRAY`, once, to a method
argument that is not an instance of `Method`, `String` or `Array` itself, and
uses the array it answers; when that answers no array, it sends `request` with
the argument `STRING`, once, and uses a string answer as the source, as
[`setMethod`](r:class.object.setmethod.sends) does. It also sends `request`
with the argument `ARRAY`, once, to the third argument of the option `A`, and
uses the array it answers. It sends nothing to the receiver.

```rexx
o = .w~new
say o~go(.logged~new)
say o~go('return arg()', 'A', .logged~new)
say o~go(.src~new)
::class w
::method go
  if arg() = 1 then return self~run(arg(1))
  return self~run(arg(1), arg(2), arg(3))
::class logged
::method request
  say 'request' arg(1)
  forward class (super)
::method makearray
  say 'makearray sent'
  return .array~of('return 1', 'return 2')
::class src subclass logged
::method makestring
  say 'makestring sent'
  return 'return "from string"'
::method makearray
  return .nil
```

```output
request ARRAY
makearray sent
1
request ARRAY
makearray sent
2
request ARRAY
request STRING
makestring sent
from string
```

r[class.object.request.array]
An answer of `request` with `ARRAY` that is not an `Array` or an instance of a
subclass of `Array` is refused as an array of arguments by `sendWith`,
`startWith` and `run` with the option `A`: `sendWith` and `run` raise `SYNTAX
88.913` and `startWith` `SYNTAX 98.913`, whatever collection the answer is. In
the example the answer is a queue.

```rexx
a = .ans~new
o = .w~new
call try "o~sendWith('count', a)"
call try "o~startWith('count', a)"
call try "o~go(a)"
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method count
  return arg()
::method go
  return self~run('return arg()', 'A', arg(1))
::class ans
::method request
  return .queue~of('x')
```

```output
o~sendWith('count', a) => 88.913
o~startWith('count', a) => 98.913
o~go(a) => 88.913
```

## Deviations

r[class.object.deviation.4]
Whether two equal strings or numbers that were built separately are one object
is not specified, and shows only through `identityHash` and the identity
collections (Deviation 4). The `hashCode` of equal strings
is equal, and so is any value comparison; ooRexx often answers a new object
where correxxt answers the existing one.

```rexx
a = 'ab' || 'c'
b = 'a' || 'bc'
say (a == b) (a~hashCode == b~hashCode)
say (a~hashCode == 'abc'~hashCode) (a~copy == a)
n = 10 + 2
say (n == 12) (n~hashCode == 12~hashCode)
```

```output alike
1 1
1 1
1 1
```

r[class.object.borrowed-native]
A native method of a built-in class, given to an object of another class by
`define`, `setMethod`, `enhanced` or `run`, and run on a receiver of a kind it
cannot work on, raises `SYNTAX 98.901`, a condition a program can trap. The
rule holds for every native method alike, `SORTWITH` and `ITEMS` of an Array,
the methods of a Directory, a Package, a Supplier, a String and the rest. The
check happens when the method is run, before its arguments are looked at, so
`define` and `setMethod` themselves succeed.

```rexx
signal on syntax name bad
c = .object~subclass('K')
c~define('SORTWITH', .array~method('SORTWITH'))
c~new~sortWith(.numericComparator~new)
say 'no error'
exit
bad: say 'SYNTAX' condition('o')~code
```

```output
SYNTAX 98.901
```

```rexx
say 'before'
m = .array~method('ITEMS')
o = .w~new
o~sm(m)
say 'after'
signal on syntax name bad
say o~items
exit
bad: say 'SYNTAX' condition('o')~code
::class w
::method sm
  self~setMethod('ITEMS', arg(1))
```

```output
before
after
SYNTAX 98.901
```

> **Note.** A `String` method is one of these: run on an object that is no
> string, it raises `SYNTAX 98.901` too, and does not work on the object's
> string value.
>
> A method of a class that the library writes in Rexx follows [a rule of its
> own](r:class.object.deviation.206): it is checked by the object it is given
> to.

```rexx
o = .w~new
o~sm(.string~method('LEFT'))
signal on syntax name bad
say '['o~left(2)']'
exit
bad: say 'SYNTAX' condition('o')~code
::class w
::method sm
  self~setMethod('LEFT', arg(1))
::method string
  return 'a W'
```

```output
SYNTAX 98.901
```

r[class.object.borrowed-native.receivers]
A method works on the instances of its class and of the subclasses, and beyond
that only where the classes hold the same state. A method of `Array` works on a
`Queue`, and one of `Queue` on an `Array`. A method of `IdentityTable`,
`Table`, `Set`, `Relation` or `Bag` works on an instance of each of these
classes and on a `StringTable` or a `Directory`. A method of `StringTable`
works on a `Directory`, while `Directory`'s own `init`, `setMethod` and
`unsetMethod` work on nothing else. A method that one of these classes takes
over from another, as `Directory` takes `at` from `IdentityTable` and `entry`
from `StringTable`, is a method of that other class here. The methods of `Object`
work on every object, and so do [the constants of
`String`](r:class.string.constants), which use nothing of their receiver. Any
other native method of a class object, such as the `new` of `Array` or the `id`
of `Class`, works on class objects alone.

```rexx
call try .array, .queue, 'ITEMS'
call try .queue, .array, 'ITEMS'
call try .array, .list, 'ITEMS'
call try .directory, .set, 'ITEMS'
call try .table, .directory, 'AT', 1
call try .table, .stringTable, 'ENTRY', 1
call try .directory, .stringTable, 'ENTRY', 1
call try .stringTable, .directory, 'SETMETHOD', 1
call try .method, .routine, 'SOURCE'
call try .set, .object, 'OBJECTNAME'
call try .list, .class, 'ID'
exit
try: procedure
  use arg class, from, name
  b = class~subclass('B')
  b~define('BORROWED', from~method(name))
  if class == .method then o = b~new('m', 'return 1')
  else o = b~new
  signal on syntax name bad
  if arg() = 4 then answer = o~borrowed(arg(4))
  else answer = o~borrowed
  say class~id from~id name answer
  return
bad: say class~id from~id name condition('o')~code
  return
```

```output
Array Queue ITEMS 0
Queue Array ITEMS 0
Array List ITEMS 98.901
Directory Set ITEMS 0
Table Directory AT The NIL object
Table StringTable ENTRY 98.901
Directory StringTable ENTRY The NIL object
StringTable Directory SETMETHOD 98.901
Method Routine SOURCE 98.901
Set Object OBJECTNAME a B
List Class ID 98.901
```

r[class.object.borrowed-set-operations]
The set operations that `Set` and `Bag` declare themselves, such as
[`union`](r:class.set.union) and [`subset`](r:class.bag.subset), work on an
object of any class that understands the messages that their rules send to the
receiver and to its copy, such as `copy`, `hasIndex`, `put` with one argument
and `remove`. A `Table`, a `Relation` or a `StringTable` answers a borrowed
`subset`, and a borrowed `union` whose members are all indexes that it has. A
`union` with another member raises the error of the class's own `put` without an
index, `SYNTAX 88.901`.

```rexx
do class over .table, .relation, .stringTable
  call try class, .set, 'UNION', 'a'
  call try class, .bag, 'SUBSET', 'a'
  call try class, .set, 'UNION', 'b'
end
exit
try: procedure
  use arg class, from, name, member
  c = class~subclass('C')
  c~define('BORROWED', from~method(name))
  o = c~new
  o['a'] = 1
  signal on syntax name bad
  answer = o~borrowed(.array~of(member))
  if name == 'UNION' then answer = answer~items (answer \== o)
  say class~id name member '=>' answer
  return
bad: say class~id name member '=>' condition('o')~code
  return
```

```output
Table UNION a => 1 1
Table SUBSET a => 1
Table UNION b => 88.901
Relation UNION a => 1 1
Relation SUBSET a => 1
Relation UNION b => 88.901
StringTable UNION a => 1 1
StringTable SUBSET a => 1
StringTable UNION b => 88.901
```

r[class.object.deviation.206]
An instance method of a class that the interpreter's library writes in Rexx,
and that uses its object's state, raises `SYNTAX 98.907` before it does
anything else, at the clause that sent the message, where `define`,
`setMethod`, `enhanced` or `run` gave it to an object that is not an instance
of the class or of a subclass, and it runs there (Deviation 206); on an
instance of the class or of a subclass it runs in the class's scope, as [the
scope rule](r:class.object.library-scope) says. A method uses its object's
state where it reads or writes one of the object's variables, as an attribute
and a method that exposes a variable do, or where it is native code that reads
the state the class keeps for its receiver, as most methods of `Stream`,
`RexxQueue`, `CommandContext` and the timers do. The error names the method's
class, and the check sends the receiver nothing. This holds for the methods of
`Alarm`, `CaselessColumnComparator`, `CircularQueue`, `ColumnComparator`,
`CommandContext`, `CommandInput`, `CommandOutput`, `DateTime`, `File`,
`InvertingComparator`, `Monitor`, `NativeCommandHandler`, `NumericComparator`,
`RexxQueue`, `Singleton`, `Stream`, `StreamSupplier`, `Ticker` and `TimeSpan`
that use the state, which the page of each class names. It holds as well for
the `init` and `initInstance` of `LocalServer`, a class of the library that is
not public, which builds the standard entries of `.local`. ooRexx runs a method
borrowed onto an object of another class with the variables of the scope it
runs in, which hold none of the object's state: the method answers the name of
a variable, raises an error of another kind from inside the class, or works on
whatever that scope holds; a borrowed `empty` of `RexxQueue` ends the ooRexx
process (`corpus/oracle-crashes.txt` entry 76). ooRexx r14327 raises `SYNTAX
98.907` as well for some of these methods, such as `File`'s `absolutePath`,
`CircularQueue`'s `size`, `RexxQueue`'s `get`, `StreamSupplier`'s `available`,
`Stream`'s `qualify` and `Alarm`'s `cancel`; the example uses six that it does
not raise it for.

```rexx
call try .dateTime~method('YEAR')
call try .timeSpan~method('HOURS')
call try .monitor~method('CURRENT')
call try .stream~method('LINES')
call try .ticker~method('CANCEL')
call try .rexxQueue~method('QUEUED')
exit
try:
  o = .object~enhanced(.directory~of(('X', arg(1))))
  signal on syntax name bad
  say o~x
  return
bad: say 'SYNTAX' condition('o')~code
  return
```

```output
SYNTAX 98.907
SYNTAX 98.907
SYNTAX 98.907
SYNTAX 98.907
SYNTAX 98.907
SYNTAX 98.907
```

> **Note.** A method of `File` that `setMethod` or `run` gives to an instance
> of a subclass, or `enhanced` to an instance of `File` itself, runs in the
> scope of `File` and answers as the class does, as ooRexx answers. The second
> example gives `File`'s `path`, `CircularQueue`'s `size` and `DateTime`'s
> `year` to instances of subclasses, and they answer too; ooRexx answers
> `PATH` and `SIZE` for the first two and raises `SYNTAX 40.19` for the third.

```rexx
f = .fsub~new('/tmp')
say f~name f~isDirectory
say .message~new(f, ('NAME', .file))~send
f~sm('N', .file~method('NAME'))
f~sm('D', .file~method('ISDIRECTORY'))
say f~n f~d f~runIt(.file~method('PARENT'))
g = .file~enhanced(.directory~of(('N', .file~method('NAME'))), '/usr')
say g~n
exit
::class fsub subclass file
::method sm
  self~setMethod(arg(1), arg(2))
::method runIt
  return self~run(arg(1))
```

```output alike
tmp 1
tmp
tmp 1 /
usr
```

```rexx
f = .fsub~new('/tmp')
f~sm('P', .file~method('PATH'))
c = .csub~new(2)
c~queue('a')
c~sm('S', .circularQueue~method('SIZE'))
d = .dsub~new(2024, 2, 10)
d~sm('Y', .datetime~method('YEAR'))
call show 'f~p'
call show 'c~s'
call show 'd~y'
exit
show:
  signal on syntax name bad
  interpret 'say' arg(1)
  return
bad: say 'SYNTAX' condition('o')~code
  return
::class fsub subclass file
::method sm
  self~setMethod(arg(1), arg(2))
::class csub subclass circularQueue
::method sm
  self~setMethod(arg(1), arg(2))
::class dsub subclass datetime
::method sm
  self~setMethod(arg(1), arg(2))
```

```output no-oracle
/tmp
2
2024
```

r[class.object.borrowed-set-operations.deviation.319]
A receiver that lacks a message which [a borrowed set
operation](r:class.object.borrowed-set-operations) sends it raises `SYNTAX
97.1`, the error of the message (Deviation 319). ooRexx raises `SYNTAX 93.948`,
which says that argument 1 is not a collection, though it is one.

```rexx
do class over .object, .mutableBuffer
  c = class~subclass('C')
  c~define('BORROWED', .set~method('UNION'))
  call try class, c~new
end
exit
try: procedure
  use arg class, o
  signal on syntax name bad
  say class~id o~borrowed(.array~of('b'))
  return
bad: say class~id condition('o')~code
  return
```

```output
Object 97.1
MutableBuffer 97.1
```

r[class.object.new.own-kind.deviation.319]
The `new` of `Object` raises `SYNTAX 93.967` for [every built-in class whose
instances are of a kind of their own](r:class.object.new.own-kind), `Method`,
`Package`, `MutableBuffer` and `Routine` among them (Deviation 319). ooRexx
raises `SYNTAX 97.1` for these four, though not for their subclasses.

```rexx
do class over .method, .package, .mutableBuffer, .routine, .table
  call try class
end
exit
try: procedure
  use arg class
  signal on syntax name bad
  say class~id class~new:.object
  return
bad: say class~id condition('o')~code
  return
```

```output
Method 93.967
Package 93.967
MutableBuffer 93.967
Routine 93.967
Table 93.967
```

r[class.object.borrowed-native.deviation.319]
A borrowed native method answers for a receiver that lacks what it reads as it
does for one of its own class (Deviation 319). `Array`'s `delete` answers `.nil`
for an entry that is not there, on an empty `Queue` as on an `Array`, where
ooRexx raises `SYNTAX 93.966` for the queue. `Object`'s `||` raises `NOSTRING`
for a `Stem`, as [any other use of a stem as a string](r:cond.nostring.stem)
does, where ooRexx raises no condition. `Supplier`'s `allItems` and `allIndexes`
raise `SYNTAX 97.1` on a `StringTable` or a `Directory`, as on a `Table`; ooRexx
answers the strings `ITEMS` and `INDEXES`.

```rexx
call try 'queue delete', .queue, .array~method('DELETE'), 1
call try 'directory allItems', .directory, .supplier~method('ALLITEMS')
call try 'table allItems', .table, .supplier~method('ALLITEMS')
call try 'stem ||', .stem, .object~method('||'), 'c'
exit
try: procedure
  use arg text, class, method
  c = class~subclass('C')
  c~define('BORROWED', method)
  signal on syntax name bad
  signal on nostring
  if arg() = 4 then answer = c~new~borrowed(arg(4))
  else answer = c~new~borrowed
  say text '=>' answer~string
  return
bad: say text '=>' condition('o')~code
  return
nostring: say text '=> NOSTRING'
  return
```

```output
queue delete => The NIL object
directory allItems => 97.1
table allItems => 97.1
stem || => NOSTRING
```

r[class.object.library-scope]
A method runs in its class's own scope where it is reached through the class:
by an ordinary send to an instance of the class or of a subclass, by a message
to the superclass, and by a `Message` sent with the class as its scope. A
class that inherits a mixin class runs the mixin's methods in the mixin's
scope, so a class whose metaclass is `Singleton`, or that inherits
`Comparable`, `Orderable` or a comparator, keeps all of their methods, and the
collection classes run the methods they copy from the library's mixin classes
as their own. A method of a class the library writes in Rexx that uses its
object's state runs in its class's scope as well where `define`, `setMethod`,
`enhanced` or `run` gave it to an instance of the class or of a subclass: it
reads and writes the object's variables of that scope, a message to `SUPER`
from it starts the search behind the class, as from a method the object
inherits, and the variables of the same names that the subclass's own methods
use stay in the subclass's scope. The `FLOAT` or `OBJECT` option of
`setMethod` decides where the search finds the method, not the scope it runs in.
A class object is an instance of its metaclass, as `isInstanceOf` answers: a
class whose metaclass is `Singleton` runs a `new` given to it in `Singleton`'s
scope, and the class object of a subclass of `File` is no `File`, though it
inherits `File`'s class methods, so a method of an instance of `File` given to
it raises `SYNTAX 98.907`. A method of a class the program defines runs in the
scope it was given, as in ooRexx. An instance whose `init` did not run is an
instance of the class: its methods raise the errors their own rules give. A
method of a class the library writes in Rexx that uses none of its object's
state runs wherever it is given: `Comparable`'s `compareTo`, the operators of
`Orderable`, the methods of the collection mixin classes but for two private
native methods of `SupplierMixin` that read a supplier's state, and those of
`TimeSpan` and `DateTime` that only send messages to the receiver, such as
`DateTime`'s `string` and `daysInMonth` and `TimeSpan`'s `makeString` and `/`,
as in ooRexx. The two methods of `SupplierMixin`, whose copies `Supplier` runs
as its own, are this implementation's own: like the methods that [the rule for
the library's classes](r:class.object.deviation.206) names, they raise
`SYNTAX 98.907` at the clause that sent the message where they are given to an
object that is not an instance of `SupplierMixin` or of a subclass of it, a
`Supplier` among them, since `Supplier` copies the methods rather than
inheriting the class. The methods of the class itself, such as `File`'s
`listRoots`, run on the class.

```rexx
o = .object~enhanced(.directory~of(('X', .comparable~method('COMPARETO'))))
say o~x(o)
k = .object~subclass('K')
k~define('LESS', .orderable~method('<'))
k~define('COMPARETO', 'return -1')
say k~new~less(1)
a = .one~new
say a == .one~new
d = .dt~new(2024, 2, 10)
d~sm('S', .datetime~method('STRING'))
d~sm('M', .datetime~method('DAYSINMONTH'))
say d~s d~m
t = .ts~fromHours(3)
t~sm('K', .timespan~method('MAKESTRING'))
t~sm('D', .timespan~method('/'))
say t~k t~d(2)
::class one metaclass singleton
::class dt subclass datetime
::method sm
  self~setMethod(arg(1), arg(2))
::class ts subclass timespan
::method sm
  self~setMethod(arg(1), arg(2))
```

```output
0
1
1
2024-02-10T00:00:00.000000 29
03:00:00.000000 01:30:00.000000
```

r[class.object.native-recursion]
A native method that sends a message which runs the same native method
again, with no Rexx code in between, raises `SYNTAX 11.1` once the
interpreter's stack is used up. Table's `supplier`, given to a Directory by
`setMethod`, is one: a Directory's `supplier` runs each method that
`setMethod` added, to answer its item, and that method is among them, as the
first example shows. Object's `string`, set as an object's `objectName` method,
is another: it sends `objectName` to answer its string, as the second example
shows.

```rexx
d = .directory~new
d['A'] = 1
d~setMethod('ALL', .table~method('SUPPLIER'))
signal on syntax name bad
s = d~all
say 'no error'
exit
bad: say 'SYNTAX' condition('o')~code
```

```output
SYNTAX 11.1
```

```rexx
o = .w~new
o~sm('OBJECTNAME', .object~method('STRING'))
signal on syntax name bad
say o~string
exit
bad: say 'SYNTAX' condition('o')~code
::class w
::method sm
  self~setMethod(arg(1), arg(2))
```

```output
SYNTAX 11.1
```

r[class.object.deviation.28]
A `.ROUTINES` entry that is not a routine is refused when it is called: the
program ends with exit code 120. ooRexx does not check the entry and crashes.
A metaclass `new` that answers something other than a class raises a
condition instead ([its rule](r:class.class.metaclass-new)), and so does
a native method run on a receiver of the wrong kind ([its
rule](r:class.object.borrowed-native)).

```rexx
.routines['F'] = 'x'
say 'set'
call f
say 'after'
::routine r
```

```output no-oracle rc=120
set
```

r[class.object.deviation.32]
When the class method `new` of a class answers an object that it did not
build, `enhanced` leaves that object as it is, as [the chapter
rule](r:class.index.deviation.32) says; ooRexx adds the methods to it and
marks it enhanced, which changes every object of its class.

```rexx
m = .table~new
m['HI'] = 'return "hi"'
q = .odd~enhanced(m)
say q~class~id q~hasMethod('HI')
say 'xyz'~class~id 'xyz'~hasMethod('HI')
::class odd
::method new class
  return 'abc'
```

```output
String 0
String 0
```

r[class.object.deviation.33]
The order of the entries that `instanceMethods` yields is not specified and may
differ from ooRexx's (Deviation 33);
which names are listed, and how often, is specified.

```rexx
t = .box~new~instanceMethods(.box)
a = .array~new
do while t~available
  a~append(t~index)
  t~next
end
say a~sort~makestring('l', ' ')
::class box
::method hello
  return 1
::method goodbye
  return 2
```

```output alike
GOODBYE HELLO
```

r[class.object.deviation.36]
`objectName=` sent to a String that is no instance of a subclass and not
enhanced, a number included, ends the program with exit code 120, as [the
chapter rule](r:class.index.deviation.36) says; ooRexx gives the name to that
string. An instance of a subclass of `String` takes a name.

```rexx
s = .sub~new('abc')
s~objectName = 'named'
say s~objectName
say 'before'
t = 'abc'
t~objectName = 'named'
say 'after'
::class sub subclass string
```

```output rc=120
named
before
```

r[class.object.deviation.105]
A message that `start` or `startWith` sends is checked for `PRIVATE` and
`PACKAGE` access as the same message sent directly by the code that started
it, as [the Deviation 105 rule](r:dir.method.deviation.105) states; ooRexx
raises `97.2` for every started private message and `97.1` for every started
`PACKAGE` message.

```rexx
say .safe~new~open
::class safe
::method open unguarded
  return self~startWith('inner', .array~of(7))~result
::method inner private
  return 'inner got' arg(1)
```

```output
inner got 7
```

r[class.object.deviation.107]
A string that names a number is the same string to every message, however it
was written or computed. `request('ARRAY')` sent to a number literal such as
`12` answers the array that `makeArray` answers, as it does for the string
`'12'` and for the result of arithmetic. ooRexx answers `.nil` when the number
is stored as a whole number, as a whole-number literal or the result of
arithmetic is; equal literals of a program share one stored value, so a quoted
`'12'` behaves the same way when the literal `12` was used before it
(Deviation 107).

```rexx
say 12~request('ARRAY')~class~id (3 + 4)~request('ARRAY')~class~id
say '12'~request('ARRAY')~class~id 12~makeArray~class~id
```

```output
Array Array
Array Array
```

r[class.object.deviation.183]
A message name supplied by an object through `REQUEST('STRING')` is used
when that object supplies no array through `REQUEST('ARRAY')`. ooRexx raises
`SYNTAX 93.972` for that object. An array returned by the first request has
priority, and an object with only a `STRING` method still supplies neither form.

```rexx
o = .target~new
n = .named~new
say o~send(n)
say o~sendWith(n, .array~new)
say o~start(n)~result
say o~startWith(n, .array~new)~result
say .message~new(o, n)~send
say o~send(.both~new)
signal on syntax name bad
say o~send(.displayed~new)
exit
bad: say condition('o')~code
exit
::class target
::method found
  return 'found'
::method scoped
  return 'scoped'
::class named
::method makeString
  return 'found'
::class both subclass named
::method makeArray
  return .array~of('scoped', .target)
::class displayed
::method string
  return 'found'
```

```output
found
found
found
found
found
scoped
93.972
```

r[class.object.deviation.109]
An instance of a subclass of `String` that names a message, for `send`,
`sendWith`, `start` and `startWith`, or a method, for `hasMethod` and
`setMethod`, is read by its own characters, and `REQUEST`, `MAKESTRING` and
`STRING` are not sent to it
([Deviation 109](r:class.string.deviation.109) states the general case).
For `hasMethod` and `setMethod` ooRexx sends it `request` with `STRING` or
`MAKESTRING`, so an override of either can change what is read, and as a
message name it sends it `request` with the argument
`ARRAY`, as [the sends rule](r:class.object.send.sends) says, so that the
message name raises `SYNTAX 93.946`. In the example `MAKESTRING` answers
another name.

```rexx
o = .w~new
n = .name~new('count')
call try 'o~send(n, 1)'
call try 'o~sendWith(n, .array~of(2))'
call try 'o~start(n, 3)~result'
say o~hasMethod(n) o~hasMethod(.name~new('copy'))
o~sm(.name~new('Foo'), 'return 1')
say o~hasMethod('FOO') o~hasMethod('OTHER')
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class w
::method count
  return 'count got' arg()
::method sm
  self~setMethod(arg(1), arg(2))
::class name subclass string
::method makestring
  return 'other'
```

```output
o~send(n, 1) => count got 1
o~sendWith(n, .array~of(2)) => count got 1
o~start(n, 3)~result => count got 1
1 1
1 0
```

r[class.object.deviation.110]
An object that has a method of its own from `setMethod` sees no change to its
class or to the classes behind it that is made afterwards in ooRexx, and sees
every change in correxxt, as
[the Deviation 110 rule of the search page](r:class.methods.deviation.110)
states for the objects that exist already; in ooRexx the object keeps missing
later changes after `unsetMethod` too. The listing of
[`instanceMethods`](r:class.object.instancemethods) and the answer of
`hasMethod` follow the change as the search does. In the example a `define`
follows the `setMethod`.

```rexx
o = .k~new
o~sm('own', 'return "own"')
.k~define('later', 'return "later"')
say o~own o~later
say o~hasMethod('LATER') o~instanceMethod('LATER')~class~id
t = o~instanceMethods(.k)
a = .array~new
do while t~available
  a~append(t~index)
  t~next
end
say a~items a~sort~makestring('l', ' ')
::class k
::method sm
  self~setMethod(arg(1), arg(2))
```

```output
own later
1 Method
2 LATER SM
```

r[class.object.deviation.118]
`sendWith` and `startWith` send an instance of a subclass of `List` given as
the array the message `request` with the argument `ARRAY`, as
[the sends rule of `sendWith`](r:class.object.sendwith.sends) and
[that of `startWith`](r:class.object.startwith.sends) say for any other
object, so that an override is used
(Deviation 118). ooRexx sends the instance
no `request` and uses the items it holds, so the example answers 1 on ooRexx.
The `request` of the class `ll` answers two items.

```rexx
l = .ll~new
l~append('held')
say .w~new~sendWith('count', l)
say 'start'
.w~new~startWith('count', l)
::class ll subclass list
::method request
  say 'request' arg(1)
  return .array~of('a', 'b')
::class w
::method count
  return arg()
```

```output
request ARRAY
2
start
request ARRAY
```
