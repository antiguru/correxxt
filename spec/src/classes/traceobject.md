---
element: "TraceObject"
kind: class
rexxref: "Builtin Classes > Utility Classes > TraceObject Class; Builtin Classes > Utility Classes > TraceObject Class > activate (Class Method); Builtin Classes > Utility Classes > TraceObject Class > collector (Class Method); Builtin Classes > Utility Classes > TraceObject Class > collector= (Class Method); Builtin Classes > Utility Classes > TraceObject Class > counter (Class Method); Builtin Classes > Utility Classes > TraceObject Class > makeStringImpl (Class Method); Builtin Classes > Utility Classes > TraceObject Class > new (Class Method); Builtin Classes > Utility Classes > TraceObject Class > notify (Class Method); Builtin Classes > Utility Classes > TraceObject Class > notify= (Class Method); Builtin Classes > Utility Classes > TraceObject Class > option (Class Method); Builtin Classes > Utility Classes > TraceObject Class > option= (Class Method); Builtin Classes > Utility Classes > TraceObject Class > setMakeString (Class Method); Builtin Classes > Utility Classes > TraceObject Class > unsetMakeString (Class Method); Builtin Classes > Utility Classes > TraceObject Class > compareTo; Builtin Classes > Utility Classes > TraceObject Class > makeString"
deviations: [7, 109, 184, 291]
---

# TraceObject

Every line that [TRACE](r:instr.trace.destination) writes is first an object,
a `TraceObject`: a [`StringTable`](stringtable.md) whose entries describe the
line, the code that produced it and the moment, and whose string value is the
text of the line. The object, and not its text, is what the trace destination
receives. The class lets a program choose how the text is formatted (the
`option`), see every line as an object while the program runs (`notify`) or
afterwards (`collector`), and replace the formatting altogether
(`setMakeString`).

The class methods live on the class object, as the attributes of a singleton
do: `.traceobject~option = 'S'` sets one. The instance methods are
`makeString` and `compareTo`; everything else an instance answers is that of
`StringTable` and its entries. This page links the rules of [the TRACE
instruction](r:instr.trace.line) for what a trace line says and for where it
goes. [Deviation 7](r:instr.trace.deviation.7) covers the order in which
concurrent activities' lines arrive. The [TRACE destination
rule](r:instr.trace.destination) describes a line the destination refuses.
[Deviation 109](r:class.index.deviation.109) applies to every argument below
that is read as a string.

## The class

r[class.traceobject.creation]
`TraceObject` is a class whose only superclass is `StringTable`; it inherits no
mixin class of its own ([the hierarchy rule](r:class.index.hierarchy)), and no
class of the library is its subclass. Its instance side defines `compareTo` and
`makeString`. The class side answers `activate`, `collector`, `collector=`,
`counter`, `makeStringImpl`, `new`, `notify`, `notify=`, `option`, `option=`,
`setMakeString` and `unsetMakeString`. A subclass of `TraceObject` has class
attributes of its own: its `new` counts with its own `counter`, from `0`, sends
`append` to its own `collector`, and its instances' `makeString` follows its own
`option` and `setMakeString`. The interpreter makes the objects for trace lines
with `TraceObject` itself, so the attributes of a subclass do not affect them.
This applies to a class made with [`subclass`](r:class.class.subclass) as well
as one declared by `::CLASS` ([Deviation 184](r:class.traceobject.deviation.184)).

```rexx
t = .traceobject
say t~superclasses~items t~superclass~id t~subclasses~items
say t~isSubclassOf(.stringtable) t~isSubclassOf(.directory)
s = t~methods(.nil)
names = .array~new
do while s~available
  names~append(s~index)
  s~next
end
say names~sort~makeString('l', ' ')
list = 'ACTIVATE COLLECTOR COLLECTOR= COUNTER MAKESTRINGIMPL NEW NOTIFY',
  'NOTIFY= OPTION OPTION= SETMAKESTRING UNSETMAKESTRING NOSUCH'
do n over list~makearray(' ')
  say n t~hasMethod(n)
end
```

```output
1 StringTable 0
1 0
COMPARETO MAKESTRING
ACTIVATE 1
COLLECTOR 1
COLLECTOR= 1
COUNTER 1
MAKESTRINGIMPL 1
NEW 1
NOTIFY 1
NOTIFY= 1
OPTION 1
OPTION= 1
SETMAKESTRING 1
UNSETMAKESTRING 1
NOSUCH 0
```

```rexx
t = .traceobject
c = .array~new
t~collector = c
s = .sub~new
say s~class~id s~items t~counter c~items .sub~counter .sub~option
t~collector = .nil
.sub~option = 'S'
s~traceline = 'abc'; s~thread = 1; s~invocation = 2
say '['s~makeString']' t~option
n = .array~new
.sub~notify = n
.traceoutput~destination(.output)
trace r
x = 1
trace off
say .sub~counter t~counter n~items
.sub~notify = .nil
.sub~option = 'N'
::class sub subclass traceobject
```

```output
SUB 3 0 0 1 N
[[T1  I2 ]               abc] N
    14 *-* x = 1
       >>>   "1"
    15 *-* trace off
1 3 0
```

r[class.traceobject.new]
`new` makes a `TraceObject` with three entries: `NUMBER`, the number of the
object, which is the `counter` after the count has gone up by one, `OPTION`, the
`option` at that moment, and `TIMESTAMP`, a `DateTime`. The interpreter makes
the objects for trace lines in the same way and then adds more entries, as [the
entries rule](r:class.traceobject.entries) says. When a `collector` is set,
`new` sends it `append` with the new object. `new` takes at most one argument,
the size hint that [`new` of `StringTable`](r:class.stringtable.new) takes, with
the same check: a value that is not a whole number of at least `0` raises
`SYNTAX 93.923`, and two arguments raise `SYNTAX 93.902`. A `new` that raises
makes no object: the `counter` does not go up and no collector receives
`append`.

```rexx
t = .traceobject
say t~counter
n = t~new
say n~class~id n~items t~counter n~allIndexes~sort~makeString('l', ' ')
say n~number n~option n~timestamp~class~id
m = t~new(7)
say m~number t~counter
a = .array~new
t~collector = a
x = t~new
say a~items (a[1] == x) t~counter
t~collector = .nil
signal on syntax name bad
y = t~new(1, 2)
say 'not reached'
bad: say condition('o')~code
```

```output
0
TraceObject 3 1 NUMBER OPTION TIMESTAMP
1 N DateTime
2 2
1 1 3
93.902
```

```rexx
t = .traceobject
c = .array~new
t~collector = c
do a over .array~of(-1, 1.5, 'x', 4)
  call one a
end
t~collector = .nil
say c~items t~counter
exit
one: procedure
  use arg a
  signal on syntax name bad
  x = .traceobject~new(a)
  say '['a'] =>' x~number
  return
bad: say '['a'] =>' condition('o')~code
  return
```

```output
[-1] => 93.923
[1.5] => 93.923
[x] => 93.923
[4] => 1
1 1
```

r[class.traceobject.lines]
A line of trace output is made like this. The interpreter makes the object
with `new`, so that a `collector` sees it first, with only the three entries
of `new`; it adds the other entries; a `notify` object then receives the
complete object with `append`; and last the object is sent to the trace
destination with `lineout`. The destination reads the line through
`makeString`, which is what the string value of the object means for every
use that needs a string. The same `TraceObject` is delivered to all three.

```rexx
.traceoutput~destination(.sink~new)
a = .array~new
b = .array~new
.environment['COLLECTED'] = a
.environment['NOTIFIED'] = b
.traceobject~collector = .rec~new('collect', 'COLLECTED')
.traceobject~notify = .rec~new('notify', 'NOTIFIED')
trace r
x = 1
trace off
.traceobject~collector = .nil
.traceobject~notify = .nil
n = .traceobject~new
say 'say gives' '['n~~put('shown', 'TRACELINE')']' '['n~string']'
::class rec
::method init
  expose name key
  use arg name, key
::method append
  expose name key
  use arg o
  .environment[key]~append(o)
  .output~lineout(name 'append' o~items o~number)
::class sink
::method lineout
  use arg line
  a = .environment['COLLECTED']
  b = .environment['NOTIFIED']
  .output~lineout('destination' line~class~id '['line~makeString']',
    (line == a~lastItem) (line == b~lastItem))
  return 0
```

```output
collect append 3 1
notify append 8 1
destination TraceObject [     9 *-* x = 1] 1 1
collect append 3 2
notify append 8 2
destination TraceObject [       >>>   "1"] 1 1
collect append 3 3
notify append 8 3
destination TraceObject [    10 *-* trace off] 1 1
say gives [shown] [a TraceObject]
```

r[class.traceobject.entries]
A traced line has the entries `INTERPRETER`, `INVOCATION` and `THREAD`, the
numbers of the interpreter, the invocation and the activity of the traced code
as [`RexxContext`](r:class.rexxcontext.numbers) gives them, `NUMBER`, `OPTION`
and `TIMESTAMP` as [`new`](r:class.traceobject.new) makes them, `TRACELINE`, the
text of the line in the `N` format, and `STACKFRAME`, a `StringTable` that
describes the level that produced the line with the entries `ARGUMENTS`,
`EXECUTABLE`, `INVOCATION`, `LINE`, `NAME`, `TARGET`, `TRACELINE` and `TYPE`,
which answer what the [`StackFrame`](stackframe.md) methods of the same names
answer. A line traced in a method adds `ATTRIBUTEPOOL`, `HASSCOPELOCK`,
`ISGUARDED`, `RECEIVER` and `SCOPELOCKCOUNT`, and the line that announces a
method or a routine, flagged `>I>`, adds `CALLERSTACKFRAME`, the frame of the
code that called it, which is the second one of the announced code's own
[`stackFrames`](r:class.rexxcontext.stackframes). A line that shows a variable
being read or assigned adds `VARIABLE`, a `StringTable` with the entries `NAME`,
`VALUE` and `ASSIGNMENT`, which is `1` for an assignment and `0` for a read. Which clause the `STACKFRAME` of the `>I>`
line, and of the `<I<` line that ends a method or a routine, shows, in its `LINE`
and its `TRACELINE`, how far that `TRACELINE` is indented, and the values of
`HASSCOPELOCK` and `SCOPELOCKCOUNT` of the lines that follow an `EXPOSE` in a
method, are not specified. The `NAME` of the `STACKFRAME` of a `>I>` line is what
[`name`](r:class.stackframe.name) answers for the level it announces, the name a
routine was called by or the message name of a method, and its `ARGUMENTS`
are the arguments the level was called with, also where the package's `::OPTIONS
TRACE` announces it before its first clause runs. The first example shows
each set of entries once, with the first word of the line that has it, the
second the `NAME` of the announcements, and the third compares the caller with
the `stackFrames`.

```rexx
.traceoutput~destination(.sink~new)
.traceobject~notify = .rec~new
trace i
x = 1
y = x + 1
call plain
z = .o~new~m
trace off
.traceobject~notify = .nil
exit
::routine plain
  trace i
  q = 2
::class o
::method m
  trace i
  w = 3
  return 1
::class sink
::method lineout
  return 0
::class rec
::method init
  expose seen
  seen = .stringtable~new
::method append
  expose seen
  use arg o
  key = o~allIndexes~sort~makeString('l', ' ')
  if seen~hasIndex(key) then return
  seen[key] = 1
  say o~traceline~word(1)
  line = '  '
  do w over key~makearray(' ')
    if line~length + w~length > 60 then do
      say line
      line = '  '
    end
    line = line w
  end
  say line
  sf = o~stackframe
  say '  STACKFRAME' sf~class~id sf~type
  if o~traceline~word(1) \= '>I>' then say '  line' sf~line
  if o~hasIndex('VARIABLE') then do
    v = o~variable
    say '  VARIABLE' v~allIndexes~sort~makeString('l', ' '),
        v~name v~assignment
  end
  if o~hasIndex('CALLERSTACKFRAME') then do
    c = o~callerstackframe
    say '  CALLERSTACKFRAME' c~class~id c~type c~line
  end
```

```output
4
   INTERPRETER INVOCATION NUMBER OPTION STACKFRAME THREAD
   TIMESTAMP TRACELINE
  STACKFRAME StringTable PROGRAM
  line 4
>=>
   INTERPRETER INVOCATION NUMBER OPTION STACKFRAME THREAD
   TIMESTAMP TRACELINE VARIABLE
  STACKFRAME StringTable PROGRAM
  line 4
  VARIABLE ASSIGNMENT NAME VALUE X 1
>I>
   CALLERSTACKFRAME INTERPRETER INVOCATION NUMBER OPTION
   STACKFRAME THREAD TIMESTAMP TRACELINE
  STACKFRAME StringTable ROUTINE
  CALLERSTACKFRAME StringTable PROGRAM 6
>I>
   ATTRIBUTEPOOL CALLERSTACKFRAME HASSCOPELOCK INTERPRETER
   INVOCATION ISGUARDED NUMBER OPTION RECEIVER SCOPELOCKCOUNT
   STACKFRAME THREAD TIMESTAMP TRACELINE
  STACKFRAME StringTable METHOD
  CALLERSTACKFRAME StringTable PROGRAM 7
17
   ATTRIBUTEPOOL HASSCOPELOCK INTERPRETER INVOCATION
   ISGUARDED NUMBER OPTION RECEIVER SCOPELOCKCOUNT STACKFRAME
   THREAD TIMESTAMP TRACELINE
  STACKFRAME StringTable METHOD
  line 17
>=>
   ATTRIBUTEPOOL HASSCOPELOCK INTERPRETER INVOCATION
   ISGUARDED NUMBER OPTION RECEIVER SCOPELOCKCOUNT STACKFRAME
   THREAD TIMESTAMP TRACELINE VARIABLE
  STACKFRAME StringTable METHOD
  line 17
  VARIABLE ASSIGNMENT NAME VALUE W 1
```

```rexx
log = .array~new
.traceobject~option = 'P'
.traceobject~collector = log
call oha
call 'Oha' 7
x = .o~new~m(4, 5)
.traceobject~collector = .nil
do t over log
  if t~traceline~word(1) = '>I>' then
    say t~stackframe~type t~stackframe~name t~stackframe~arguments~items
end
exit
::routine oha
  return
::class o
::method m
  return 1
::options trace label
```

```output
ROUTINE OHA 0
ROUTINE Oha 1
METHOD M 2
```

```rexx
.local~called = .array~new
log = .array~new
.traceobject~option = 'P'
.traceobject~collector = log
x = .o~new~m
.message~new(x, 'm')~send
.traceobject~collector = .nil
do t over log
  if t~traceline~word(1) = '>I>' then
    say t~stackframe~name (t~callerstackframe~name == .called~delete(1))
end
exit
::class o
::method init
  .called~append(.context~stackFrames[2]~name)
::method m
  .called~append(.context~stackFrames[2]~name)
  return self
::options trace label
```

```output
INIT 1
M 1
M 1
```

## Class attributes

r[class.traceobject.collector]
`collector` answers the object that is sent `append` with each `TraceObject`
at the moment it is made, `.nil` when there is none, which is the setting at
the start. `collector=` takes that object, any object, or `.nil` to stop the
collecting. It takes exactly one argument: none raises `SYNTAX 93.903` and two
`93.902`. A collector sees the object with the three entries of `new` only;
the others are added afterwards and are there when the program reads the
object later.

```rexx
t = .traceobject
say t~collector~isNil
a = .array~new
t~collector = a
.traceoutput~destination(.output)
trace r
x = 1
trace off
t~collector = .nil
say a~items (t~collector == .nil) a[1]~items
do o over a
  say '['o~traceline']' o~option
end
call try 't~collector(1)'
call try 't~"COLLECTOR="'
call try 't~"COLLECTOR="(1, 2)'
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
1
     7 *-* x = 1
       >>>   "1"
     8 *-* trace off
3 1 8
[     7 *-* x = 1] N
[       >>>   "1"] N
[     8 *-* trace off] N
t~collector(1) => 93.902
t~"COLLECTOR=" => 93.903
t~"COLLECTOR="(1, 2) => 93.902
```

r[class.traceobject.notify]
`notify` and `notify=` work like `collector` and `collector=`, with the
difference that the object is sent `append` when the `TraceObject` is
complete, after any collector and before the line goes to the destination, as
[the lines rule](r:class.traceobject.lines) says. Its default is `.nil`.

```rexx
t = .traceobject
say t~notify~isNil
b = .array~new
t~notify = b
.traceoutput~destination(.output)
trace r
x = 1
trace off
t~notify = .nil
say b~items (t~notify == .nil) b[1]~items
call try 't~"NOTIFY="'
call try 't~"NOTIFY="(1, 2)'
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
1
     7 *-* x = 1
       >>>   "1"
     8 *-* trace off
3 1 8
t~"NOTIFY=" => 93.903
t~"NOTIFY="(1, 2) => 93.902
```

r[class.traceobject.counter]
`counter` answers how many `TraceObject` objects have been made, those that
`new` makes and those made for the lines of trace output, and is `0` before the
first. It takes no argument. `activate` answers no value: it sets the `counter`
to `0`, the `option` to `N` and the `collector` and `notify` to `.nil`, and
takes away a method that `setMakeString` gave, as `unsetMakeString` does. It
accepts any arguments and does not use them.

```rexx
t = .traceobject
say t~counter
.traceoutput~destination(.output)
trace r
x = 1
trace off
say t~counter
n = t~new
say t~counter n~number
t~option = 'S'
t~collector = .array~new
t~activate
say t~option t~counter t~collector~isNil t~notify~isNil
call try 't~counter(1)'
call try 'r = t~activate'
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
0
     5 *-* x = 1
       >>>   "1"
     6 *-* trace off
3
4 4
N 0 1 1
t~counter(1) => 93.902
r = t~activate => 91.999
```

```rexx
t = .traceobject
t~setMakeString('return "custom"')
t~activate
n = t~new~~put('line', 'TRACELINE')
say '['n~makeString']' t~counter
t~activate(1, 2)
say t~counter
```

```output
[line] 1
0
```

r[class.traceobject.option]
`option` answers the setting that chooses the format of the trace lines, one
of `N`, `T`, `S`, `F` and `P`, and `N` at the start. `option=` reads its
argument by its [full string value](r:conv.string.object) and keeps the first
character in upper case if it is one of `n`, `t`, `s`, `f` or `p`, so that
`Normal`, `Thread`, `Standard`, `Full` and `Profiling` or `Probing` can be
written as words; the rest of the string is not examined. An object can
provide the option through `REQUEST('STRING')` or, if that produces no
string, through `STRING`. `.nil` reads as `The NIL object` and sets the
option to `T`. A string that does not begin with one of the five letters,
the null string included, raises `SYNTAX 93.914`. `option=` takes no more
than its first argument into account.
Whether the argument, or what its `request` answers, is a string is a property
of its class, and no message is sent to it for that.

```rexx
t = .traceobject
say t~option
do v over 'n Normal thread Standard FULL profiling probing tx'~makearray(' ')
  t~option = v
  say v '=>' t~option
end
call try '"x"'
call try '""'
call try '5'
call try '" s"'
say t~option
t~option = 'N'
exit
try:
  signal on syntax name bad
  interpret '.traceobject~option =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
N
n => N
Normal => N
thread => T
Standard => S
FULL => F
profiling => P
probing => P
tx => T
"x" => 93.914
"" => 93.914
5 => 93.914
" s" => 93.914
T
```

```rexx
t = .traceobject
t~option = .both~new
say t~option
t~option = .stringOnly~new
say t~option
t~option = .badRequest~new
say t~option
t~option = .nil
say t~option
signal on syntax name bad
t~option = .badOption~new
exit
bad:
say condition('o')~code t~option
::class both
::method makeString
  say 'makeString'
  return 'Full'
::method string
  say 'unused STRING'
  return 'Normal'
::class stringOnly
::method string
  say 'STRING'
  return 'Standard'
::class badRequest
::method request
  say 'REQUEST' arg(1)
  return .object~new
::method string
  say 'fallback STRING'
  return 'Profiling'
::class badOption
::method string
  return 'Invalid'
```

```output
makeString
F
STRING
S
REQUEST STRING
fallback STRING
P
T
93.914 T
```

```rexx
.local~log = ''
.traceobject~option = .giver~new
say .traceobject~option
signal on syntax name bad
.traceobject~option = .lost~new
bad: say condition('o')~code .traceobject~option
say 'isInstanceOf sent' .local~log~words 'times'
.traceobject~option = 'N'
::class claims
::method isInstanceOf
  .local~log = .local~log 'isInstanceOf'
  return 1
::class giver subclass claims
::method request
  return .claims~new
::method string
  return 'Thread'
::class lost
::method string
  return .claims~new
```

```output
T
93.914 T
isInstanceOf sent 0 times
```

r[class.traceobject.sends]
These are the messages that the methods of `TraceObject` send to objects that a
subclass can observe. `new` sends the new object `init` with the arguments of
`new`, as [the `new` of `Class`](r:class.index.new) does; then, when the object
is made, it sends the object `[]=` three times, for `TIMESTAMP`, `OPTION` and
`NUMBER` in this order, with the value first and the name second, and then, if
there is a `collector`, sends that `append`. It does not send the class
`counter`, `option` or `collector`: it reads the attributes of its own class
directly, so that an override of those methods in a subclass is not run by
`new`, and the `notify` object is sent `append` only for the objects that [the
interpreter makes](r:class.traceobject.lines) for lines of trace output. The
`makeString` of an instance, and every conversion of the object to a string
that is not a call of `string`, send the class of the object `makeStringImpl`
with the object and no other argument, so that a subclass is asked first;
`makeStringImpl` then sends the object the messages that [its sends
rule](r:class.traceobject.makestringimpl.sends) gives. `compareTo` sends `[]`
with `NUMBER` to each of the two objects. `string` sends nothing. The example
subclass shows each message by a line that its overriding method writes.

```rexx
.sub~collector = .log~new
.sub~notify = .log~new
say 'new'
o = .sub~new
say 'new(7)'
o2 = .sub~new(7)
say 'makeString'
say o~makeString
say 'concatenation'
say 'x'o
say 'string'
say o~string
say 'compareTo'
say o~compareTo(o2)
say 'class attributes read directly'
say .sub~counter .sub~option
say 'after setMakeString'
.sub~setMakeString('return "custom"')
say o~makeString
::class sub subclass traceobject
::method makeStringImpl class
  say '  makeStringImpl' self~id arg(1)~class~id arg()
  forward class (super)
::method counter class
  say '  counter'
  forward class (super)
::method option class
  say '  option'
  forward class (super)
::method collector class
  say '  collector'
  forward class (super)
::method notify class
  say '  notify'
  forward class (super)
::method init
  say '  init' arg()
  forward class (super)
::method '[]='
  say '  []=' arg(2)
  forward class (super)
::method '[]'
  say '  []' arg(1)
  forward class (super)
::method put
  say '  put'
  forward class (super)
::class log
::method append
  say '  append' arg(1)~items
```

```output
new
  init 0
  []= TIMESTAMP
  []= OPTION
  []= NUMBER
  append 3
new(7)
  init 1
  []= TIMESTAMP
  []= OPTION
  []= NUMBER
  append 3
makeString
  makeStringImpl SUB SUB 1
  [] TRACELINE
?
concatenation
  makeStringImpl SUB SUB 1
  [] TRACELINE
x?
string
a SUB
compareTo
  [] NUMBER
  [] NUMBER
-1
class attributes read directly
  counter
  option
2 N
after setMakeString
  makeStringImpl SUB SUB 1
custom
```

r[class.traceobject.arguments]
`collector`, `notify`, `counter`, `option` and `unsetMakeString` take no
argument: any argument, an omitted one in front of another included, raises
`SYNTAX 93.902`. `option=` needs one argument and reads the first, as [the
option rule](r:class.traceobject.option) says, so that it raises `SYNTAX 93.914`
for no argument and for an omitted first argument, the way it does for the null
string, and takes a good first argument with any second one, an omitted one
too, without a message. The example makes each call and shows its error code, or
that there was none; the setters `collector=` and `notify=` are in the rules of
[the collector](r:class.traceobject.collector) and [the
notify](r:class.traceobject.notify) attributes.

```rexx
t = .traceobject
do m over 'collector notify counter option unsetMakeString'~makeArray(' ')
  call try 't~'m
  call try 't~'m'(1)'
  call try 't~'m'(, 1)'
end
call try 't~"OPTION="'
call try 't~"OPTION="(,)'
call try 't~"OPTION="(, "F")'
call try 't~"OPTION="("F", 2)'
call try 't~"OPTION="("x", 2)'
call try 't~"OPTION="("F", )'
say t~option
t~option = 'N'
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=> no error, answers' rr
  return
bad: if condition('o')~code == 91.999 then say arg(1) '=> no error, no answer'
  else say arg(1) '=>' condition('o')~code
  return
```

```output
t~collector => no error, answers The NIL object
t~collector(1) => 93.902
t~collector(, 1) => 93.902
t~notify => no error, answers The NIL object
t~notify(1) => 93.902
t~notify(, 1) => 93.902
t~counter => no error, answers 0
t~counter(1) => 93.902
t~counter(, 1) => 93.902
t~option => no error, answers N
t~option(1) => 93.902
t~option(, 1) => 93.902
t~unsetMakeString => no error, no answer
t~unsetMakeString(1) => 93.902
t~unsetMakeString(, 1) => 93.902
t~"OPTION=" => 93.914
t~"OPTION="(,) => 93.914
t~"OPTION="(, "F") => 93.914
t~"OPTION="("F", 2) => no error, no answer
t~"OPTION="("x", 2) => 93.914
t~"OPTION="("F", ) => no error, no answer
F
```

r[class.traceobject.makestringimpl]
`makeStringImpl` answers the text of one `TraceObject`, which it takes as its
one argument, in the format that the `option` names. With `N` it is the
`TRACELINE` entry, or `?` when the object has none. With `T` the number of the
thread is put inside the flag of the trace line: after the first two characters
of `*-*`, so that it reads `*-1*`, and likewise `>>1>`; this describes the
lines that the interpreter makes, and where the number goes in any other text
that a program sets as `TRACELINE` is not specified here. With `S` the line is
preceded by `[T`, the thread number padded to three columns and at least one
blank, `I` and the invocation number padded to two columns, `]` and fifteen
blanks. With `F` the prefix is `[R`, the interpreter number padded to four
columns and at least one blank, `T`, the thread number in the same way, `I`,
the invocation number padded to four columns, `]` and eighteen blanks. With `P`
the entry `OPTION` of the object chooses the format: a value equal, as the `=`
operator compares, to `N` or `P` gives that of `N`, `T` that of `T` and `S`
that of `S`, and any other value, the lower-case letters and the null string
included, that of `F`; an object without an `OPTION` entry is formatted like
`N`. [The line of a method](r:class.traceobject.makestringimpl.method) carries
more fields in the prefix. `makeStringImpl` raises `SYNTAX 93.901` with no
argument, `93.902` with two and `93.924` for a string argument, and a call with
two arguments of which the first is a string raises one of them, as [the
precedence rule](r:conv.error.precedence) says; [the next
rule](r:class.traceobject.makestringimpl.sends) gives the reading of the
argument. A `StringTable` without entries gives `?`.

```rexx
t = .traceobject
do o over 'N T S F P'~makearray(' ')
  t~option = o
  say 'option' o
  do th over '1 12 123 1234'~makearray(' ')
    do line over '    11 *-* x = 1', '       >>>   "1"'
      n = t~new
      n~traceline = line
      n~thread = th; n~invocation = th; n~interpreter = th
      say '['t~makeStringImpl(n)']'
    end
  end
end
t~option = 'N'
n = t~new
say '['t~makeStringImpl(n)']' '['t~makeStringImpl(.stringtable~new)']'
call try 't~makeStringImpl'
call try 't~makeStringImpl(n, n)'
call try 't~makeStringImpl(1)'
call try "t~makeStringImpl(.stringtable~new, 1)"
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
option N
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
option T
[    11 *-1* x = 1]
[       >>1>   "1"]
[    11 *-12* x = 1]
[       >>12>   "1"]
[    11 *-123* x = 1]
[       >>123>   "1"]
[    11 *-1234* x = 1]
[       >>1234>   "1"]
option S
[[T1  I1 ]                   11 *-* x = 1]
[[T1  I1 ]                      >>>   "1"]
[[T12 I12]                   11 *-* x = 1]
[[T12 I12]                      >>>   "1"]
[[T123 I123]                   11 *-* x = 1]
[[T123 I123]                      >>>   "1"]
[[T1234 I1234]                   11 *-* x = 1]
[[T1234 I1234]                      >>>   "1"]
option F
[[R1   T1   I1   ]                      11 *-* x = 1]
[[R1   T1   I1   ]                         >>>   "1"]
[[R12  T12  I12  ]                      11 *-* x = 1]
[[R12  T12  I12  ]                         >>>   "1"]
[[R123 T123 I123 ]                      11 *-* x = 1]
[[R123 T123 I123 ]                         >>>   "1"]
[[R1234 T1234 I1234]                      11 *-* x = 1]
[[R1234 T1234 I1234]                         >>>   "1"]
option P
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
[    11 *-* x = 1]
[       >>>   "1"]
[?] [?]
t~makeStringImpl => 93.901
t~makeStringImpl(n, n) => 93.902
t~makeStringImpl(1) => 93.924
t~makeStringImpl(.stringtable~new, 1) => 93.902
```

> **Note.** The option applies to the lines a program traces, as the next
> example shows for each setting, with the numbers of the first level of the
> program.

```rexx
.traceoutput~destination(.output)
do o over 'N T S F P'~makearray(' ')
  .traceobject~option = o
  say 'option' o
  trace r
  x = 1
  trace off
end
.traceobject~option = 'N'
```

```output
option N
     6 *-*   x = 1
       >>>     "1"
     7 *-*   trace off
option T
     6 *-1*   x = 1
       >>1>     "1"
     7 *-1*   trace off
option S
[T1  I1 ]                    6 *-*   x = 1
[T1  I1 ]                      >>>     "1"
[T1  I1 ]                    7 *-*   trace off
option F
[R1   T1   I1   ]                       6 *-*   x = 1
[R1   T1   I1   ]                         >>>     "1"
[R1   T1   I1   ]                       7 *-*   trace off
option P
```

> **Note.** The `P` setting writes no line to the destination, but the objects
> are still made, collected and notified, as the next example shows.

```rexx
.traceoutput~destination(.output)
a = .array~new
.traceobject~collector = a
.traceobject~notify = .array~new
.traceobject~option = 'P'
trace r
x = 1
trace off
.traceobject~option = 'N'
.traceobject~collector = .nil
n = .traceobject~notify
.traceobject~notify = .nil
say a~items n~items .traceobject~counter
do o over a
  say '['o~traceline']' o~option '['o~makeString']'
end
```

```output
3 3 3
[     7 *-* x = 1] P [     7 *-* x = 1]
[       >>>   "1"] P [       >>>   "1"]
[     8 *-* trace off] P [     8 *-* trace off]
```

r[class.traceobject.makestringimpl.method]
When the object has an `ATTRIBUTEPOOL` entry, as every line traced in a method
has, `S` and `F` write four more fields between the invocation number and the
`]`. The invocation number is then padded to two columns (`S`) or four (`F`) and
followed by a blank. The first field is `G` when `ISGUARDED` is `1` and `U` when
it is `0`, then `u` when the method is guarded and `HASSCOPELOCK` is `0`, `g`
when it is unguarded and `HASSCOPELOCK` is `1`, and a blank otherwise, then a
blank. Next come `A` and the `ATTRIBUTEPOOL` value, padded to two columns (`S`)
or four (`F`), and a blank; then `L` and the `SCOPELOCKCOUNT` value, padded to
two columns (`S`) or three (`F`), and a blank; then `*` when `HASSCOPELOCK` is
`1` and a blank otherwise, and a blank. One blank follows the `]`. A missing
`ISGUARDED` shows `?` as the first field, and a missing `SCOPELOCKCOUNT` `?` as
its value; a missing `HASSCOPELOCK` shows `?` in the place of the `*` and of the
blank after it. An `ISGUARDED` or `HASSCOPELOCK` entry that is neither `0` nor
`1` raises `SYNTAX 34.901`; the other two values are written as they are,
whatever they hold.

```rexx
t = .traceobject
do o over 'S', 'F'
  t~option = o
  say 'option' o
  call show 1, 1, 1, 3
  call show 1, 0, 0, 12
  call show 0, 0, 0, 5
  call show 0, 1, 2, 1234
end
t~option = 'N'
exit
show:
  n = t~new
  n~traceline = '     9 *-* v = 1'
  n~thread = 2; n~invocation = 6; n~interpreter = 1
  n~isGuarded = arg(1); n~hasScopeLock = arg(2)
  n~scopeLockCount = arg(3); n~attributePool = arg(4)
  say '['t~makeStringImpl(n)']'
  return
```

```output
option S
[[T2  I6  G  A3  L1  * ]      9 *-* v = 1]
[[T2  I6  Gu A12 L0    ]      9 *-* v = 1]
[[T2  I6  U  A5  L0    ]      9 *-* v = 1]
[[T2  I6  Ug A1234 L2  * ]      9 *-* v = 1]
option F
[[R1   T2   I6    G  A3    L1   * ]      9 *-* v = 1]
[[R1   T2   I6    Gu A12   L0     ]      9 *-* v = 1]
[[R1   T2   I6    U  A5    L0     ]      9 *-* v = 1]
[[R1   T2   I6    Ug A1234 L2   * ]      9 *-* v = 1]
```

```rexx
t = .traceobject
t~option = 'S'
call one 'ISGUARDED', 'yes'
call one 'HASSCOPELOCK', ''
call one 'SCOPELOCKCOUNT', 'abc'
call one 'ATTRIBUTEPOOL', 'abcdef'
t~option = 'N'
exit
one: procedure expose t
  n = .stringtable~new
  n~traceline = 'x'
  n~thread = 2; n~invocation = 6
  n~isGuarded = 1; n~hasScopeLock = 0; n~scopeLockCount = 0
  n~attributePool = 1
  n[arg(1)] = arg(2)
  signal on syntax name bad
  say arg(1) '['arg(2)']' '['t~makeStringImpl(n)']'
  return
bad: say arg(1) '['arg(2)'] =>' condition('o')~code
  return
```

```output
ISGUARDED [yes] => 34.901
HASSCOPELOCK [] => 34.901
SCOPELOCKCOUNT [abc] [[T2  I6  Gu A1  Labc   ] x]
ATTRIBUTEPOOL [abcdef] [[T2  I6  Gu Aabcdef L0    ] x]
```

r[class.traceobject.makestringimpl.sends]
`makeStringImpl` reads the entries of its argument by sending it `[]` with the
entry's name, in this order. For `N` it reads `TRACELINE`. For `T` it sends the
message `TRACELINE` and then `[]` with `THREAD`. For `S` it reads `THREAD`,
`INVOCATION` and `ATTRIBUTEPOOL`, then, when `ATTRIBUTEPOOL` has a value,
`ISGUARDED`, `HASSCOPELOCK` and `SCOPELOCKCOUNT`, and last `TRACELINE`. For `F`
it reads `INTERPRETER` first and then what `S` reads. For `P` it reads `OPTION`
and then what the format that the value chooses reads. An argument that is a
string raises `SYNTAX 93.924`; whether it is one is a property of its class,
and no message is sent to it for that. Any other object that does not answer
these messages raises their error, such as `93.907` for an `Array` and `97.1`
for `.nil`.

```rexx
t = .traceobject
s = .spy~new
s['TRACELINE'] = '    11 *-* x = 1'
s['THREAD'] = 3; s['INVOCATION'] = 4; s['INTERPRETER'] = 5
do o over 'N', 'T', 'S', 'F'
  t~option = o
  say 'option' o
  say '['t~makeStringImpl(s)']'
end
s['ATTRIBUTEPOOL'] = 7; s['ISGUARDED'] = 1
s['HASSCOPELOCK'] = 0; s['SCOPELOCKCOUNT'] = 2
t~option = 'S'
say 'option S with the method fields'
say '['t~makeStringImpl(s)']'
t~option = 'N'
call try '.array~new'
call try '.nil'
call try '"text"'
exit
try:
  signal on syntax name bad
  interpret 'rr = t~makeStringImpl('arg(1)')'
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class spy subclass stringtable
::method '[]'
  say '  []' arg(1)
  forward class (super)
::method isInstanceOf
  say '  isInstanceOf'
  forward class (super)
::method traceline
  say '  traceline'
  forward class (super)
```

```output
option N
  [] TRACELINE
[    11 *-* x = 1]
option T
  traceline
  [] THREAD
[    11 *-3* x = 1]
option S
  [] THREAD
  [] INVOCATION
  [] ATTRIBUTEPOOL
  [] TRACELINE
[[T3  I4 ]                   11 *-* x = 1]
option F
  [] INTERPRETER
  [] THREAD
  [] INVOCATION
  [] ATTRIBUTEPOOL
  [] TRACELINE
[[R5   T3   I4   ]                      11 *-* x = 1]
option S with the method fields
  [] THREAD
  [] INVOCATION
  [] ATTRIBUTEPOOL
  [] ISGUARDED
  [] HASSCOPELOCK
  [] SCOPELOCKCOUNT
  [] TRACELINE
[[T3  I4  Gu A7  L2    ]     11 *-* x = 1]
.array~new => 93.907
.nil => 97.1
"text" => 93.924
```

```rexx
t = .traceobject
t~option = 'P'
s = .stringtable~new
s['TRACELINE'] = '    11 *-* x = 1'
s['THREAD'] = 3; s['INVOCATION'] = 4; s['INTERPRETER'] = 5
say '['t~makeStringImpl(s)']'
do o over 'N', ' T', 'S ', 'P', 'f', 'Full'
  s['OPTION'] = o
  say '['o']' '['t~makeStringImpl(s)']'
end
t~option = 'N'
```

```output
[    11 *-* x = 1]
[N] [    11 *-* x = 1]
[ T] [    11 *-3* x = 1]
[S ] [[T3  I4 ]                   11 *-* x = 1]
[P] [    11 *-* x = 1]
[f] [[R5   T3   I4   ]                      11 *-* x = 1]
[Full] [[R5   T3   I4   ]                      11 *-* x = 1]
```

r[class.traceobject.makestring]
`makeString` answers what `makeStringImpl` of the class answers for the
object, so it follows the `option` at the time it is asked and not the option
that the object was made with. That string is the value of the object wherever
a string is needed, such as SAY, the concatenation operators and the trace
destination; the `string` method of the object is the default one. An
argument of `makeString` is not used.

```rexx
t = .traceobject
n = t~new
say '['n~makeString']' '['n']'
n~traceline = 'hello'
say '['n~makeString']' '['n']' '['n~string']' length(n) (n || '!'),
    '['n~makeString(1)']'
t~option = 'S'
n~thread = 4; n~invocation = 5
say '['n~makeString']'
t~option = 'N'
say '['n~makeString']'
n~traceline = .nil
say '['n~makeString']'
```

```output
[?] [?]
[hello] [hello] [a TraceObject] 5 hello! [hello]
[[T4  I5 ]               hello]
[hello]
[?]
```

## Replacing the format

r[class.traceobject.setmakestring]
`setMakeString` replaces `makeStringImpl` with a method of the program: the
argument is a `Method` object or a source that [`Method~new`](r:class.method.new)
accepts. The method receives the `TraceObject` and answers the text. From then on it supplies `makeStringImpl`, and with it
`makeString`, whatever the `option` is, until `unsetMakeString` takes it away.
When the interpreter calls the method to render a trace line, it runs
without producing trace lines of its own. A second `setMakeString` replaces the
first. It answers no value. Whether the argument is a `Method` object is asked
of the argument: it is sent `isA` with the class `Method`, once, before any
other message, and the answer is read as [a truth
value](r:expr.logical.truth), so an answer that is neither 0 nor 1, `.nil`
among them, raises `SYNTAX 34.1`. An argument that answers 1 is kept as it is
and is read as a source only when the method is used; one that answers 0 is
read as a source at once, even when it is a `Method` object. Each time the
method is used, a kept argument is used as [`run`](r:class.object.run) uses its
first argument: an instance of `Method` itself runs as it is, and an instance
of a subclass of `Method` is read as a source with the messages of [`run`'s
sends rule](r:class.object.run.sends). So such an instance that declares
neither `MAKEARRAY` nor `MAKESTRING` is accepted and raises `SYNTAX 93.974`
each time the method is used, and one that declares either runs the code that
it answers in place of its own. A source that
does not translate raises the error that `Method~new` raises for it. An argument
that cannot supply a source, such as `.nil`, raises `SYNTAX 93.961`. No argument
raises `93.901` and a second one raises `93.902`. `unsetMakeString` takes no argument and answers no value.

```rexx
.traceoutput~destination(.output)
t = .traceobject
m = .method~new('mk', 'use arg o; return "<<" || o~traceline~strip || ">>"')
t~setMakeString(m)
trace r
x = 1
trace off
t~setMakeString('use arg o; return "S:" || o~number')
trace r
x = 1
trace off
t~setMakeString(.array~of('use arg o', 'return "A:" || o~option'))
trace r
x = 1
trace off
t~option = 'S'
n = t~new
n~traceline = 'abc'
say t~makeStringImpl(n) n~makeString
t~unsetMakeString
say '['t~makeStringImpl(n)']'
t~option = 'N'
say '['t~makeStringImpl(n)']'
call try 't~setMakeString(.nil)'
call try 't~setMakeString(.object~new)'
call try 't~setMakeString(.array~of("return 1", .object~new))'
call try 't~setMakeString'
call try 't~setMakeString("x", "y")'
call try 't~setMakeString("not rexx )(")'
call try '.method~new("m", "not rexx )(")'
call try 't~unsetMakeString(1)'
call try 'x = t~setMakeString("return 1")'
call try 'x = t~unsetMakeString'
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
<<6 *-* x = 1>>
<<>>>   "1">>
<<7 *-* trace off>>
S:4
S:5
S:6
A:N
A:N
A:N
A:S A:S
[[T?  I? ]               abc]
[abc]
t~setMakeString(.nil) => 93.961
t~setMakeString(.object~new) => 93.961
t~setMakeString(.array~of("return 1", .object~new)) => 93.952
t~setMakeString => 93.901
t~setMakeString("x", "y") => 93.902
t~setMakeString("not rexx )(") => 37.2
.method~new("m", "not rexx )(") => 37.2
t~unsetMakeString(1) => 93.902
x = t~setMakeString("return 1") => 91.999
x = t~unsetMakeString => 91.999
```

```rexx
t = .traceobject
n = t~new
t~setMakeString(.formatSource~new)
say n~makeString
t~setMakeString(.list~of('return "from lines"'))
say n~makeString
::class formatSource
::method makeString
  return 'return "from source"'
```

```output
from source
from lines
```

```rexx
t = .traceobject
.local~answer = 1
.local~log = ''
t~setMakeString(.source~new)
say 'set:' .local~log~strip
.local~log = ''
say t~new~makeString
say 'used:' .local~log~strip
.local~answer = 0
.local~log = ''
call try 't~setMakeString(.formula~new("m", "return 1"))'
say 'sent:' .local~log~strip
.local~answer = .nil
call try 't~setMakeString(.source~new)'
t~unsetMakeString
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class answers mixinclass object
::method isA
  .local~log = .local~log 'isA'
  return .local~answer
::method isInstanceOf
  .local~log = .local~log 'isInstanceOf'
  return .local~answer
::class source inherit answers
::method makeString
  .local~log = .local~log 'makeString'
  return 'return "from source"'
::class formula subclass method inherit answers
```

```output
set: isA
from source
used: makeString
t~setMakeString(.formula~new("m", "return 1")) => 93.961
sent: isA
t~setMakeString(.source~new) => 34.1
```

```rexx
t = .traceobject
n = t~new
t~setMakeString(.plain~new('m', 'return "own code"'))
say 'accepted'
call try 'say n~makeString'
call try 'say t~makeStringImpl(n)'
call try 'say n'
t~setMakeString(.withSource~new('m', 'return "own code"'))
say n~makeString
say t~makeStringImpl(n)
t~setMakeString(.withLines~new('m', 'return "own code"'))
say n~makeString
t~unsetMakeString
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class plain subclass method
::class withSource subclass method
::method makeString
  say 'makeString sent'
  return 'return "from makeString"'
::class withLines subclass method
::method makeArray
  return .array~of('use arg o', 'return "from makeArray" o~number')
```

```output
accepted
say n~makeString => 93.974
say t~makeStringImpl(n) => 93.974
say n => 93.974
makeString sent
from makeString
makeString sent
from makeString
from makeArray 1
```

r[class.traceobject.setmakestring.fails]
A condition that the method raises while it renders a trace line or a line of
an error report refuses the line, whatever the destination: the line is
written to standard output in the format the `option` gives, the condition is
raised in the program where the traced clause stands, and that clause does not
run, as [the trace destination rule](r:instr.trace.destination) says of a
destination that raises. A line of an error report that the method refuses is
written to standard output, and the lines after it go there without being
rendered ([the error report rule](r:env.objects.error.report)), so a method that
fails on every line still leaves the whole report. An exhausted control stack
while the line is rendered, `SYNTAX 11`, is the interpreter's own: the line
goes to its destination in the format the `option` gives, standard error or
standard output alike, and no condition is raised ([Deviation
291](r:class.traceobject.deviation.291)).

r[class.traceobject.deviation.291]
ooRexx differs in three cases. Where the method refuses a line of an error
report, ooRexx ends the run at once with the exit code 207 and writes nothing
more, also with no `TRACE` on, so a method that fails on every line leaves only
what the program wrote before the error; here the refused line and the rest of
the report go to standard output, and the exit code is the error's own. Where
the control stack is exhausted while a line is rendered, ooRexx ends the run in
the same way; here the line goes to its destination and the program goes on.
And ooRexx writes a trace line that the method refuses nowhere, where here it
goes to standard output, as a line that a destination refuses does on both.
Where a trap takes the condition, both go on alike. In the example, the method
refuses only the line of the clause `x = 1`: the other lines go to standard
error as the method renders them, the refused one is written to standard
output, where ooRexx leaves it out, and the program's trap takes the condition
at that clause on both.

```rexx
.traceobject~setMakeString('use arg o; if o~traceline~pos("x = 1") > 0 then return 1/0; return "R:" o~traceline~strip')
signal on syntax
trace r
y = 2
x = 1
trace off
say 'not reached'
exit
syntax:
trace off
say 'trapped' condition('o')~code 'at' sigl
```

```output no-oracle
     5 *-* x = 1
trapped 42.3 at 5
```

## Instance methods

r[class.traceobject.compareto]
`compareTo` compares the receiver with its argument, usually another
`TraceObject`, by their `NUMBER` entries and answers `-1` when the receiver's is
smaller, `0` when they are equal and `1` when it is larger. It so sorts the
objects in the order they were made. It reads the argument's entry by sending it
`[]` with `NUMBER`, so any collection indexed by strings will do, and it
compares the two numbers under NUMERIC DIGITS 9, whatever the caller's setting.
A missing entry, the receiver's or the argument's, counts as smaller than any
number, and two missing entries are equal. An entry that is not a number raises
`SYNTAX 41.1`. Arguments after the first are ignored. A string argument, and a
missing one, raises `SYNTAX 93.924`;
another object raises the error of `[]`, such as `93.907` for an `Array` and
`97.1` for `.nil`.

```rexx
t = .traceobject
a = t~new
b = t~new
say a~number b~number a~compareTo(b) b~compareTo(a) a~compareTo(a)
say a~compareTo(.stringtable~new)
say a~compareTo(.stringtable~new~~put(5, 'NUMBER'))
say a~compareTo(.stringtable~new~~put(2, 'NUMBER'))
call try 'a~compareTo(.stringtable~new~~put("x", "NUMBER"))'
call try 'a~compareTo(1)'
call try 'a~compareTo'
call try 'a~compareTo(b, 1)'
y = .array~of(b, a)~sort
say y[1]~number y[2]~number
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=>' rr
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
1 2 -1 1 0
1
-1
-1
a~compareTo(.stringtable~new~~put("x", "NUMBER")) => 41.1
a~compareTo(1) => 93.924
a~compareTo => 93.924
a~compareTo(b, 1) => -1
1 2
```

```rexx
t = .traceobject
a = t~new
s = .spy~new~~put(5, 'NUMBER')
say a~compareTo(s)
say a~compareTo(.directory~new~~put(5, 'NUMBER'))
numeric digits 20
say a~compareTo(.stringtable~new~~put(a~number || '.0000000001', 'NUMBER'))
numeric digits 9
b = t~new
b~remove('NUMBER')
say b~compareTo(a) b~compareTo(.stringtable~new)
call try 'a~compareTo(.array~new)'
call try 'a~compareTo(.nil)'
exit
try:
  signal on syntax name bad
  interpret 'rr =' arg(1)
  say arg(1) '=>' rr
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class spy subclass stringtable
::method '[]'
  say '  []' arg(1)
  forward class (super)
```

```output
  [] NUMBER
-1
-1
0
-1 0
a~compareTo(.array~new) => 93.907
a~compareTo(.nil) => 97.1
```

r[class.traceobject.refused]
A line that the destination refuses is a `TraceObject` like any other: it is
made and given to the `collector` before the destination receives it. The
collector retains the line even though the [refusal stops loop
setup](r:instr.trace.loop.header.refused).

```rexx
c = .array~new
.traceobject~collector = c
x = 'old'
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
do x = 1 to 2
  nop
end
exit
e: trace o
.traceoutput~destination(.output)
.traceobject~collector = .nil
say 'caught' condition('o')~code x '['c[2]~traceline']'
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 2 then raise syntax 93.900
  return 0
```

```output
       >K>   "TO" => "2"
caught 93.900 old [       >K>   "TO" => "2"]
```

## Deviations

r[class.traceobject.deviation.7]
When two activities trace at once, the order in which the `TraceObject` objects
of their lines are made is not specified, and with it the `NUMBER` each one gets
and the order in which a `collector` or `notify` receives them; [Deviation
7](r:instr.trace.deviation.7) states this for the lines that reach the
destination. ooRexx's order varies from run to run. The count of the objects
does not depend on the order: in the example each activity traces two clauses
and the started method's entry, and the collector receives seven objects.

```rexx
c = .array~new
.traceobject~collector = c
m = .worker~new~start('run')
trace r
a1 = 1
trace n
m~result
.traceobject~collector = .nil
n = 0
do o over c
  if pos('*-*', o~traceline) > 0 then n = n + 1
end
say n 'clause lines' c~items 'objects' .traceobject~counter
::class worker
::method run
  trace r
  b1 = 1
  trace n
  return 1
```

```output alike
4 clause lines 7 objects 7
```

r[class.traceobject.deviation.109]
The argument of `option=` is read by its own characters when it is an instance
of a subclass of `String`, and `REQUEST` and `MAKESTRING` are not sent to it
([Deviation 109](r:class.string.deviation.109)). ooRexx sends such an instance
`request` with `STRING` or `MAKESTRING`, so an override of either can change
the option. In the example both methods answer `Full`, and the characters are
`Standard`.

```rexx
.traceobject~option = .opt~new('Standard')
say .traceobject~option
.traceobject~option = 'N'
::class opt subclass string
::method makestring
  return 'Full'
::method request
  use arg c
  return 'Full'
```

```output
S
```

r[class.traceobject.deviation.184]
An instance of a `TraceObject` subclass can be made whether the subclass was
declared or created at run time. Each subclass counts its own instances.
ooRexx creates the run-time subclass and then raises `SYNTAX 41.1` on its
first `NEW`. It instantiates the declared subclass.

```rexx
declared = .declared~new
say 'declared' declared~class~id declared['NUMBER']
runtime = .traceobject~subclass('DynamicTrace')
say 'superclass' runtime~superclass~id
signal on syntax name failed
first = runtime~new
second = runtime~new
say 'dynamic' first~class~id first['NUMBER'] second['NUMBER'] .traceobject~counter
exit
failed: say 'error' condition('o')~code
::class declared subclass TraceObject
```

```output
declared DECLARED 1
superclass TraceObject
dynamic DynamicTrace 1 2 0
```
