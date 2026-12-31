---
element: "Method search"
kind: concept
rexxref: "Objects and Classes > Default Search Order for Method Selection; Objects and Classes > Changing the Search Order for Methods; Objects and Classes > Defining an UNKNOWN Method; Objects and Classes > Mixin Classes; Objects and Classes > Metaclasses; Objects and Classes > Defining Instance Methods with SETMETHOD or ENHANCED; Objects and Classes > Public, Package-Scope, and Private Methods; Special Variables > SUPER; Builtin Classes > Fundamental Classes > Object Class > setMethod; Builtin Classes > Fundamental Classes > Object Class > unsetMethod; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > define; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > defineMethods; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > delete; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > enhanced; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > inherit; Builtin Classes > Fundamental Classes > Class Class (Metaclass) > uninherit"
deviations: [32, 105, 110, 117, 323]
---

# Method search

Every message goes to an object, and the object's class decides which method
answers it. This page specifies the whole search: which methods an object
has of its own, in which order its class and the classes it descends from are
looked at, how a message can start the search part of the way down, what
`UNKNOWN` receives when nothing is found, how a class object finds the class
methods it answers, and what a change to a class does to objects that already
exist. The pages of the classes `Object` and `Class` specify the arguments of
the methods that make these changes; this page specifies what the changes do
to the search. The [classes chapter](index.md) lists which class inherits
which. The directives that create classes and methods are in
[`::CLASS`](../directives/class.md) and
[`::METHOD`](../directives/method.md), and
[the search rule](r:dir.class.search) of the first gives the simple cases.

Two words are used throughout. The **method table** of a class is the list of
names the class itself holds: the methods that its `::METHOD` directives
declare and that `define` and `defineMethods` add. An entry of a table is
either a method or a mark that hides the name (see [hidden
names](r:class.methods.hidden)). The **order** of a class is the list of
classes whose tables a message to one of its instances is looked up in.

## The order of a class

r[class.methods.order]
The order of `Object` holds only `Object`. The order of any other class `C`
starts with `C` itself and goes on with the orders of the classes in the list
of superclasses that `C` holds, the list its `superClasses` method reports,
one after the other, in the order of that list: the superclass and then the
mixin classes in the order they were inherited, except that a mixin class that
`inherit` placed in front of another class of the list, the superclass
included, stands there ([the change rule](r:class.methods.order.change)). A
class that this makes occur more than once keeps only its last place. The
order therefore ends with `Object`, and a class stands after every class that
has it as a superclass or inherits it. The list is read from what the class
holds, and no message is sent to a class for it: the search, `isA`,
`isInstanceOf`, `inherit` and `uninherit` send none of `superClasses`,
`isSubclassOf`, `queryMixinClass` or `baseClass`, so a metaclass that
overrides them changes what a program that sends them gets and nothing else.
In the second example the metaclass `META` announces each of those messages
and answers falsely; the only announcement is the one for the `superClasses`
that the program sends itself.

> **Note.** The first example prints the order of two classes. Each `who`
> method names its own class and sends `who` on to the class that follows it,
> using the special variable `SUPER`, which
> [the SUPER rule](r:class.methods.super) specifies, so that the line shows
> the classes of the order in turn, `Object` left out. `LEAF2` lists the same
> mixin classes as `LEAF` the other way round.

```rexx
call show .leaf, .leaf2
exit
show:
  do c over arg(1, 'A')
    say c~id':' c~new~who
  end
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class top
::method who
  return step('TOP', self, super)
::class mid subclass top
::method who
  return step('MID', self, super)
::class ma mixinclass object
::method who
  return step('MA', self, super)
::class mb mixinclass object
::method who
  return step('MB', self, super)
::class leaf subclass mid inherit ma mb
::method who
  return step('LEAF', self, super)
::class leaf2 subclass mid inherit mb ma
::method who
  return step('LEAF2', self, super)
```

```output
LEAF: LEAF MID TOP MA MB
LEAF2: LEAF2 MID TOP MB MA
```

```rexx
o = .k~new
say o~hello o~mx o~isA(.base) o~isA(.mx) o~isInstanceOf(.base)
say .k~superClasses~items
.k~uninherit(.mx)
say o~isA(.mx) o~hasMethod('mx')
signal on syntax name e1
.k2~inherit(.fake)
e1: say condition('o')~code
.k2~inherit(.mx2)
say .k2~new~pong
::class meta subclass class
::method superclasses
  say '[superClasses sent]'
  return .array~of(.object)
::method isSubclassOf
  say '[isSubclassOf sent]'
  return 0
::method querymixinclass
  say '[queryMixinClass sent]'
  return 1
::method baseclass
  say '[baseClass sent]'
  return .object
::class base
::method hello
  return 'base hello'
::class mx mixinclass object
::method mx
  return 'mx'
::class k metaclass meta subclass base inherit mx
::class fake subclass object metaclass meta
::class k2
::class mx2 mixinclass object metaclass meta
::method pong
  return 'mx2 pong'
```

```output
base hello mx 1 1 1
[superClasses sent]
1
0 0
98.942
mx2 pong
```

r[class.methods.order.base]
A mixin class has a base class: the class that its MIXINCLASS option names,
or, when that is a mixin class too, the base class of that one, and so on
until a class that is not a mixin class is reached; the INHERIT list of the
mixin class does not enter into it. The base class comes behind the mixin
class in its own order. By [the order rule](r:class.methods.order) a mixin
class that a class lists, and that no class listed after it reaches, therefore
stands in front of every class of its own order, its base class among them,
and of every class of the order of each class listed after it, and behind the
other classes of the superclass's order; its methods hide those of the first
and lose to those of the second. A mixin class based on an ancestor of the
superclass thus hides the methods of that ancestor and of the classes above
it, and loses to the classes of the chain below that ancestor unless the order
of a class listed after it holds them; a mixin class based on `Object` loses
in the same way to every class of the superclass's chain but `Object`.
[The search rule](r:dir.class.search) of the directive describes the case in
which each listed class is a mixin class whose MIXINCLASS option names
`Object` and that inherits none. In the example, `LEAF` lists the
`Object`-based mixin class `OM` first, so it stands in front of `BASE`, and
`LEAF2` lists it last, so it stays behind. `MO` is based on `BASE` through
`MX` and inherits `OM`, so in `LEAF4` it stands in front of `MX` and `BASE`,
and `OM` stands behind them. In the second example `MT` is based on `TOP` and
listed in front of `MM`, which is based on the lower class `MID`; `MT` stands
in front of `TOP`, and also in front of `MID`, because a class listed after it
reaches `MID`, but behind `LOW`.

```rexx
call show .leaf, .leaf2, .leaf3, .leaf4
exit
show:
  do c over arg(1, 'A')
    say c~id':' c~new~who
  end
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class base
::method who
  return step('BASE', self, super)
::class mid subclass base
::method who
  return step('MID', self, super)
::class mx mixinclass base
::method who
  return step('MX', self, super)
::class om mixinclass object
::method who
  return step('OM', self, super)
::class leaf subclass mid inherit om mx
::method who
  return step('LEAF', self, super)
::class leaf2 subclass mid inherit mx om
::method who
  return step('LEAF2', self, super)
::class leaf3 subclass mid inherit mx
::method who
  return step('LEAF3', self, super)
::class mo mixinclass mx inherit om
::method who
  return step('MO', self, super)
::class leaf4 subclass mid inherit mo
::method who
  return step('LEAF4', self, super)
```

```output
LEAF: LEAF MID OM MX BASE
LEAF2: LEAF2 MID MX BASE OM
LEAF3: LEAF3 MID MX BASE
LEAF4: LEAF4 MID MO MX BASE OM
```

```rexx
say .leaf~new~who
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class top
::method who
  return step('TOP', self, super)
::class mid subclass top
::method who
  return step('MID', self, super)
::class low subclass mid
::method who
  return step('LOW', self, super)
::class mt mixinclass top
::method who
  return step('MT', self, super)
::class mm mixinclass mid
::method who
  return step('MM', self, super)
::class leaf subclass low inherit mt mm
::method who
  return step('LEAF', self, super)
```

```output
LEAF LOW MT MM MID TOP
```

r[class.methods.order.shared]
A class that can be reached by more than one path stands in the order once,
behind every class that reaches it. Two mixin classes that inherit the same
mixin class, and a subclass that inherits a mixin class whose own mixin class
its superclass already has, are the usual cases. A class cannot be inherited
twice by naming it twice or by inheriting it when it is already an ancestor:
[the mixin rule](r:dir.class.mixin) gives `SYNTAX 98.944` for a class that is
listed twice or is the superclass, and the same code is raised when the class
named is an ancestor of the receiving class at its turn in the list. Listing a
mixin class after one that inherits it is therefore the error
(`INHERIT left shared` in the second example), and listing it in front of that
one is not (`INHERIT shared left`).

```rexx
call show .both, .kid, .late
exit
show:
  do c over arg(1, 'A')
    say c~id':' c~new~who
  end
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class shared mixinclass object
::method who
  return step('SHARED', self, super)
::class left mixinclass object inherit shared
::method who
  return step('LEFT', self, super)
::class right mixinclass object inherit shared
::method who
  return step('RIGHT', self, super)
::class both inherit left right
::method who
  return step('BOTH', self, super)
::class both2 inherit left
::method who
  return step('BOTH2', self, super)
::class kid subclass both2 inherit right
::method who
  return step('KID', self, super)
::class late inherit shared left
::method who
  return step('LATE', self, super)
```

```output
BOTH: BOTH LEFT RIGHT SHARED
KID: KID BOTH2 LEFT RIGHT SHARED
LATE: LATE LEFT SHARED
```

```rexx
call try 'inherit left shared'
call try 'inherit shared left'
call try 'inherit left left'
call try 'subclass both inherit left'
exit
try:
  signal on syntax name e
  src = .array~of('::class shared mixinclass object', -
    '::class left mixinclass object inherit shared', -
    '::class both inherit left', '::class c' arg(1))
  p = .package~new('spec-methods-inherit', src)
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
```

```output
inherit left shared => 98.944
inherit shared left => ok
inherit left left => 98.944
subclass both inherit left => 98.944
```

r[class.methods.order.change]
The order of a class is worked out again whenever its list of superclasses
changes, and so is the order of every class below it. The `inherit` method of
`Class` adds a mixin class at the end of the list, or immediately in front of
the class that its second argument names, which may be the superclass; the
`uninherit` method takes one out. A mixin class put in front of the superclass
then comes first in `superClasses`, `superClass` answers it, and its methods
hide the superclass's. An `uninherit` of a mixin class that another class of
the order still inherits takes it out of the list of superclasses and leaves
it in the order; the first class of the list stays, and
[the `uninherit` rule](r:class.class.uninherit) gives the errors for a class
that cannot be taken out. The first example prints the
order of `C` and of its subclass `SUB` and the list of superclasses after each
change; its last line shows that the step `inherit ma before mx` has put the
mixin class `MA`, which is based on `Object`, in front of `P1`, so that
`superClass` answers `MA`, and that `MA`, standing first, can no longer be
taken out. The second example sends `uninherit` twice for a mixin class that
`C` has by two paths, and once for `Object`, which is not a mixin class.

```rexx
call show 'start'
.c~inherit(.mb)
call show 'inherit mb'
.c~inherit(.mx, .p1)
call show 'inherit mx before p1'
.c~uninherit(.ma)
call show 'uninherit ma'
.c~inherit(.ma, .mx)
call show 'inherit ma before mx'
.c~uninherit(.mb)
call show 'uninherit mb'
say 'superclass:' .c~superclass~id
signal on syntax name e
.c~uninherit(.ma)
e: say 'uninherit ma:' condition('o')~code
exit
show:
  s = ''
  do x over .c~superclasses
    s = s x~id
  end
  say arg(1)':' s~strip '/' .c~new~who '/' .sub~new~who
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class p1
::method who
  return step('P1', self, super)
::class ma mixinclass object
::method who
  return step('MA', self, super)
::class mb mixinclass object
::method who
  return step('MB', self, super)
::class mx mixinclass p1
::method who
  return step('MX', self, super)
::class c subclass p1 inherit ma
::method who
  return step('C', self, super)
::class sub subclass c
::method who
  return step('SUB', self, super)
```

```output
start: P1 MA / C P1 MA / SUB C P1 MA
inherit mb: P1 MA MB / C P1 MA MB / SUB C P1 MA MB
inherit mx before p1: MX P1 MA MB / C MX P1 MA MB / SUB C MX P1 MA MB
uninherit ma: MX P1 MB / C MX P1 MB / SUB C MX P1 MB
inherit ma before mx: MA MX P1 MB / C MA MX P1 MB / SUB C MA MX P1 MB
uninherit mb: MA MX P1 / C MA MX P1 / SUB C MA MX P1
superclass: MA
uninherit ma: 98.945
```

```rexx
call show 'start'
.c~uninherit(.shared)
call show 'uninherit shared'
signal on syntax name e
.c~uninherit(.shared)
say 'second uninherit shared: ok'
e: say 'second uninherit shared:' condition('o')~code
signal on syntax name f
.c~uninherit(.object)
f: say 'uninherit object:' condition('o')~code
exit
show:
  s = ''
  do x over .c~superclasses
    s = s x~id
  end
  say arg(1)':' s~strip '/' .c~new~who
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class shared mixinclass object
::method who
  return step('SHARED', self, super)
::class left mixinclass object inherit shared
::method who
  return step('LEFT', self, super)
::class c inherit shared left
::method who
  return step('C', self, super)
```

```output
start: Object SHARED LEFT / C LEFT SHARED
uninherit shared: Object LEFT / C LEFT SHARED
second uninherit shared: 98.945
uninherit object: 98.942
```

## The search for a message

r[class.methods.search]
A message to an object is looked up in this sequence. First come the object's
own methods, those that `setMethod` gave it and those that `enhanced` made it
with. Then come the tables of the classes of the order of the object's class,
one after another. The name of the message is compared in upper case. The
first table that has an entry for the name decides: when the entry is a method
that the sender may run, that method runs; when the entry hides the name, or
the method is one the sender may not run, the name counts as not found and the
search for the name ends, without going on to the classes behind. A name that
counts as not found goes to `UNKNOWN`, as
[the unknown rule](r:class.methods.unknown) says. The same sequence serves
`send` and the other methods that send a message, and the operators, which are
messages. The first example shows each step: a table that is reached first
wins, a superclass before a mixin class, and an object's own method before all
of them. The message name is written in several cases. The second example
sends operators, which find their methods in the same sequence, also when the
message is written with a scope or an object has set the operator itself; an
operator that finds no method goes to `UNKNOWN` like any message, with an
array of one item for the infix form and an empty one for the prefix form
([the operator messages](r:expr.messages.operator)).

```rexx
o = .sub~new
say o~one '|' o~TWO '|' o~Three '|' o~four
o~put('one', 'return "object one"')
o~put('four', 'return "object four"')
say o~one '|' o~two '|' o~three '|' o~four
say .sub~new~one '|' .sub~new~four
::class base
::method one
  return 'base one'
::method two
  return 'base two'
::method three
  return 'base three'
::class mx mixinclass object
::method two
  return 'mx two'
::method three
  return 'mx three'
::method four
  return 'mx four'
::class sub subclass base inherit mx
::method one
  return 'sub one'
::method put
  self~setMethod(arg(1), arg(2))
```

```output
sub one | base two | base three | mx four
object one | base two | base three | object four
sub one | mx four
```

```rexx
a = .k~new
say (a + 1) '|' a~'+'(2) '|' (-a) '|' a~"+":.base(3)
o = .k~new
o~put('+', 'return "own plus" arg(1)')
say o + 9
say (.u~new + 4) '|' (- .u~new)
::class base
::method '+'
  if arg() = 0 then return 'base prefix +'
  return 'base +' arg(1)
::method '-'
  if arg() = 0 then return 'base prefix -'
  return 'base -' arg(1)
::class mx mixinclass base
::method '+'
  return 'mx + >' self~"+":super(arg(1))
::class k subclass base inherit mx
::method put
  self~setMethod(arg(1), arg(2))
::class u
::method unknown
  use arg n, a
  return n'('a~size')'
```

```output
mx + > base + 1 | mx + > base + 2 | base prefix - | base + 3
own plus 9
+(1) | -(0)
```

r[class.methods.search.access]
A method that the sender may not run, because it is `PRIVATE` or `PACKAGE`
as [the access rule](r:dir.method.access) says, does not let the search go on:
the name counts as not found, even when a class behind has a public method of
that name. The message goes to `UNKNOWN` when there is one, and otherwise
[raises](r:cond.nomethod.raise) the error that the access rule gives, `97.2`
for the private method of the example. The sender that may run the method
still finds it, and a scoped send from the method reaches a method behind it.
A message that START sends is checked as [Deviation
105](r:dir.method.deviation.105) states.

```rexx
o = .sub~new
call try 'say o~m'
call try 'say o~inside'
call try 'say o~behind'
call try 'say .withunk~new~m'
exit
try:
  signal on syntax name e
  interpret arg(1)
  return
e: say arg(1) '=>' condition('o')~code
  return
::class base
::method m
  return 'base m'
::class sub subclass base
::method m private
  return 'sub m'
::method inside
  return self~m
::method behind
  return self~m:super
::class withunk subclass sub
::method unknown
  use arg name
  return 'unknown took' name
```

```output
say o~m => 97.2
sub m
base m
unknown took M
```

r[class.methods.hidden]
A name can be hidden instead of given a method: the search stops at it, and the
name counts as not found, except for a search that starts at a class
([the scope of a message](r:class.methods.scoped)). `define` with no method, an item `.nil` in the
collection that `defineMethods` or `enhanced` receives, and, for the object's
own methods, `setMethod` with no method leave a mark in the table. `define` with
`.nil` as the method hides the name as well, but the table then holds no entry
that [`method`](r:class.class.method) could answer, as [the `define`
rule](r:class.class.define) says. The `delete` method of `Class` removes the
mark or the method that the table of the class it is sent to holds for a name,
the mark that `define` with `.nil` left included, and the name is then looked up
in the classes behind at once ([Deviation 117](r:class.methods.deviation.117)).
A name the table does not hold is left as it is; `delete` does not remove a
method that only a class behind holds. The example hides a method that the
superclass holds, shows that `UNKNOWN` receives the hidden name, and brings the
method back with `delete`. A second example hides an inherited name with `.nil`
as the method of `define`.

```rexx
.sub~define('m')
.sub~defineMethods(.directory~new~~put(.nil, 'N'))
o = .sub~new
say t(o, 'm') '|' t(o, 'n') '|' t(o, 'k') '|' o~hasMethod('m')
e = .sub~enhanced(.directory~new~~put(.nil, 'K'))
say t(e, 'k') '|' t(e, 'm')
.sub~delete('m')
.sub~delete('k')
say t(.sub~new, 'm') '|' t(.sub~new, 'n') '|' t(.sub~new, 'k')
say t(.sub~new, 'zz')
exit
t:
  return arg(1)~send(arg(2))
::class base
::method m
  return 'base m'
::method n
  return 'base n'
::method k
  return 'base k'
::class sub subclass base
::method unknown
  return 'unknown' arg(1)
```

```output
unknown M | unknown N | base k | 0
unknown K | unknown M
base m | unknown N | base k
unknown ZZ
```

```rexx
.sub~define('m', .nil)
say .sub~new~send('m') '|' .base~new~m
::class base
::method m
  return 'base m'
::class sub subclass base
::method unknown
  return 'unknown' arg(1)
```

```output
unknown M | base m
```

## The object's own methods

r[class.methods.object]
`setMethod` gives the receiving object a method of its own, found before any
class. Its first argument is the name, which is used in upper case, and its
second is the method: a method object, a string that is the source of the
method, or an array of strings, one for each line, from which a method is
made. A second `setMethod` of the same name replaces the method; the call with
no second argument hides the name for the object, so that the search stops
there and the message goes to `UNKNOWN`. `unsetMethod` takes the name off the
object again: the name is looked up in the classes as if `setMethod` had never
been sent, and `unsetMethod` of a name the object has not set is not an error.
`setMethod` and `unsetMethod` are private methods with a further restriction,
which [the next rule](r:class.methods.object.access) gives. A `define` of the
same name that is sent to the class afterwards is not seen while the object's
own method of that name stands, and is seen after `unsetMethod`, as
[the rule on changes](r:class.methods.late) says; the second example shows the
object's own method and the class's method of the same name.
[Deviation 110](r:class.methods.deviation.110) has the example for the
`define` that is seen after `unsetMethod`. A class object keeps its own methods
when it inherits a mixin class or gives one up ([Deviation
323](r:class.methods.deviation.323)).

```rexx
o = .k~new
o~put('m', 'return "from a string"')
o~put('a', .array~of('parse arg x', 'return x * 2'))
o~put('n', .method~new('n', 'return "from a method object"'))
say o~m '|' o~a(21) '|' o~n '|' o~old
o~put('m', 'return "replaced"')
say o~m '|' o~old
o~put('old')
say t(o, 'old')
o~unset('old')
o~unset('m')
o~unset('never_set')
say o~old '|' t(o, 'm')
exit
t:
  return arg(1)~send(arg(2))
::class k
::method old
  return 'k old'
::method m
  return 'k m'
::method put
  if arg(2, 'E') then self~setMethod(arg(1), arg(2))
  else self~setMethod(arg(1))
::method unset
  self~unsetMethod(arg(1))
::method unknown
  return 'unknown' arg(1)
```

```output
from a string | 42 | from a method object | k old
replaced | k old
unknown OLD
k old | k m
```

```rexx
o = .k~new
o~put('m', 'return "own m"')
say o~m '|' o~m:.k '|' .k~new~m
o~unset('m')
say o~m
::class k
::method m
  return 'k m'
::method put
  self~setMethod(arg(1), arg(2))
::method unset
  self~unsetMethod(arg(1))
```

```output
own m | k m | k m
k m
```

r[class.methods.object.access]
`setMethod` and `unsetMethod` are accepted from a method that runs with the
object itself as `SELF`, and from a method that runs with a class as `SELF`
when the object is an instance of that class, directly or through a subclass,
which includes a class method that the object's class inherits.
A message from the prolog or from a routine raises `SYNTAX 97.2`, as for any
private method, and from any other method it raises `98.991`.

```rexx
x = .k~new
y = .k~new
call try 'x~setMethod("a", "return 1")'
call try 'x~self'
call try 'x~other(y)'
call try 'x~other(x)'
call try '.sub~cset(x)'
call try '.k~cset(x)'
call try '.k~cset(.sub~new)'
call try '.sub~cset(.sub~new)'
call try '.sub~cset(.other~new)'
call try '.sub~cset(.k~new)'
call try 'x~scoped("bogus")'
call try 'x~scoped("object")'
call try 'x~scoped("FLOAT")'
call try 'p()'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
::routine p
  .k~new~setMethod('z', 'return 1')
::class k
::method self
  self~setMethod('z', 'return 1')
::method other
  use arg o
  o~setMethod('z', 'return 1')
::method scoped
  self~setMethod('z', 'return 1', arg(1))
::method cset class
  use arg o
  o~setMethod('z', 'return 1')
::class sub subclass k
::class other
```

```output
x~setMethod("a", "return 1") => 97.2
x~self => ok
x~other(y) => 98.991
x~other(x) => ok
.sub~cset(x) => 98.991
.k~cset(x) => ok
.k~cset(.sub~new) => ok
.sub~cset(.sub~new) => ok
.sub~cset(.other~new) => 98.991
.sub~cset(.k~new) => 98.991
x~scoped("bogus") => 88.916
x~scoped("object") => ok
x~scoped("FLOAT") => ok
p() => 97.2
```

r[class.methods.object.scope]
The scope argument of `setMethod` decides which class a scoped send from the
method starts behind. A method set with the scope `FLOAT`, the default,
belongs to no class of the order, and `SUPER` in it is the object's own class,
so that `self~m:super` runs the class's `m`. A method set with `OBJECT` takes
the place of a method of the object's class, and `SUPER` in it is the class
that follows the object's class in the order. It takes the place also for a
search that starts at the object's class: a scoped message, `send` with a
scope, or FORWARD CLASS naming that class finds it ahead of the class's own
entry, while a search that starts at another class does not. A hiding
`setMethod` with `OBJECT` is not seen there, and a `FLOAT` method is found by
none of these searches. The second example shows both. A method that
`enhanced` adds behaves as one with `FLOAT`. The scoped send is specified by
[the scoped send rule](r:class.methods.scoped).

```rexx
o = .k~new
o~put('m', 'return "float m >" self~m:super', 'FLOAT')
o~put('n', 'return "object n >" self~n:super', 'OBJECT')
o~put('s1', 'return super', 'FLOAT')
o~put('s2', 'return super', 'OBJECT')
say o~m '|' o~n
say o~s1~id o~s2~id
m = .directory~new~~put('return "enhanced m >" self~m:super', 'M')
e = .k~enhanced(m)
say e~m
::class base
::method m
  return 'base m'
::method n
  return 'base n'
::class k subclass base
::method m
  return 'k m'
::method n
  return 'k n'
::method put
  self~setMethod(arg(1), arg(2), arg(3))
```

```output
float m > k m | object n > base n
K BASE
enhanced m > k m
```

```rexx
o = .k~new
o~put('w', 'return "own w"', 'OBJECT')
say 'plain:' o~w '| scoped k:' o~w:.k '| scoped base:' o~w:.base
say 'forward class k:' o~fk '| send with array:' o~send(.array~of('w', .k))
p = .k~new
p~put('w', 'return "float w"', 'FLOAT')
say 'float, scoped k:' p~w:.k
q = .sub~new
q~put('w', 'return "own w on sub"', 'OBJECT')
say 'sub scoped sub:' q~w:.sub '| sub scoped k:' q~w:.k
r = .k~new
r~hide('old')
signal on syntax name e
say 'hiding mark, scoped k:' r~old:.k
say 'hiding mark, plain:' r~old
e: say 'hiding mark, plain:' condition('o')~code
::class base
::method w
  return 'base w'
::class k subclass base
::method w
  return 'k w'
::method old
  return 'k old'
::method fk
  forward class (.k) message 'w'
::method hide
  self~setMethod(arg(1), , 'OBJECT')
::method put
  self~setMethod(arg(1), arg(2), arg(3))
::class sub subclass k
::method w
  return 'sub w'
```

```output
plain: own w | scoped k: own w | scoped base: base w
forward class k: own w | send with array: own w
float, scoped k: k w
sub scoped sub: own w on sub | sub scoped k: k w
hiding mark, scoped k: k old
hiding mark, plain: 97.1
```

r[class.methods.enhanced]
`enhanced` answers a new object of the receiving class that has, in addition
to the class's methods, the methods of the collection it receives, whose
indexes are the names and whose items are method objects, strings or arrays,
or `.nil` to hide a name. It sends the message `new` with the arguments that
follow the collection, so a class method `new` of the class runs and `init`
receives those arguments, and the object has the added methods from the start
([the class rule](r:class.class.enhanced.class)). Its class is the receiving
class. The
added methods are the object's own methods, so they are found before the
class's, and `unsetMethod` leaves them: after a `setMethod` has replaced one,
`unsetMethod` brings the added method back. The object follows the later
changes to the class, to its superclasses and to its mixin classes, and
`inherit` and `uninherit`, as [every instance does](r:class.methods.late).

```rexx
c = .k~new
e = .k~enhanced(.directory~new~~put('return "added"', 'EXTRA'), 7, 8)
say e~class~id (e~class == c~class) e~extra e~args
say c~hasMethod('EXTRA') e~hasMethod('EXTRA')
e~set('extra', 'return "set"')
say e~extra
e~unset('extra')
say e~extra
e~unset('extra')
say e~extra
f = .k~enhanced(.directory~new)
.k~define('later', 'return "later"')
.base~define('earlier', 'return "earlier"')
say f~later f~earlier
::class base
::class k subclass base
::method new class
  if arg() > 0 then say 'new' arg(1, 'A')~makestring('l', ',')
  forward class (super)
::method init
  expose args
  args = arg(1, 'A')~makestring('l', ',')
::method args
  expose args
  return args
::method set
  self~setMethod(arg(1), arg(2))
::method unset
  self~unsetMethod(arg(1))
```

```output
new 7,8
K 1 added 7,8
0 1
set
added
added
later earlier
```

## Changes after objects exist

r[class.methods.late]
An object follows every change made to the methods that its class finds, at
any time. A `define`, `defineMethods` or `delete` sent to a class `C`, an
`inherit` or `uninherit` sent to `C`, and a change to the table of a
superclass of `C` or of a mixin class in the order of `C`, all change what
the instances of `C` answer: the instances made before the change as well as
those made after it, however many changes came before, and also an object
that has methods of its own from `setMethod` or `enhanced`. The own methods
stay first in the search ([the object rule](r:class.methods.object)).
[Deviation 110](r:class.methods.deviation.110) gives the examples of the
changes to the table of `C` itself.

> **Note.** In the example, `A` is an instance of `K` and `S` is an
> instance of a subclass. Both are made first, and each line gives, for each
> name, what `A` and `S` answer after a change to the superclass or to a mixin
> class, or after `inherit` or `uninherit`, with `-` where the name is not
> found.

```rexx
a = .k~new
s = .sub~new
call show 'start'
.base~define('two', 'return "t"')
call show 'base define two'
.mx~define('three', 'return "h"')
call show 'mixin define three'
.k~inherit(.my)
call show 'k inherit my'
.k~uninherit(.mx)
call show 'k uninherit mx'
.base~define('two', 'return "T"')
call show 'base define two again'
exit
show:
  say arg(1)':'
  do n over 'TWO THREE FOUR'~makearray(' ')
    say ' ' n f(a, n)'/'f(s, n)
  end
  return
f:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class base
::class mx mixinclass object
::class my mixinclass object
::method four
  return 'f'
::class k subclass base inherit mx
::class sub subclass k
```

```output
start:
  TWO -/-
  THREE -/-
  FOUR -/-
base define two:
  TWO t/t
  THREE -/-
  FOUR -/-
mixin define three:
  TWO t/t
  THREE h/h
  FOUR -/-
k inherit my:
  TWO t/t
  THREE h/h
  FOUR f/f
k uninherit mx:
  TWO t/t
  THREE -/-
  FOUR f/f
base define two again:
  TWO T/T
  THREE -/-
  FOUR f/f
```

r[class.methods.running]
A change to the methods of a class does not reach a method that is running. A
`define`, `defineMethods` or `delete` that replaces or removes a method while
it runs, and an `inherit` or `uninherit` that changes the method a name finds,
made on the same activity or on another, leaves that run as it is: it goes on
to its end as the method it started as. The change applies to the sends that
start after it. In the example, the method `M` replaces itself, has a
collection forced, and returns what it started with; the method `TWO`, which
the class finds in a mixin class, has the class `uninherit` that mixin class
and runs to its end; and the method `GO`, which runs on another activity while
its class deletes it and a collection is forced, runs to its end.
[Deviation 110](r:class.methods.deviation.110) gives the example with one
object made before the changes.

```rexx
say .k~new~m
say .k~new~m
say .k~new~two
say t(.k~new, 'TWO')
w = .w~new
r = w~start('go')
w~waitStarted
.w~delete('GO')
x = gc('force')
w~release
say r~result
say t(.w~new, 'GO')
exit
t:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class k inherit mx
::method m
  .k~define('M', 'return "new"')
  x = gc('force')
  return 'old' self~helper
::method helper
  return 'h'
::class mx mixinclass object
::method two
  .k~uninherit(.mx)
  x = gc('force')
  return 'two ran on'
::class w
::method init
  expose started released
  started = 0
  released = 0
::method go unguarded
  expose started released
  started = 1
  guard on when released = 1
  return 'go ran on'
::method waitStarted unguarded
  expose started
  guard on when started = 1
::method release unguarded
  expose released
  released = 1
```

```output
old h
new
two ran on
-
go ran on
-
```

r[class.methods.whole]
A send finds its method at one moment. A change that another activity makes
to the methods of a class, by one `define`, `defineMethods`, `delete`,
`inherit` or `uninherit`, is seen by a send entirely or not at all: never a
part of the table of a `defineMethods`, and never a part of the order an
`inherit` or `uninherit` builds. Every send that starts after the change has
completed sees it. The example shows that last sentence: the method that
runs on another activity sends `A` and `B` before the table that replaces both
is defined and again after it. That no send sees a part of a change is not
shown by an example: a program has no point between two parts of one change at
which a send could start. [Deviation 110](r:class.methods.deviation.110)
gives the example with one object made before the change.

```rexx
w = .w~new
r = w~start('watch')
w~waitStarted
table = .directory~new
table['A'] = 'return "a2"'
table['B'] = 'return "b2"'
.k~defineMethods(table)
w~release
say r~result
exit
::class k
::method a
  return 'a1'
::method b
  return 'b1'
::class w
::method init
  expose started released
  started = 0
  released = 0
::method watch unguarded
  expose started released
  before = .k~new~a .k~new~b
  started = 1
  guard on when released = 1
  return before '->' .k~new~a .k~new~b
::method waitStarted unguarded
  expose started
  guard on when started = 1
::method release unguarded
  expose released
  released = 1
```

```output
a1 b1 -> a2 b2
```

r[class.methods.library]
The classes of the class library accept no change to their methods or their
lists of superclasses: `define`, `defineMethods`, `delete`, `inherit` and
`uninherit` sent to one of them raise `SYNTAX 98.985`, so their orders and
tables stay as the library made them. Sending `inherit` to another class with
a library class that is not a mixin class raises `98.942`, as
[the mixin rule](r:dir.class.mixin) says for the directive.

```rexx
call try '.array~define("zork", "return 1")'
call try '.array~defineMethods(.directory~new)'
call try '.array~delete("zork")'
call try '.array~inherit(.mm)'
call try '.array~uninherit(.orderedcollection)'
call try '.object~define("zork", "return 1")'
call try '.mm~inherit(.array)'
exit
try:
  signal on syntax name e
  interpret arg(1)
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
::class mm mixinclass object
```

```output
.array~define("zork", "return 1") => 98.985
.array~defineMethods(.directory~new) => 98.985
.array~delete("zork") => 98.985
.array~inherit(.mm) => 98.985
.array~uninherit(.orderedcollection) => 98.985
.object~define("zork", "return 1") => 98.985
.mm~inherit(.array) => 98.942
```

## Starting the search at a class

r[class.methods.scoped]
A message written `object~name:scope` starts the search at a class. The
`scope` is a variable symbol, simple or compound, or an environment symbol
such as `.base`, and its value is evaluated like that of any term; a string, a
number or a parenthesized expression there makes the program unreadable with
`SYNTAX 20.917`. The value must be a class that stands in the order of the
object's class, that is the class itself, a superclass, an inherited mixin
class or `Object`. Another value raises `SYNTAX 88.914` when it is not a
class, and `93.957` when it is a class that does not stand in the order. The
object's own methods are not looked at, except a method that `setMethod` gave
it with the scope `OBJECT`, which counts as an entry of the table of the
object's class and is found ahead of that table's own entry when the search
starts at that class, as [the scope rule](r:class.methods.object.scope) says.
The search begins with the table of the named class and goes on through the
classes that follow it in the order of the object's class, whichever class the
sending method belongs to. It ends at the first method, as
[the search rule](r:class.methods.search) says, but passes over a mark that
[hides the name](r:class.methods.hidden): the object `.nil` hides some methods of
`Object`, such as `copy`, and a message to it that starts at `Object` finds
them. A name that is not found goes to `UNKNOWN` through the plain search for that name, and without one
raises NOMETHOD, `SYNTAX 97.1` when untrapped. A scoped message can be sent
from any code, and the object need not be `SELF`.

> **Note.** In the first example `o` has a method of its own, and the scoped
> messages skip it. `ONLYMX` is held by a mixin class that stands behind
> `BASE`, so a search that starts at `BASE` reaches it, and `ONLYBASE` is held
> by a class in front of `MX`, so a search that starts at `MX` does not.

```rexx
o = .leaf~new
o~put('hello', 'return "object hello"')
say o~hello '|' o~hello:.leaf '|' o~hello:.mid '|' o~hello:.base
say o~hello:.mx '|' o~onlymx:.base '|' o~onlymx:.mx
call try 'say o~onlybase:.mx'
call try 'say o~onlybase:.base'
exit
try:
  signal on syntax name e
  interpret arg(1)
  return
e: say arg(1) '=>' condition('o')~code
  return
::class base
::method hello
  return 'base hello'
::method onlybase
  return 'only base'
::class mid subclass base
::method hello
  return 'mid hello'
::class mx mixinclass object
::method hello
  return 'mx hello'
::method onlymx
  return 'only mx'
::class leaf subclass mid inherit mx
::method hello
  return 'leaf hello'
::method put
  self~setMethod(arg(1), arg(2))
```

```output
object hello | leaf hello | mid hello | base hello
mx hello | only mx | only mx
say o~onlybase:.mx => 97.1
only base
```

```rexx
o = .leaf~new
name = 'mid'
call try 'say o~hello:.other'
call try 'say o~hello:.nil'
call try 'say o~hello:nosuchvariable'
call try 'say o~hello:name'
call try 'say o~hello:o'
call try 'say o~hello:.object'
exit
try:
  signal on syntax name e
  interpret arg(1)
  return
e: say arg(1) '=>' condition('o')~code
  return
::class mid
::method hello
  return 'mid hello'
::class leaf subclass mid
::class other
::method hello
  return 'other hello'
```

```output
say o~hello:.other => 93.957
say o~hello:.nil => 88.914
say o~hello:nosuchvariable => 88.914
say o~hello:name => 88.914
say o~hello:o => 88.914
say o~hello:.object => 97.1
```

```rexx
o = .mid~new
say o~hello:"MID"
::class mid
::method hello
  return 'mid hello'
```

```output rc=236
```

```rexx
.mid~define('m')
.mid~define('n', .nil)
o = .leaf~new
say o~hasMethod('m') o~hasMethod('n')
say o~m:.leaf o~m:.mid o~n:.leaf o~n:.mid o~up
::class base
::method m
  return 'base m'
::method n
  return 'base n'
::class mid subclass base
::class leaf subclass mid
::method up
  return self~m:super
```

```output
0 0
base m base m base n base n base m
```

```rexx
say .nil~hasMethod('copy') .nil~copy:.object
signal on syntax name e
say .nil~copy
e: say condition('o')~code
```

```output
0 The NIL object
97.1
```

r[class.methods.scoped.send]
The message name that `send` and `sendWith` receive may be an array of two
items instead of a string: the name, and a class that starts the search the
way the `scope` of a scoped message does, with the same errors for a value
that is not a class (`88.914`) or a class outside the order (`93.957`). An
array of any other size raises `SYNTAX 93.946`.

```rexx
o = .leaf~new
say o~send(.array~of('hello', .leaf)) '|' o~send(.array~of('hello', .mid))
say o~sendWith(.array~of('hello', .mid), .array~new)
call try 'o~send(.array~of("hello"))'
call try 'o~send(.array~of("hello", .mid, 3))'
call try 'o~send(.array~new)'
call try 'o~send(.array~of("hello", 3))'
call try 'o~send(.array~of("hello", .other))'
exit
try:
  signal on syntax name e
  interpret 'r =' arg(1)
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
::class mid
::method hello
  return 'mid hello'
::class leaf subclass mid
::method hello
  return 'leaf hello'
::class other
::method hello
  return 'other hello'
```

```output
leaf hello | mid hello
mid hello
o~send(.array~of("hello")) => 93.946
o~send(.array~of("hello", .mid, 3)) => 93.946
o~send(.array~new) => 93.946
o~send(.array~of("hello", 3)) => 88.914
o~send(.array~of("hello", .other)) => 93.957
```

r[class.methods.super]
`SUPER` is a variable that every method starts with. Its value is the class
that follows, in the order of the receiver's class, the class whose table the
running method came from; that is `Object` for the last class. It is the
usual scope of a message that runs the method an override replaces. The
value belongs to the activation and depends on the receiver: one mixin class
method sees a different class behind it for receivers of different orders.
A method that was set with `setMethod` and the scope `FLOAT`, and a method
that `enhanced` added, has the receiver's own class as `SUPER`, and one set
with `OBJECT` has the class that follows the receiver's class, as
[the scope rule](r:class.methods.object.scope) says. `SUPER` can be assigned
like any variable, and the new value counts for the rest of the activation. In
the prolog and in a routine `SUPER` is not set, so that it holds its own name,
and a message with the scope `super` there raises `SYNTAX 88.914`, because
that value is not a class.

```rexx
say .one~new~who '|' .two~new~who
say .c~new~plain '|' .c~new~skip
say .last~new~up
signal on syntax name e
say .last~new~who:super
e: say condition('o')~code
say 'super is' super rr()
::routine rr
  return super
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class mx mixinclass object
::method who
  return step('MX', self, super)
::class m1 mixinclass object
::method who
  return step('M1', self, super)
::class m2 mixinclass object
::method who
  return step('M2', self, super)
::class one inherit mx m1
::method who
  return step('ONE', self, super)
::class two inherit mx m2
::method who
  return step('TWO', self, super)
::class a
::method go
  return 'a go'
::class b subclass a
::method go
  return 'b go'
::class c subclass b
::method plain
  return self~go:super
::method skip
  super = .a
  return self~go:super
::class last
::method up
  return super~id
```

```output
ONE MX M1 | TWO MX M2
b go | a go
Object
88.914
super is SUPER SUPER
```

## Forwarding to a class

r[class.methods.forward]
The `CLASS` option of [FORWARD](r:instr.forward.class) names the class that
starts the search, and it starts it as the scope of a scoped message does: the
object's own methods are skipped as for a scoped message, the table of the
named class comes first, and the classes behind it in the order of the
receiver's class follow. `forward class (super)` therefore runs the method
that the running one overrides. The class must be one the receiver is an
instance of, or the instruction raises `93.957` as the FORWARD page says. In
the example, `GO3` of the first mixin class forwards to the class behind it in
the order of `LEAF`, which is the second mixin class, and `GO4` of `LEAF`
forwards to the second mixin class by name.

```rexx
o = .leaf~new
say o~go '|' o~go3 '|' o~go4
::class base
::method go
  return 'base go'
::class m1 mixinclass object
::method go
  return 'm1 go'
::method go3
  forward class (super)
::class m2 mixinclass object
::method go
  return 'm2 go'
::method go3
  return 'm2 go3'
::method go4
  return 'm2 go4'
::class leaf subclass base inherit m1 m2
::method go4
  forward class (.m2) message 'go4'
```

```output
base go | m2 go3 | m2 go4
```

## When nothing is found

r[class.methods.unknown]
When the search for a name ends without a method, because no table holds it, a
mark hides it, or the sender may not run the method that was found, the search
is made again for the name `UNKNOWN`, over the object's own methods and then
the order of its class, whatever scope the first message had. The search for
`UNKNOWN` makes no access check: a `PRIVATE` or `PACKAGE` `UNKNOWN` runs for
any sender, and a mark that hides `UNKNOWN` ends the search as if there were
none. The first `UNKNOWN` found runs, with two arguments: the name of the
message in upper case, and a new array that holds the arguments of the message
at their positions. The array has as many places as the position of the last
argument that was not [omitted](r:conv.arg.omitted), and a place of an omitted
argument holds nothing; for a message with no arguments the array is empty and
has dimension 1. The answer of `UNKNOWN` is the answer of the message, and a
message to an `UNKNOWN` that answers nothing answers nothing, so that using it
as a value, as SAY does, raises `SYNTAX 91.999`. A class in front of another
in the order wins also here, so an `UNKNOWN` of a superclass hides the one of
a mixin class and the object's own `UNKNOWN` hides both. When no `UNKNOWN` is
found, [NOMETHOD is raised](r:cond.nomethod.raise). A message to a class
object is looked up in the class-side order the same way. The second example
sends to objects whose `UNKNOWN` is `PRIVATE`, is `PACKAGE` and is hidden,
once from the code of another package; the third gives the dimension of the
array.

```rexx
o = .c~new
say o~foo(1, , 3, )
say o~FoO '|' o~"mixed Name"(.nil)
say o~foo:.p(1) '|' o~viasuper
s = .sub~new
say s~zz '|' s~m
o~put('unknown', 'return "own unknown" arg(1)')
say o~foo '|' o~nothing:.p
signal on syntax name e
say .quiet~new~anything
e: say condition('o')~code
say .meta~whatever
::class p
::method unknown
  use arg n, a
  return 'p.unk' n 'size' a~size 'items' a~items 'has2' a~hasIndex(2)
::class c subclass p
::method viasuper
  return self~nothing:super
::method put
  self~setMethod(arg(1), arg(2))
::class mix mixinclass object
::method unknown
  return 'mix.unknown' arg(1)
::method m
  return 'mix m'
::class base
::method unknown
  return 'base.unknown' arg(1)
::class sub subclass base inherit mix
::class quiet
::method unknown
::class meta
::method unknown class
  return 'class-side unknown' arg(1)
```

```output
p.unk FOO size 3 items 2 has2 0
p.unk FOO size 0 items 0 has2 0 | p.unk MIXED NAME size 1 items 1 has2 0
p.unk FOO size 1 items 1 has2 0 | p.unk NOTHING size 0 items 0 has2 0
base.unknown ZZ | mix m
own unknown FOO | own unknown NOTHING
91.999
class-side unknown WHATEVER
```

```rexx
call t '.pu~new~zz'
call t '.pu~new~callzz'
call t '.k~new~zz'
call t '.pu~new~unknown("A", .array~of(1))'
.hid~define('unknown')
call t '.hid~new~zz'
src = .array~of('::routine far public', 'return arg(1)~zz')
p = .package~new('far-away-package', src)
say 'from another package:' p~findRoutine('far')~call(.pk~new) p~findRoutine('far')~call(.k~new)
exit
t:
  signal on syntax name e
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
e: say arg(1) '=> error' condition('o')~code
  return
::class pu
::method unknown private
  return 'private unknown' arg(1)
::method callzz
  return self~zz
::class base
::method unknown
  return 'base unknown' arg(1)
::class hid subclass base
::class k subclass base
::method zz private
  return 'k private zz'
::class pk
::method unknown package
  return 'package unknown' arg(1)
```

```output
.pu~new~zz => private unknown ZZ
.pu~new~callzz => private unknown ZZ
.k~new~zz => base unknown ZZ
.pu~new~unknown("A", .array~of(1)) => private unknown UNKNOWN
.hid~new~zz => error 97.1
from another package: package unknown ZZ base unknown ZZ
```

```rexx
say .c~new~foo '|' .c~new~foo(1)
::class c
::method unknown
  use arg n, a
  return a~dimension
```

```output
1 | 1
```

## Messages to a class

r[class.methods.class-side]
A message to a class object is looked up the same way as one to an instance,
with a class-side order in place of the order. The class-side order of a class
`C` starts with `C`, standing for the class methods that `C` declares with
`CLASS`. It goes on with the order of the metaclass of `C`, each class of it
standing for its instance methods, which are class methods of `C`; then the
class-side orders of the superclass of `C` and of its inherited mixin classes,
in the order of `superClasses`. A class that occurs more than once keeps its
last place. The metaclass of `C` is the one `METACLASS` names, otherwise that
of its superclass, otherwise `Class`, and the order of a metaclass is an
ordinary order that ends with `Class` and `Object`. When a subclass has
the metaclass of its superclass, the class methods of the subclass come first,
those of the superclass next, then the methods of the metaclass, and last
those of the inherited mixin classes. Naming another metaclass for the
subclass puts that metaclass in front of the class methods of the superclass
and keeps the metaclass of the superclass behind them. In the example, `SUB`
inherits `MIX` and has the metaclass of `BASE`, `SUB2` names a metaclass of
its own, and `SUB3` declares nothing, so it answers with the class method of
`BASE` and then the method of the metaclass.

```rexx
call show .sub, .sub2, .sub3
exit
show:
  do c over arg(1, 'A')
    say c~id':' c~who
  end
  return
::routine step
  use arg id, obj, scope
  signal on nomethod name last
  return id obj~who:scope
last: return id
::class meta subclass class
::method who
  return step('META', self, super)
::class meta2 subclass class
::method who
  return step('META2', self, super)
::class base metaclass meta
::method who class
  return step('BASE', self, super)
::class mix mixinclass object
::method who class
  return step('MIX', self, super)
::class sub subclass base inherit mix
::method who class
  return step('SUB', self, super)
::class sub2 subclass base metaclass meta2 inherit mix
::method who class
  return step('SUB2', self, super)
::class sub3 subclass base
```

```output
SUB: SUB BASE META MIX
SUB2: SUB2 META2 BASE META MIX
SUB3: BASE META
```

r[class.methods.class-side.change]
The class methods a class has follow the same changes as its order does. A
class that inherits a mixin class at run time gets the class methods of the
mixin class, and loses them with `uninherit`; the class methods of its
subclasses change with it. The instance methods of a metaclass can be changed
with `define` like those of any class, and a class object follows every change
made to its metaclass or to a class of its order, as [any other
object](r:class.methods.late) follows the changes to its class; a class made
afterwards gets them too. [Deviation 110](r:class.methods.deviation.110) has
the example of the changes to a metaclass.

```rexx
say 'start:' t(.c, 'who') t(.c, 'later') t(.d, 'later')
.meta~define('later', 'return "meta later"')
say 'new class:' t(.meta~new('e'), 'later')
say 'before inherit:' t(.c, 'mixcls') t(.sub, 'mixcls')
.c~inherit(.mix)
say 'after inherit:' t(.c, 'mixcls') t(.sub, 'mixcls')
.c~uninherit(.mix)
say 'after uninherit:' t(.c, 'mixcls') t(.sub, 'mixcls')
.sbase~define('later2', 'return "sbase later2"')
.mxm~define('later3', 'return "mxm later3"')
.meta~inherit(.my)
say 'meta inherit:' t(.meta~new('g'), 'four')
say 'new class:' t(.meta~new('f'), 'later2') t(.meta~new('h'), 'later3')
exit
t:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class sbase subclass class
::class mxm mixinclass class
::class my mixinclass class
::method four
  return 'four'
::class meta subclass sbase inherit mxm
::method who
  return 'meta who'
::class c metaclass meta
::class d metaclass meta
::class sub subclass c
::class mix mixinclass object
::method mixcls class
  return 'mixcls'
```

```output
start: meta who - -
new class: meta later
before inherit: - -
after inherit: mixcls mixcls
after uninherit: - -
meta inherit: four
new class: sbase later2 mxm later3
```

r[class.methods.class-side.roles]
A class that stands in a class-side order both as a metaclass and as a class
with class methods occupies one place, the last one. It stands there for its
instance methods if any of its places is that of a metaclass or behind one, and
for its class methods if the last of them is that of a superclass or an
inherited class. Where it stands for both, an instance method comes before a
class method of the same name. So the instance methods that a class gets from
the metaclass of a mixin class don't depend on where INHERIT names that mixin
class. Methods for which it does not stand are not found (`97.1` in the
examples). The metaclass of a class that is a metaclass itself is its superclass
([the rule](r:class.class.metaclass.subclass)), which is behind it for its class methods
alone. `Object` and `Class` are different, as [the root
rule](r:class.methods.class-side.root) says. In the first example, `T` is both
the superclass and the metaclass of `W`. In the second example, `T` is the
superclass of `W` and the metaclass of its mixin class `MX`, which comes later
in the order. In the third, `GREETER` is behind the metaclass of `X`, and `Y`
inherits it.

```rexx
say .w~who
signal on syntax name e
say .w~instmeth
e: say condition('o')~code
::class t subclass class
::method who
  return 'instance method of t'
::method instmeth
  return 'instance only'
::method who class
  return 'class method of t'
::class w subclass t metaclass t
```

```output
class method of t
97.1
```

```rexx
say .w~who
signal on syntax name e
say .w~classmeth
e: say condition('o')~code
::class t mixinclass class
::method who
  return 'instance method of t'
::method who class
  return 'class method of t'
::method classmeth class
  return 'class only'
::class mx mixinclass object metaclass t
::class w subclass t inherit mx
```

```output
instance method of t
97.1
```

```rexx
do c over .array~of(.xy, .yx, .y)
  say c~id':' try(c, 'HI') try(c, 'WHO') try(c, 'CLASSHI')
end
exit
try: procedure
  signal on syntax
  return arg(1)~send(arg(2))
syntax: return condition('o')~code
::class greeter mixinclass class
::method hi
  return 'hi'
::method who
  return 'instance'
::method who class
  return 'class'
::method classhi class
  return 'class hi'
::class meta subclass class inherit greeter
::class x mixinclass object metaclass meta
::class y mixinclass class inherit greeter
::class xy subclass class inherit x y
::class yx subclass class inherit y x
```

```output
XY: hi instance class hi
YX: hi instance 97.1
Y: 97.1 class class hi
```

r[class.methods.class-side.root]
`Object` stands in every class-side order for its class methods and for its
instance methods. `Class`, which is its own metaclass, does so too where its
last place in the order is one that it has as a superclass. In the class-side
order of `Object` itself `Class` comes first, for its instance methods. The
class method `new` that makes classes belongs to `Class`. A metaclass that
inherits a mixin class based on `Object` has `Class` last as the metaclass of
that mixin class, so it finds the `new` of `Object` in its place and can't make
a class: `subclass`, `mixinClass` and a directive that name it raise [`SYNTAX
93.967`](r:class.object.new.own-kind). In the example, `N` inherits such a mixin class, and `M` inherits one
based on `Class`.

```rexx
say .object~instanceMethod('subclass')~scope~id .object~instanceMethod('new')~scope~id
say .k~instanceMethod('new')~scope~id .k~instanceMethod('copy')~scope~id
say .m~instanceMethod('new')~scope~id .n~instanceMethod('new')~scope~id
say .k~subclass('S', .m)~class~id
signal on syntax name e
say .k~subclass('S', .n)~class~id
e: say condition('o')~code
::class k
::class mo mixinclass object
::class mc mixinclass class
::class m subclass class inherit mc
::class n subclass class inherit mo
```

```output
Class Object
Object Class
Class Object
M
93.967
```

## Deviations

r[class.methods.deviation.32]
When the `new` that `enhanced` sends answers an object the class did not
build, correxxt answers that object unchanged, as
[the Deviation 32 rule](r:class.index.deviation.32) states; ooRexx marks the
object enhanced, which changes every object of its class. No method is added
to the object, and the search for the messages to it is the search of its own
class.

```rexx
m = .table~new; m['HI'] = 'return "hi"'
q = .odd~enhanced(m)
say q~class~id q~hasMethod('HI')
::class odd
::method new class
  return 'abc'
```

```output
String 0
```

r[class.methods.deviation.105]
The access check of [the access rule](r:class.methods.search.access) for a
message that START sends is made as for the same message sent by the code that
starts it, as [the Deviation 105 rule](r:dir.method.deviation.105) states;
ooRexx raises `97.2` for every started private message and `97.1` for every
started PACKAGE message.

```rexx
say .vault~new~open
::class vault
::method open unguarded
  m = self~start('code')
  return m~result
::method code private
  return 'private answer'
```

```output
private answer
```

r[class.methods.deviation.110]
An object sees every change made, at any time,
to the methods of its class, of that class's superclasses and of their mixin
classes, by `define`, `defineMethods`, `delete`, `inherit` and `uninherit`
([the rule on changes](r:class.methods.late)): also when the object has
methods of its own from `setMethod` or `enhanced`, and when the class has been
changed before. A class object follows its metaclass in the same way. ooRexx
copies the method table into existing instances. A `define`, `defineMethods`
or `delete` sent to a class, even one that changes nothing, does not reach the
instances that exist already, and no later change reaches them after it: not
to the class, not to its superclasses or their mixin classes, and not
`inherit` or `uninherit`. An object given a method by `setMethod` sees no
later change to its class or to the classes behind it. A class object sees no
change to its metaclass or to the classes behind it that is made after the
class itself (Deviation 110). The first example is the one
of the rule on changes, with a `define` sent to `K` itself and an instance `B`
that is made after it: `A`, `B` and `S` answer alike after every change. The
second example gives an object an own method with `setMethod` and another with
`enhanced`, and changes the class afterwards. The third follows class objects
over changes to their metaclass: two that name it with `METACLASS`, and one
that `enhanced` made from it, which keeps its own method `HELLO` beside the
methods the changes add. The fourth runs the examples of
[the rule on a running method](r:class.methods.running) and
[the rule on a change seen whole](r:class.methods.whole) on one object `O`
made before the changes: its second `M` runs the replacement, and the method
on the other activity finds the new `A` and `B` for it. The fifth makes a
subclass `ASUB` of `A` in the `INIT` of the metaclass of `A`, so before the
`::METHOD` directives of `A` are installed, and sends `M1` to an instance of
`ASUB`: the directives are changes to the table of `A`, so `ASUB` answers both
methods. ooRexx takes the table of `A` into `ASUB` when `ASUB` is made, so its
`ASUB` has neither method: both `hasMethod` calls answer `0` and the send of
`M1` raises error 97.1.

```rexx
a = .k~new
s = .sub~new
call show 'start'
.k~define('one', 'return "o1"')
b = .k~new
call show 'k define one'
.base~define('two', 'return "t"')
call show 'base define two'
.mx~define('three', 'return "h"')
call show 'mixin define three'
.k~inherit(.my)
call show 'k inherit my'
.k~uninherit(.mx)
call show 'k uninherit mx'
.k~define('one', 'return "o2"')
.base~define('two', 'return "T"')
call show 'k define one again'
exit
show:
  say arg(1)':'
  do n over 'ONE TWO THREE FOUR'~makearray(' ')
    say ' ' n f(a, n)'/'f(b, n)'/'f(s, n)
  end
  return
f:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class base
::class mx mixinclass object
::class my mixinclass object
::method four
  return 'f'
::class k subclass base inherit mx
::class sub subclass k
```

```output
start:
  ONE -/-/-
  TWO -/-/-
  THREE -/-/-
  FOUR -/-/-
k define one:
  ONE o1/o1/o1
  TWO -/-/-
  THREE -/-/-
  FOUR -/-/-
base define two:
  ONE o1/o1/o1
  TWO t/t/t
  THREE -/-/-
  FOUR -/-/-
mixin define three:
  ONE o1/o1/o1
  TWO t/t/t
  THREE h/h/h
  FOUR -/-/-
k inherit my:
  ONE o1/o1/o1
  TWO t/t/t
  THREE h/h/h
  FOUR f/f/f
k uninherit mx:
  ONE o1/o1/o1
  TWO t/t/t
  THREE -/-/-
  FOUR f/f/f
k define one again:
  ONE o2/o2/o2
  TWO T/T/T
  THREE -/-/-
  FOUR f/f/f
```

```rexx
a = .k~new
a~give('OWN', 'return "own"')
a~give('ONE', 'return "a one"')
e = .k~enhanced(.directory~new~~put('return "en"', 'EN'))
.k~define('ONE', 'return "o1"')
.base~define('TWO', 'return "t"')
.k~delete('ONE')
.k~define('THREE', 'return "h"')
say t(a, 'OWN') t(a, 'ONE') t(a, 'TWO') t(a, 'THREE')
say t(e, 'EN') t(e, 'ONE') t(e, 'TWO') t(e, 'THREE')
.k~define('ONE', 'return "k1"')
a~drop('ONE')
say t(a, 'ONE')
exit
t:
  signal on syntax name x
  return arg(1)~send(arg(2))
x: return '-'
::class base
::class k subclass base
::method give
  self~setMethod(arg(1), arg(2))
::method drop
  self~unsetMethod(arg(1))
```

```output
own a one t h
en - t h
k1
```

```rexx
e = .meta~enhanced(.directory~new~~put('return "hi"', 'HELLO'), 'E')
say t(.c, 'who') t(.c, 'later') t(.d, 'later')
say t(e, 'hello') t(e, 'later')
.meta~define('later', 'return "later"')
say t(.c, 'later') t(.d, 'later')
say t(e, 'hello') t(e, 'later')
.sbase~define('later2', 'return "sbase later2"')
.mxm~define('later3', 'return "mxm later3"')
say t(.c, 'later2') t(.d, 'later3')
say t(e, 'hello') t(e, 'later2') t(e, 'later3')
.meta~inherit(.my)
say t(.c, 'four') t(.d, 'four') t(e, 'four')
exit
t:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class sbase subclass class
::class mxm mixinclass class
::class my mixinclass class
::method four
  return 'four'
::class meta subclass sbase inherit mxm
::method who
  return 'meta who'
::class c metaclass meta
::class d metaclass meta
```

```output
meta who - -
hi -
later later
hi later
sbase later2 mxm later3
hi sbase later2 mxm later3
four four four
```

```rexx
o = .k~new
say o~m
say o~m
say o~two
say t(o, 'TWO')
w = .w~new
r = w~start('watch', o)
w~waitStarted
table = .directory~new
table['A'] = 'return "a2"'
table['B'] = 'return "b2"'
.k~defineMethods(table)
w~release
say r~result
exit
t:
  signal on syntax name e
  return arg(1)~send(arg(2))
e: return '-'
::class k inherit mx
::method m
  .k~define('M', 'return "new"')
  x = gc('force')
  return 'old'
::method a
  return 'a1'
::method b
  return 'b1'
::class mx mixinclass object
::method two
  .k~uninherit(.mx)
  x = gc('force')
  return 'two ran on'
::class w
::method init
  expose started released
  started = 0
  released = 0
::method watch unguarded
  expose started released
  use arg o
  before = o~a o~b
  started = 1
  guard on when released = 1
  return before '->' o~a o~b
::method waitStarted unguarded
  expose started
  guard on when started = 1
::method release unguarded
  expose released
  released = 1
```

```output
old
new
two ran on
-
a1 b1 -> a2 b2
```

```rexx
o = .asub~new
say o~hasMethod('M1') o~hasMethod('M2')
say o~m1 o~m2
::class Meta subclass class
::method init
  forward class (super) continue
  if self~id = 'A' then .environment~asub = self~subclass('ASUB')
::class A metaclass Meta
::method m1
  return 'a1'
::method m2
  return 'a2'
```

```output
1 1
a1 a2
```

r[class.methods.deviation.117]
`delete` of a name that `define` hid with `.nil` as the method ends the hiding
at once: the name is looked up in the classes behind from then on, as it is
after a `delete` of a name that `define` hid with no method. ooRexx keeps the
name hidden after the `delete`, for the objects made later as well, until the
table of the class is changed again, by a `define` of another name for instance.
The example sends the name before the `delete`, after it and after a later
`define` of another name.

```rexx
.sub~define('m', .nil)
say t(.sub~new, 'm')
.sub~delete('m')
say t(.sub~new, 'm')
.sub~define('q', 'return 1')
say t(.sub~new, 'm')
exit
t:
  return arg(1)~send(arg(2))
::class base
::method m
  return 'base m'
::class sub subclass base
::method unknown
  return 'unknown' arg(1)
```

```output
unknown M
base m
base m
```

r[class.methods.deviation.323]
A class object keeps a method that `setMethod` gave it when the class, or a class
it is a subclass of, is sent `inherit` or `uninherit`, as it does after a
`define`, a `delete` and a `subclass`, and as an instance of the class keeps its
own methods after each of these. In ooRexx the class object loses the method at
an `inherit` or an `uninherit`, without an error, and the name is looked up in the
classes from then on. The example sends the name after each message; the last one
goes to the superclass of the class that has the method.

```rexx
say 'define' .a~go('define', 'X', 'return 1')
say 'inherit' .b~go('inherit', .m)
say 'uninherit' .c~go('uninherit', .n)
say 'before' .d~go('later')
.e~inherit(.m)
say 'superclass inherits' .d~who
::class m mixinclass object
::class n mixinclass object
::class k
::method who class
  return 'class'
::method later class
::method go class
  use arg message
  self~setMethod('WHO', 'return "own"')
  self~sendWith(message, arg(2, 'A'))
  return self~who
::class a subclass k
::class b subclass k
::class c subclass k inherit n
::class e subclass k
::class d subclass e
```

```output
define own
inherit own
uninherit own
before own
superclass inherits own
```
