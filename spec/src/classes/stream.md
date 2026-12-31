---
element: "Stream"
kind: class
rexxref: "Builtin Classes > Stream Classes > Stream Class; Builtin Classes > Stream Classes > Stream Class > new (Inherited Class Method); Builtin Classes > Stream Classes > Stream Class > arrayIn; Builtin Classes > Stream Classes > Stream Class > arrayOut; Builtin Classes > Stream Classes > Stream Class > charIn; Builtin Classes > Stream Classes > Stream Class > charOut; Builtin Classes > Stream Classes > Stream Class > chars; Builtin Classes > Stream Classes > Stream Class > close; Builtin Classes > Stream Classes > Stream Class > command; Builtin Classes > Stream Classes > Stream Class > description; Builtin Classes > Stream Classes > Stream Class > flush; Builtin Classes > Stream Classes > Stream Class > init; Builtin Classes > Stream Classes > Stream Class > lineIn; Builtin Classes > Stream Classes > Stream Class > lineOut; Builtin Classes > Stream Classes > Stream Class > lines; Builtin Classes > Stream Classes > Stream Class > makeArray; Builtin Classes > Stream Classes > Stream Class > open; Builtin Classes > Stream Classes > Stream Class > position; Builtin Classes > Stream Classes > Stream Class > qualify; Builtin Classes > Stream Classes > Stream Class > query; Builtin Classes > Stream Classes > Stream Class > say; Builtin Classes > Stream Classes > Stream Class > seek; Builtin Classes > Stream Classes > Stream Class > state; Builtin Classes > Stream Classes > Stream Class > string; Builtin Classes > Stream Classes > Stream Class > supplier; Builtin Classes > Stream Classes > Stream Class > uninit"
deviations: [40, 55, 58, 59, 109, 135, 139, 140, 142, 183, 206, 320]
---

# Stream

A `Stream` is an object that stands for a stream: the file, or the standard
stream, that its name denotes. Its methods do what the stream built-in
functions do, with the stream as the receiver in place of a name argument, and
it has some that the functions have no counterpart for: the lines of a stream
as an array or as a supplier, and the writing of the items of an array. This
page states what is the method's own: how an object is made, the argument
errors and the answers of the methods, and the messages that a method sends to
its receiver and to its arguments, where a subclass or an argument can
override them. The rules of the functions are linked, never repeated. A name
that is one of the standard names denotes that standard stream, [as for the
functions](r:bif.index.stream.std); what the standard streams of a program are
bound to when it starts, and the objects `.input`, `.output` and `.error`, are
specified in [the bindings rule](r:env.objects.bindings). The examples create
the files they use under names of their own, close every stream they open, and
remove the files at the end.

## The class

r[class.stream.creation]
`Stream` is a subclass of `InputOutputStream` and it inherits no other class.
It is a mixin class: [`queryMixinClass`](r:class.index.mixins) answers 1. It
has the class method `new`, which every class has, and the instance methods
`arrayIn`, `arrayOut`, `charIn`, `charOut`, `chars`, `close`, `command`,
`description`, `flush`, `init`, `lineIn`, `lineOut`, `lines`, `makeArray`,
`open`, `position`, `qualify`, `query`, `say`, `seek`, `state`, `string`,
`supplier` and `uninit`. It may have private methods besides these; they are
not part of this specification. It has no method `makeString`. It defines
every method that [`InputStream`](inputstream.md),
[`OutputStream`](outputstream.md) and
[`InputOutputStream`](inputoutputstream.md) define, so a message to a `Stream`
never reaches the methods of those pages. An instance is not a string, so a
string method such as `left` raises `SYNTAX 97.1`. A copy of an instance is [a
new stream that is not open](r:class.stream.deviation.142).

```rexx
say .stream~superclass~id .stream~superclasses~items .stream~queryMixinClass
names = 'arrayIn arrayOut charIn charOut chars close command description',
  'flush init lineIn lineOut lines makeArray open position qualify query',
  'say seek state string supplier uninit'
found = 0
do n over names~makearray(' ')
  found += .stream~method(n)~isA(.method)
end
say found 'of' names~words
f = 'spec-stream-creation-zq.tmp'
s = .stream~new(f)
say s~isA(.inputoutputstream) s~isA(.inputstream) s~isA(.outputstream)
signal on syntax name bad
say s~makeString
bad: say condition('o')~code
signal on syntax name bad2
say s~left(1)
bad2: say condition('o')~code
```

```output
InputOutputStream 1 1
24 of 24
1 1 1
97.1
97.1
```

r[class.stream.new]
`new` is the `new` that `Class` supplies ([the new rule](r:class.index.new)):
it makes an instance of the class that received it, a subclass included, and
sends it `init` with the arguments of `new`. The instance is not open, and
nothing is read or written until a method needs the stream; its state is
`UNKNOWN`. `init` takes the name of the stream as its one argument. A missing
argument raises `SYNTAX 93.901` and a second one `SYNTAX 93.902`. A name that
is a string is used as it is, with its blanks. The null string is a name too,
though a stream with that name cannot be opened: opening it gives the `ERROR`
state as for any name that is no file. (STREAM refuses a null name with
`SYNTAX 40.27`, as [its rule](r:bif.stream.args) says; to the other functions
the null string names the default stream, as [the rule of the standard
names](r:bif.index.stream.std) says. A `Stream` with the null name denotes no
standard stream.) A name that is not a string is read as [the method argument
rule](r:class.index.string) reads a string argument: it is sent `request` with
the argument `STRING` once, when the stream is made, and never again, so a
later change in what the object answers does not change the name. The answer
is the name when it is a string, an instance of a subclass of `String`
included. The `request` of `Object` sends `makeString` when the object has
one, so an object with a `makeString` method is read as its answer. An
argument whose `request` answers `.nil` or another object that is not a
string, as that of `Object` does for an object with no `makeString` method,
`.nil` itself among them, raises `SYNTAX 93.938` where that rule raises
`SYNTAX 88.909`, and no message is sent to the answer ([Deviation
183](r:class.stream.deviation.183)); a `string` method alone does not do. A `MutableBuffer` and an
`Array` have a `makeString` method, and the name of the stream is its answer. A
`File`, or an instance of a subclass of `File`, is not read through
`makeString`: the name of the stream is the answer of its `absolutePath`, so it
is absolute, and a subclass that changes one of the two methods changes the
name only by `absolutePath`.

```rexx
f = 'spec-stream-new-zq.tmp'
call try '.stream~new'
call try '.stream~new(f, f)'
call try '.stream~new(.nil)'
call try '.stream~new(.object~new)'
call try '.stream~new(.only_string~new)'
call try '.stream~new(f)'
call try '.stream~new(12)'
call try '.stream~new("")'
call try '.stream~new(" a b ")'
call try '.stream~new(.mutablebuffer~new(f))'
call try '.stream~new(.array~of(f))'
call try '.stream~new(.has_makestring~new)'
call try '.stream~new(.file~new(f))~string~endsWith(f)'
say .stream~new(f)~state '['.stream~new(f)~description']'
say '['.stream~new(f)~query('exists')']'
e = .stream~new('')
say '['e~linein']' e~state e~open~left(6) e~state
o = .has_makestring~new
s = .stream~new(o)
say s~string s~string o~count
say s~qualify~endsWith('made-name') o~count
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  if r~isA(.stream) then say arg(1) '=> ['r~string']'
  else say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class only_string
::method string
  return 'from-string'
::class has_makestring
::attribute count
::method init
  self~count = 0
::method makestring
  self~count += 1
  return 'made-name'
```

```output
.stream~new => 93.901
.stream~new(f, f) => 93.902
.stream~new(.nil) => 93.938
.stream~new(.object~new) => 93.938
.stream~new(.only_string~new) => 93.938
.stream~new(f) => [spec-stream-new-zq.tmp]
.stream~new(12) => [12]
.stream~new("") => []
.stream~new(" a b ") => [ a b ]
.stream~new(.mutablebuffer~new(f)) => [spec-stream-new-zq.tmp]
.stream~new(.array~of(f)) => [spec-stream-new-zq.tmp]
.stream~new(.has_makestring~new) => [made-name]
.stream~new(.file~new(f))~string~endsWith(f) => 1
UNKNOWN [UNKNOWN:]
[]
[] ERROR ERROR: ERROR
made-name made-name 1
1 1
```

```rexx
f = 'spec-stream-newfile-zq.tmp'
call sysfiledelete f
fl = .file~new(f)
say (fl~absolutePath == qualify(f)) (.stream~new(fl)~string == fl~absolutePath) (.stream~new(f)~string == f)
say .stream~new(.abs_file~new(f))~string
say .stream~new(.make_file~new(f))~string == fl~absolutePath
say .stream~new(.not_file~new)~string
s = .stream~new(.abs_file~new(f))
say s~open s~charout('xy') s~close s~state
say .file~new('spec-stream-newfile-abs.tmp')~exists
say .file~new(f)~exists
call sysfiledelete f
call sysfiledelete 'spec-stream-newfile-abs.tmp'
exit
::class abs_file subclass file
::method absolutePath
  return 'spec-stream-newfile-abs.tmp'
::class make_file subclass file
::method makeString
  return 'spec-stream-newfile-made.tmp'
::class not_file
::method makeString
  return 'made-name'
::method absolutePath
  return 'abs-name'
```

```output
1 1 1
spec-stream-newfile-abs.tmp
1
made-name
READY: 0 READY: UNKNOWN
1
0
```

r[class.stream.new.sends]
`new` sends `init` to the new instance, with the arguments of `new` and no
others, so a subclass that declares `init` receives them all and decides what
the superclass `init` is given. The `init` of `Stream` checks the count of its
arguments, and then sends the name `isA` with the class `File`, once. When the
answer is true, it sends the name `absolutePath`; when it is false and the name
is not a string, it sends the name `request` with the argument `STRING`, as
[the new rule](r:class.stream.new) says; an answer of `isA` that is neither
raises `SYNTAX 34.1`. Each is sent once, and no other message is sent to the
name, nor any to what `absolutePath` or `request` answers: an answer that is
not a string raises `SYNTAX 93.938`. A subclass whose `init` does not send
`init` to its superclass has an instance that was never initialized: see
[Deviation 135](r:class.stream.deviation.135).

```rexx
f = 'spec-stream-newsends-zq.tmp'
s = .loud~new(f)
say 'name' s~string
o = .counted~new
t = .stream~new(o)
say 'first sends' o~log
t = .loud~new(o)
say 'second sends' o~log
call try '.loud~new'
call try '.loud~new(o, 2)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class loud subclass stream
::method init
  say 'init gets' arg() 'argument(s)'
  forward class (super) continue
::class counted
::attribute log
::method init
  self~log = ''
::method makestring
  self~log = self~log 'makestring'
  return 'counted-name'
::method isInstanceOf
  self~log = self~log 'isInstanceOf'
  forward class (super)
```

```output
init gets 1 argument(s)
name spec-stream-newsends-zq.tmp
first sends  makestring
init gets 1 argument(s)
second sends  makestring makestring
init gets 0 argument(s)
.loud~new => 93.901
init gets 2 argument(s)
.loud~new(o, 2) => 93.902
```

```rexx
o = .counted~new
t = .stream~new(o)
say t~string o~log
p = .counted2~new
t = .stream~new(p)
say t~string p~log
t~init(o)
say o~log
::class counted
::attribute log
::method init
  self~log = ''
::method makestring
  self~log = self~log 'makestring'
  return 'counted-name'
::method isA
  use arg c
  self~log = self~log 'isA' c~id
  return self~isA:super(c)
::class counted2 subclass file
::attribute log
::method init
  self~log = ''
  forward class (super) continue arguments ('zq.tmp')
::method makestring
  self~log = self~log 'makestring'
  return 'counted-name'
::method absolutePath
  self~log = self~log 'absolutePath'
  return 'abs.tmp'
::method isA
  use arg c
  self~log = self~log 'isA' c~id
  return self~isA:super(c)
```

```output
counted-name  isA File makestring
abs.tmp  isA File absolutePath
 isA File makestring isA File makestring
```

> A class that declares `request` decides the name, and its `makeString` is not
> sent. An instance of a subclass of `String` that it answers is the name, and
> is sent no message, as [the method argument rule](r:class.index.string) says.

```rexx
.local~log = ''
say .stream~new(.asks~new('asked-name'))~string '|' .log
.local~log = ''
call try '.stream~new(.asks~new(.nil))'
call try '.stream~new(.asks~new(.named~new("named-name")))'
call try '.stream~new(.asks~new(.named~new("handle:0")))'
call try '.stream~new(.fuzzy~new)'
call try '.stream~new(.faked~new(.nil))'
.local~log = ''
say .stream~new(.faked~new('faked-name'))~string '|' .log
exit
try:
  .local~log = ''
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> ['r~string']' '|' .log
  return
bad: say arg(1) '=>' condition('o')~code '|' .log
  return
::class asks
::method init
  expose answer
  use arg answer
::method request
  expose answer
  .local~log = .log 'request' arg(1)
  return answer
::method makeString
  .local~log = .log 'makeString'
  return 'made-name'
::class named subclass string
::method translate
  .local~log = .log 'translate'
  forward class (super)
::method upper
  .local~log = .log 'upper'
  forward class (super)
::method substr
  .local~log = .log 'substr'
  forward class (super)
::method left
  .local~log = .log 'left'
  forward class (super)
::class fuzzy
::method isA
  .local~log = .log 'isA' arg(1)~id
  return 'maybe'
::method makeString
  .local~log = .log 'makeString'
  return 'made-name'
::class faked
::method init
  expose answer
  use arg answer
::method isA
  .local~log = .log 'isA' arg(1)~id
  return 1
::method absolutePath
  expose answer
  .local~log = .log 'absolutePath'
  return answer
```

```output
asked-name |  request STRING
.stream~new(.asks~new(.nil)) => 93.938 |  request STRING
.stream~new(.asks~new(.named~new("named-name"))) => [named-name] |  request STRING
.stream~new(.asks~new(.named~new("handle:0"))) => [handle:0] |  request STRING
.stream~new(.fuzzy~new) => 34.1 |  isA File
.stream~new(.faked~new(.nil)) => 93.938 |  isA File absolutePath
faked-name |  isA File absolutePath
```

r[class.stream.init]
`init` may be sent again to a stream that exists. It takes the one argument
that [`new`](r:class.stream.new) gives it, and checks it as `new` does. The
stream then has the new name, no matter what it had, and is not open: its
state is `UNKNOWN`, and the first read of the stream starts at the first line
of the file that the new name denotes. Whether the file that it had open
before stays open is not specified.

```rexx
a = 'spec-stream-inita-zq.tmp'
b = 'spec-stream-initb-zq.tmp'
call lineout a, 'in a'
call lineout a
call lineout b, 'in b'
call lineout b
s = .stream~new(a)
say s~linein s~state
s~init(b)
say s~string s~state
say s~linein s~state
s~init(a)
say s~linein s~state
s~close
signal on syntax name bad
s~init
bad: say condition('o')~code
call sysfiledelete a
call sysfiledelete b
```

```output
in a READY
spec-stream-initb-zq.tmp UNKNOWN
in b READY
in a READY
93.901
```

## The name and the state

r[class.stream.string]
`string` answers the name that `init` read, as it was given: not qualified,
and with the blanks it had. It takes no argument: one raises `SYNTAX 93.902`.
So `say` and the joining operators show the name. The name is not the
`objectName` of the instance, which stays what [the object
rule](r:class.index.objectname) says. A name given as an instance of a
subclass of `String`, and one that the `absolutePath` of a `File` answers as
such an instance, is answered as a `String`. One that `request` answers is
answered as it is, an instance of the subclass included.

```rexx
f = 'spec-stream-string-zq.tmp'
s = .stream~new('./' || f)
say s~string '|' s '|' s~objectName
say 'name:' || s
s~objectName = 'mine'
say s~string s~objectName
signal on syntax name bad
say s~string(1)
bad: say condition('o')~code
```

```output
./spec-stream-string-zq.tmp | ./spec-stream-string-zq.tmp | a Stream
name:./spec-stream-string-zq.tmp
./spec-stream-string-zq.tmp mine
93.902
```

```rexx
s = .stream~new(.sub~new('spec-stream-string-sub.tmp'))
say s~string~class~id s~string
s = .stream~new(.asks_sub~new)
say s~string~class~id s~string
s = .stream~new(.sub_file~new('spec-stream-string-file.tmp'))
say s~string~class~id s~string
::class sub subclass string
::class asks_sub
::method request
  return .sub~new('spec-stream-string-req.tmp')
::class sub_file subclass file
::method absolutePath
  return .sub~new('spec-stream-string-abs.tmp')
```

```output
String spec-stream-string-sub.tmp
SUB spec-stream-string-req.tmp
String spec-stream-string-abs.tmp
```

r[class.stream.qualify]
`qualify` answers the full name of the stream as
[QUALIFY](r:bif.qualify.relative) makes it from the name, taken from the
current directory when it is not absolute. The stream need not be open and the file
need not exist, and the state does not change. It takes no argument: one
raises `SYNTAX 88.922`. The null name has the null string as its full name.

```rexx
f = 'spec-stream-qualify-zq.tmp'
s = .stream~new(f)
say (s~qualify == qualify(f)) s~qualify~endsWith('/' || f) s~state
s2 = .stream~new('./' || f)
say (s2~qualify == s~qualify) '[' || .stream~new('')~qualify || ']'
say .stream~new(f)~query('exists') || '|'
signal on syntax name bad
say s~qualify(1)
bad: say condition('o')~code
```

```output
1 1 UNKNOWN
1 []
|
88.922
```

r[class.stream.state]
`state` answers the state of the stream, one of `UNKNOWN`, `READY`, `NOTREADY`
and `ERROR`, and `description` answers the state, a colon and what [the
description rule](r:bif.stream.description) adds to it. Each takes no
argument: one raises `SYNTAX 88.922`. An instance that has just been made is
`UNKNOWN`, and what changes the state is what [the rule for the state of a
stream](r:bif.stream.change) says. The state is that of the one instance: an
operation on another instance of the same file, or on the stream that a
function names with the same file name, does not change it.

```rexx
f = 'spec-stream-state-zq.tmp'
call lineout f, 'only'
call lineout f
a = .stream~new(f)
b = .stream~new(f)
say a~state '[' || a~description || ']' b~state
say a~linein a~state '[' || a~description || ']' b~state
say '[' || a~linein || ']' a~state '[' || a~description || ']' b~state
say '[' || b~charin(,2) || ']' a~state b~state stream(f)
a~close
say a~state b~state '[' || a~description || ']' '[' || b~description || ']'
b~close
n = .stream~new('spec-stream-state-none-zq.tmp')
say '[' || n~linein || ']' n~state n~description~left(6)
call try 'a~state(1)'
call try 'a~description("x")'
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret arg(1)
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
UNKNOWN [UNKNOWN:] UNKNOWN
only READY [READY:] UNKNOWN
[] NOTREADY [NOTREADY:EOF] UNKNOWN
[on] NOTREADY READY UNKNOWN
UNKNOWN READY [UNKNOWN:] [READY:]
[] ERROR ERROR:
a~state(1) => 88.922
a~description("x") => 88.922
```

r[class.stream.separate]
Every instance is a stream of its own, with its own state and its own read and
write positions, also when two instances, or an instance and a function, name
the same file. They do not share what is read: each reads the file from its
own position. What an instance has written is in the file at the latest when
it is closed or flushed, or sent `uninit`. Another instance on the file
answers its size, the number of characters left and the number of lines
left with that data in them ([Deviation 139](r:class.stream.deviation.139)).

```rexx
f = 'spec-stream-separate-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
a = .stream~new(f)
b = .stream~new(f)
say a~linein b~linein linein(f)
say a~linein linein(f) a~query('position') b~query('position')
call stream f, 'c', 'close'
say a~linein b~linein b~linein
a~close
b~close
c = .stream~new(f)
say c~lineout('four') c~state
c~close
say .stream~new(f)~arrayin~items
call sysfiledelete f
```

```output
one one one
two two 9 5
three two three
0 READY
4
```

r[class.stream.standard.unbuffered]
An instance named `STDOUT` or `STDERR`, with or without a colon after it and
in any case, writes each string to the standard output or error as it is
written, whatever the options of its `open`, so its output keeps its order
among what SAY, trace output and other such instances write there, and none of
it is lost when the program ends without closing it. A write that the
descriptor refuses fails as it is made, and a close then has nothing left to
write and answers `READY:`.

```rexx
o = .stream~new('STDOUT')
o~lineout('one')
say 'two'
p = .stream~new('stdout:')
p~open('write')
p~charout('three ')
o~lineout('four')
call lineout 'STDOUT', 'five'
q = .stream~new('STDOUT')
q~lineout('six')
```

```output
one
two
three four
five
six
```

## What the stream functions do

r[class.stream.builtins]
These methods do what a stream function does, with the receiver as the stream
and the other arguments in the places they have after the name: `charIn`
([CHARIN](r:bif.charin.result)), `charOut` ([CHAROUT](r:bif.charout.result)),
`chars` ([CHARS](r:bif.chars.result)), `lineIn`
([LINEIN](r:bif.linein.result)), `lineOut` ([LINEOUT](r:bif.lineout.result)),
`lines` ([LINES](r:bif.lines.count)), `open`
([OPEN](r:bif.stream.open.result)), `close` ([CLOSE](r:bif.stream.close)),
`flush` ([FLUSH](r:bif.stream.flush)), `seek` and `position`
([SEEK](r:bif.stream.seek)), `query` ([QUERY](r:bif.stream.query.words)),
`command` ([the commands](r:bif.stream.command)), and `state` and
`description` ([the state](r:bif.stream.state)). The stream opens when a
method first needs it, [as the functions open it](r:bif.index.stream.open),
and the answers, the states and the NOTREADY outcomes are the functions'. The
rules below state what is different for a message: [the argument
counts](r:class.stream.args), [the arguments](r:class.stream.args.numbers),
[the default of `lines`](r:class.stream.lines), [the condition that a method
raises](r:class.stream.notready), and what the methods send. The answers are
strings. A method with no counterpart among the functions, or whose messages
another rule states, has a rule of its own. The Deviations that the rules of
the functions state hold for the methods that do the same:
[49](r:bif.stream.deviation.49), [56](r:bif.stream.deviation.56), [57](r:bif.stream.deviation.57),
[60](r:bif.lineout.deviation.60), [79](r:bif.stream.deviation.79), [98](r:bif.index.stream.lifetime.deviation.98),
[99](r:bif.index.stream.notready.deviation.99) and
[100](r:bif.stream.deviation.100). Those of `lines` and the invalid `seek`
have rules of their own below, [58](r:class.stream.deviation.58) and
[59](r:class.stream.deviation.59).

```rexx
fa = 'spec-stream-builtins-a-zq.tmp'
fb = 'spec-stream-builtins-b-zq.tmp'
do f over fa, fb
  call lineout f, 'alpha'
  call lineout f, 'beta'
  call lineout f, 'gamma'
  call lineout f
end
s = .stream~new(fb)
say charin(fa, , 3) s~charin(, 3)
say linein(fa, 2) s~linein(2)
say chars(fa) s~chars
say lines(fa, 'C') s~lines('C')
say charout(fa, 'X', 1) s~charout('X', 1)
say lineout(fa, 'delta') s~lineout('delta')
say stream(fa, 'c', 'query size') s~query('size')
say stream(fa, 'c', 'seek 3') s~seek(3)
say stream(fa, 'c', 'query position read') s~position('=3 read')
say stream(fa) s~state stream(fa, 'd') s~description
say stream(fa, 'c', 'flush') s~flush
say stream(fa, 'c', 'close') s~close
say '['stream(fa, 'c', 'close')']' '['s~close']' s~command('close')
say stream(fa, 'c', 'open read') s~open('read')
say stream(fa, 'c', 'close') s~command('close')
say charin(fa, 1, 40) == charin(fb, 1, 40)
call sysfiledelete fa
call sysfiledelete fb
```

```output
alp alp
beta beta
6 6
1 1
0 0
0 0
17 17
3 3
3 3
READY READY READY: READY:
READY: READY:
READY: READY:
[] [] 
READY: READY:
READY: READY:
1
```

r[class.stream.args]
A start, a line number or a count of `charIn`, `lineIn`, `charOut` and
`lineOut` that is no whole number in the range that [the
arguments](r:class.stream.args.numbers) give raises `SYNTAX 88.907`, and a
string to write that has no `makeString` method raises `SYNTAX 88.909` ([the
strings rule](r:class.stream.args.strings)); the option of `open`, `lines`,
`seek` and `position` is read through `makeString` too, and one without it
raises `SYNTAX 88.909` ([the objects rule](r:class.stream.args.objects)). A
message with more arguments than the method takes, as [the count
rule](r:class.index.args.count) says, raises `SYNTAX 88.922` for `chars`,
`charIn`, `charOut`, `close`, `description`, `flush`, `lineIn`, `lineOut`,
`lines`, `open`, `position`, `qualify`, `seek`, `state` and `uninit`, and
`SYNTAX 93.902` for `arrayIn`, `arrayOut`, `command`, `init`, `makeArray`,
`query`, `say`, `string` and `supplier`. A `lineIn` count above 1 raises
`SYNTAX 93.0`, an option that is not allowed raises `SYNTAX 93.0` or `93.915`
as the rule of the method says, and, once the stream is open, a start or a line
number below 1 raises `SYNTAX 93.907`. These are checked before the stream is
opened, except the last. A message with more than one of these faults raises
the error of one of them, as [the precedence rule](r:conv.error.precedence)
says. `charIn`, `charOut`, `lineIn`, `lineOut` and `arrayOut` take two
arguments, `lines`, `open`, `position`, `seek`, `arrayIn`, `makeArray`,
`command`, `init`, `query` and `say` one, and the others none. `arrayOut`,
`command`, `init` and `query` need their argument, and a message without it
raises `SYNTAX 93.901`; `position` and `seek` raise `SYNTAX 88.901`. No
argument is required by `say`, `lines`, `open`, `arrayIn` or `makeArray`. In
the example the state is still `UNKNOWN` after every message that raised.

```rexx
f = 'spec-stream-args-zq.tmp'
s = .stream~new(f)
too = 'chars charIn charOut close description flush lineIn lineOut lines',
  'open position qualify seek state uninit arrayIn arrayOut command init',
  'makeArray query say string supplier'
none = 'chars close description flush qualify state uninit string supplier'
two = 'charIn charOut lineIn lineOut arrayOut'
do m over too~makearray(' ')
  if none~wordpos(m) > 0 then args = '1'
  else if two~wordpos(m) > 0 then args = '1, 2, 3'
  else args = '1, 2'
  call try 's~' || m || '(' || args || ')'
end
say '--'
do m over 'arrayOut command init query position seek'~makearray(' ')
  call try 's~' || m
end
say s~state
say '--'
call try 's~lineIn(1, 1, 2)'
call try 's~lines("N", 1)'
call try 's~open("read", 1)'
say s~state
say '--'
call try 's~say'
call try 's~lines'
call try 's~open(, )'
call try 's~arrayIn(,)'
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
s~chars(1) => 88.922
s~charIn(1, 2, 3) => 88.922
s~charOut(1, 2, 3) => 88.922
s~close(1) => 88.922
s~description(1) => 88.922
s~flush(1) => 88.922
s~lineIn(1, 2, 3) => 88.922
s~lineOut(1, 2, 3) => 88.922
s~lines(1, 2) => 88.922
s~open(1, 2) => 88.922
s~position(1, 2) => 88.922
s~qualify(1) => 88.922
s~seek(1, 2) => 88.922
s~state(1) => 88.922
s~uninit(1) => 88.922
s~arrayIn(1, 2) => 93.902
s~arrayOut(1, 2, 3) => 93.902
s~command(1, 2) => 93.902
s~init(1, 2) => 93.902
s~makeArray(1, 2) => 93.902
s~query(1, 2) => 93.902
s~say(1, 2) => 93.902
s~string(1) => 93.902
s~supplier(1) => 93.902
--
s~arrayOut => 93.901
s~command => 93.901
s~init => 93.901
s~query => 93.901
s~position => 88.901
s~seek => 88.901
UNKNOWN
--
s~lineIn(1, 1, 2) => 88.922
s~lines("N", 1) => 88.922
s~open("read", 1) => 88.922
UNKNOWN
--
s~say => no error
s~lines => no error
s~open(, ) => no error
s~arrayIn(,) => no error
```

r[class.stream.args.numbers]
A start, a line number and a count are read as [the functions read
them](r:bif.index.stream.value): the argument's number rounded to 20
significant digits, whatever `NUMERIC DIGITS` is in the caller, and it must be
a whole number from -9223372036854775808 to 9223372036854775807. An argument
that is outside that range, is not whole, or has a form that is no number,
raises `SYNTAX 88.907`; the functions raise `SYNTAX 40.12` for it. A negative
count raises `SYNTAX 88.907` too, and a `lineIn` count above 1 raises `SYNTAX
93.0`. The form is checked before the stream is opened ([the arguments
rule](r:class.stream.args)). Once the stream is open, a start or a line number
below 1 raises `SYNTAX 93.907`, the value `-0` and -9223372036854775808 among
them. A call with more than one of these faults raises the error of one of
them, as [the precedence rule](r:conv.error.precedence) says. A stream that
cannot be opened is not asked: the call has the [NOTREADY
outcome](r:bif.index.stream.start) of a function that finds no stream, whatever
the start is. An argument that is an object and no string is read as [the
objects rule](r:class.stream.args.objects) says. What `charIn` does with a
count larger than the memory of the host allows is not specified.

```rexx
f = 'spec-stream-numbers-zq.tmp'
call lineout f, 'abcdef'
call lineout f
s = .stream~new(f)
numeric digits 3
say '['s~charin('1.99999999999999999999', 1)']' '['s~charin(' 3 ', '1e0')']'
say '['s~charin('+4', 1.0)']' '['s~charin(5, '+1')']'
say '['s~charin(9223372036854775807, 1)']' s~state
numeric digits 40
call try 's~charin("2.0000000000000000001", 1)'
call try 's~charin(1, "1.00000000000000000005")'
call try 's~charin(9223372036854775808, 1)'
call try 's~charin(1.5)'
call try 's~charin("1e")'
call try 's~charin(" ")'
call try 's~charin(1, -1)'
call try 's~linein(, -1)'
call try 's~linein(1, 2)'
call try 's~charin("-9223372036854775809", 1)'
say '--'
t = .stream~new('spec-stream-numbers-none-zq.tmp')
call try 't~charin(1, "x")'
say t~state
call try 't~charin(1, 1, 1)'
call try 't~linein(, 2)'
say t~state
call try 's~charin(0, 1)'
call try 's~charin(-3, 1)'
call try 's~charin("-0", 1)'
call try 's~charin("-9223372036854775808", 1)'
call try 's~linein(0)'
call try 's~charout("x", 0)'
call try 's~lineout("x", 0)'
call try 's~linein(0, 0)'
say s~state
u = .stream~new('spec-stream-numbers-dir-zq/none')
call try 'u~charin(0, 1)'
call try 'u~linein(0)'
call try 'u~charout("x", 0)'
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
[b] [c]
[d] [e]
[] NOTREADY
s~charin("2.0000000000000000001", 1) => 88.907
s~charin(1, "1.00000000000000000005") => 88.907
s~charin(9223372036854775808, 1) => 88.907
s~charin(1.5) => 88.907
s~charin("1e") => 88.907
s~charin(" ") => 88.907
s~charin(1, -1) => 88.907
s~linein(, -1) => 88.907
s~linein(1, 2) => 93.0
s~charin("-9223372036854775809", 1) => 88.907
--
t~charin(1, "x") => 88.907
UNKNOWN
t~charin(1, 1, 1) => 88.922
t~linein(, 2) => 93.0
UNKNOWN
s~charin(0, 1) => 93.907
s~charin(-3, 1) => 93.907
s~charin("-0", 1) => 93.907
s~charin("-9223372036854775808", 1) => 93.907
s~linein(0) => 93.907
s~charout("x", 0) => 93.907
s~lineout("x", 0) => 93.907
s~linein(0, 0) => 93.907
READY
u~charin(0, 1) => []
u~linein(0) => []
u~charout("x", 0) => [1]
```

r[class.stream.args.objects]
An argument that is an object and no string is read through its string value,
as [the string rule](r:class.index.string) says. A start, a line number or a
count is read through the `makeString` method of the object, or through its
`string` method when it has only that, and then as [the rule of the
arguments](r:class.stream.args.numbers) says: an object that answers 2 for a
count is a count of 2, and `.nil` and an object whose string value is no
number, such as a plain `Object`, raise `SYNTAX 88.907`; so does an object
whose `string` method answers an object with no string value, which is read
as its default string value ([the answer rule](r:conv.string.answer)). The option that
`open`, `lines`, `seek` and `position` take is read as a string argument,
through `makeString` alone: an object that has no such method, `.nil` and an
object that has only `string` among them, raises `SYNTAX 88.909`. The argument
of `query` and of `command` is read through its string value with the fallback
to `string`: when `REQUEST('STRING')` supplies no string or returns without an
answer, the argument's `string` answer is used. `.nil` is read as `The NIL object`, which no word or
command starts with, and so is an object whose `string` method answers an
object with no string value, which is read as its default string value: `query`
raises `SYNTAX 93.0` and `command` `SYNTAX 93.914` for it.
Whether the argument of `query` and `command`, or what its `request` or its
`string` answers, is a string is a property of its class, and no message is
sent to it for that; the last example has objects that claim to be strings.
The option that `arrayIn`, `makeArray` and `arrayOut` take is read as a
string argument as that of `open` is, through `makeString` alone, so an object
with no such method, `.nil` among them, raises `SYNTAX 88.909` at its position,
1 for `arrayIn` and `makeArray` and 2 for `arrayOut` ([Deviation
183](r:class.stream.deviation.183) is the difference from ooRexx). The second example reads an object whose
`string` method answers an object with no string value: the start, the count
and the line number raise `SYNTAX 88.907`, a string to write and an option
`SYNTAX 88.909`.

```rexx
f = 'spec-stream-objects-zq.tmp'
g = 'spec-stream-objects-w-zq.tmp'
call lineout f, 'abc'
call lineout f
s = .stream~new(f)
w = .stream~new(g)
call try 's~charin(1, .ms~new(2))'
call try 's~linein(.ms~new(1))'
call try 's~linein(1, .ms~new(1))'
call try 's~charin(.os~new(2), 1)'
call try 's~charin(1, .nil)'
call try 's~charin(.object~new, 1)'
call try 'w~lineout("x", .ms~new(1))'
call try 'w~charout("y", .os~new(1))'
call try 'w~charout("z", .nil)'
w~close
say translate(charin(g, 1, 10), '~', '0a'x)
s~close
t = .stream~new(f)
call try 't~open(.ms~new("read"))'
call try 't~lines(.ms~new("N"))'
call try 't~seek(.ms~new("1"))'
call try 't~position(.ms~new("=1 read"))'
call try 't~open(.nil)'
call try 't~lines(.os~new("N"))'
call try 't~seek(.object~new)'
call try 't~position(.nil)'
call try 't~query(.os~new("size"))'
call try 't~query(.nil)'
call try 't~command(.os~new("query size"))'
call try 't~command(.nil)'
call try 't~query(.badrequest~new("size"))'
call try 't~command(.badrequest~new("query size"))'
t~close
call sysfiledelete f
call sysfiledelete g
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class ms
::method init
  expose v
  use arg v
::method makestring
  expose v
  return v
::class os
::method init
  expose v
  use arg v
::method string
  expose v
  return v
::class badrequest subclass os
::method request
  return .object~new
```

```output
s~charin(1, .ms~new(2)) => [ab]
s~linein(.ms~new(1)) => [abc]
s~linein(1, .ms~new(1)) => [abc]
s~charin(.os~new(2), 1) => [b]
s~charin(1, .nil) => 88.907
s~charin(.object~new, 1) => 88.907
w~lineout("x", .ms~new(1)) => [0]
w~charout("y", .os~new(1)) => [0]
w~charout("z", .nil) => 88.907
y~
t~open(.ms~new("read")) => [READY:]
t~lines(.ms~new("N")) => [1]
t~seek(.ms~new("1")) => [1]
t~position(.ms~new("=1 read")) => [1]
t~open(.nil) => 88.909
t~lines(.os~new("N")) => 88.909
t~seek(.object~new) => 88.909
t~position(.nil) => 88.909
t~query(.os~new("size")) => [4]
t~query(.nil) => 93.0
t~command(.os~new("query size")) => [4]
t~command(.nil) => 93.914
t~query(.badrequest~new("size")) => [4]
t~command(.badrequest~new("query size")) => [4]
```

```rexx
f = 'spec-stream-no-result.tmp'
call charout f, 'abc'
call charout f
s = .stream~new(f)
say s~query(.option~new('size'))
say s~command(.option~new('query size'))
s~close
call sysfiledelete f
::class option
::method init
  expose option
  use arg option
::method request
  return
::method string
  expose option
  return option
```

```output
3
3
```

```rexx
o = .nostr~new
s = .stream~new('spec-stream-nostring-zq.tmp')
call try 's~charin(o)'
call try 's~charin(1, o)'
call try 's~linein(o)'
call try 's~linein(1, o)'
call try 's~charout("x", o)'
call try 's~lineout("x", o)'
call try 's~lineout(o, 1)'
call try 's~open(o)'
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class nostr
::method string
  return .object~new
```

```output
s~charin(o) => 88.907
s~charin(1, o) => 88.907
s~linein(o) => 88.907
s~linein(1, o) => 88.907
s~charout("x", o) => 88.907
s~lineout("x", o) => 88.907
s~lineout(o, 1) => 88.909
s~open(o) => 88.909
```

```rexx
.local~log = ''
f = 'spec-stream-claims-zq.tmp'
call charout f, 'abc'
call charout f
s = .stream~new(f)
say s~query(.claims~new(.claims~new(.nil, 'x'), 'size'))
say s~command(.claims~new(.claims~new(.nil, 'x'), 'query size'))
signal on syntax name bad
say s~query(.claims~new(.nil, .claims~new(.nil, 'size')))
bad: say condition('o')~code 'isInstanceOf sent' .local~log~words 'times'
s~close
call sysfiledelete f
::class claims
::method init
  expose answer text
  use arg answer, text
::method isInstanceOf
  .local~log = .local~log 'isInstanceOf'
  return 1
::method request
  expose answer
  return answer
::method string
  expose text
  return text
```

```output
3
3
93.0 isInstanceOf sent 0 times
```

r[class.stream.deviation.183]
The option of `arrayIn`, `makeArray` and `arrayOut` is read as a string
argument, as the option of `open` is: its `makeString` method is sent to it,
and the characters of the answer decide. An object whose `makeString` answers
`L` or `C` works as that string does; an object with no `makeString` method,
one that has only `string` among them, and `.nil` raise `SYNTAX 88.909`, at
argument 1 for `arrayIn` and `makeArray` and at argument 2 for `arrayOut`. A
string whose first character is neither is the wrong option, `SYNTAX 93.915` for
`arrayIn` and `makeArray` and `SYNTAX 93.0` for `arrayOut`. ooRexx sends the
option the message `caselessStartsWith` instead, so for every object that is no
string, one whose `makeString` answers `L` among them, and for `.nil`, it
raises `SYNTAX 97.1`. Whether the option is a string is a property of its
class: an object that answers 1 to `isInstanceOf` is not asked, as the
`claims` line shows. The name that [`new`](r:class.stream.new) reads is a string
argument too: when what the name's `request` with `STRING` answers is no string,
or what `absolutePath` answers when the name claims to be a `File`, `new` raises
`SYNTAX 93.938`, `.nil` included, and sends that answer nothing. ooRexx sends
such an answer `==`, then converts it once more, sending it `request` with
`STRING` and then `makeString`: it takes the answer when that gives a string,
keeps the answer itself as the name that `string` answers, and converts it again
later; when that gives no string it raises `SYNTAX 88.909`. In the second
example the name's `request` answers a plain object and then an object whose
`makeString` gives a name, and a name that claims to be a `File` answers the
second from `absolutePath`. ooRexx raises `SYNTAX 88.909` for the first and
makes a stream named `made-name` for the others, after sending the answer
`request` and `makeString`.

```rexx
f = 'spec-stream-optobj-zq.tmp'
g = 'spec-stream-optobj-w-zq.tmp'
call charout f, 'ab'
call charout f
s = .stream~new(f)
w = .stream~new(g)
a = .array~of('x')
call try 's~arrayin(.ms~new("L"))~items'
call try 's~makearray(.ms~new("c"))~items'
call try 's~arrayin(.ms~new("Q"))'
call try 's~arrayin(.os~new("L"))'
call try 's~arrayin(.claims~new("L"))~items'
call try 's~makearray(.nil)'
call try 'w~arrayout(a, .ms~new("L"))'
call try 'w~arrayout(a, .ms~new("Q"))'
call try 'w~arrayout(a, .os~new("L"))'
call try 'w~arrayout(a, .nil)'
w~close
s~close
call sysfiledelete f
call sysfiledelete g
exit
try:
  signal on syntax name bad
  s~close
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class ms
::method init
  expose v
  use arg v
::method makestring
  expose v
  return v
::class os
::method init
  expose v
  use arg v
::method string
  expose v
  return v
::class claims subclass ms
::method isInstanceOf
  return 1
```

```output
s~arrayin(.ms~new("L"))~items => [1]
s~makearray(.ms~new("c"))~items => [2]
s~arrayin(.ms~new("Q")) => 93.915
s~arrayin(.os~new("L")) => 88.909
s~arrayin(.claims~new("L"))~items => [1]
s~makearray(.nil) => 88.909
w~arrayout(a, .ms~new("L")) => [0]
w~arrayout(a, .ms~new("Q")) => 93.0
w~arrayout(a, .os~new("L")) => 88.909
w~arrayout(a, .nil) => 88.909
```

```rexx
call try '.stream~new(.asks~new(.object~new))'
call try '.stream~new(.asks~new(.made~new))'
call try '.stream~new(.faked~new(.made~new))'
exit
try:
  .local~log = ''
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> ['r~string']' '|'.log
  return
bad: say arg(1) '=>' condition('o')~code '|'.log
  return
::class asks
::method init
  expose answer
  use arg answer
::method request
  expose answer
  return answer
::class faked
::method init
  expose answer
  use arg answer
::method isA
  return 1
::method absolutePath
  expose answer
  return answer
::class made
::method makeString
  .local~log = .log 'makeString'
  return 'made-name'
::method request
  .local~log = .log 'request'
  forward class (super)
::method string
  .local~log = .log 'string'
  forward class (super)
::method unknown
  .local~log = .log arg(1)
  raise syntax 97.1 array (self, arg(1))
```

```output
.stream~new(.asks~new(.object~new)) => 93.938 |
.stream~new(.asks~new(.made~new)) => 93.938 |
.stream~new(.faked~new(.made~new)) => 93.938 |
```

r[class.stream.args.strings]
The string that `charOut`, `lineOut` and `say` write is read as [the string
value](r:class.index.string) that a method takes from an argument: the
`makeString` method of an object that is not a string is sent to it and its
answer is written. An argument that has no `makeString` method, `.nil` and an
object that has only `string` among them, raises `SYNTAX 88.909`; it is checked
before the stream is opened. A call whose start or line number is also in error
raises the error of one of them, as [the precedence
rule](r:conv.error.precedence) says. An argument that is a `String`, a number
or a `MutableBuffer`, or an object with a `makeString` method, is written as
that string. The items that `arrayOut` writes are read in the same way, one at
a time, by the `lineOut` or `charOut` that `arrayOut` sends; the items before a
failing one are written ([the `arrayOut` rule](r:class.stream.arrayout) has the
details).

```rexx
f = 'spec-stream-strings-zq.tmp'
s = .stream~new(f)
call try 's~lineOut(.nil)'
call try 's~lineOut(.object~new)'
call try 's~lineOut(.only_string~new)'
call try 's~charOut(.nil)'
call try 's~say(.object~new)'
say s~state
call try 's~lineOut(12)'
call try 's~lineOut(.has_makestring~new)'
call try 's~lineOut(.mutablebuffer~new("buffer"))'
call try 's~charOut(1.50)'
call try 's~say'
call try 's~lineOut("")'
say s~state
s~close
say translate(charin(f, 1, 200), '~', '0a'x)
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class only_string
::method string
  return 'only-string'
::class has_makestring
::method makestring
  return 'made-string'
```

```output
s~lineOut(.nil) => 88.909
s~lineOut(.object~new) => 88.909
s~lineOut(.only_string~new) => 88.909
s~charOut(.nil) => 88.909
s~say(.object~new) => 88.909
UNKNOWN
s~lineOut(12) => [0]
s~lineOut(.has_makestring~new) => [0]
s~lineOut(.mutablebuffer~new("buffer")) => [0]
s~charOut(1.50) => [0]
s~say => [0]
s~lineOut("") => [0]
READY
12~made-string~buffer~1.50~~
```

r[class.stream.lines]
`lines` takes an option, as [LINES](r:bif.lines.args) does, but the option
that a message has when none is given is `C`: the answer is the number of
lines left. `N` answers 1 or 0 as the function does. Only the first character
of the option counts, in either case. An option that is the null string, a
number or begins with another character raises `SYNTAX 93.915`.

```rexx
f = 'spec-stream-lines-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
s = .stream~new(f)
say lines(f) s~lines s~lines('N') s~lines('C') s~lines('normal') s~lines('cx')
x = s~linein
say lines(f) s~lines s~lines('N') s~lines('count')
x = s~charin(, 2)
say s~lines s~lines('N')
x = s~linein
x = s~linein
say s~lines s~lines('N') s~lines('C')
call try 's~lines("")'
call try 's~lines("x")'
call try 's~lines(1)'
call try 's~lines("N", 1)'
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
1 3 1 3 1 3
1 2 1 2
2 1
0 0 0
s~lines("") => 93.915
s~lines("x") => 93.915
s~lines(1) => 93.915
s~lines("N", 1) => 88.922
```

r[class.stream.notready]
A method that cannot read or write all that it was asked to raises the
NOTREADY condition in the code that sent the message, as [a function
does](r:bif.index.stream.notready): at the end of the data, when the stream
cannot be opened, and when a write fails. `condition('D')` is the name of the
stream as [`string`](r:class.stream.string) answers it, in the spelling that
`new` was given, and `condition('C')` is `NOTREADY`. The condition is not an
error: when it is not trapped the method goes on and answers as its rules say.
Four methods raise nothing in the code that sent the message, at the end of
the data and for a stream that cannot be opened alike: `arrayIn` and
`makeArray` answer what they read, an empty array for such a stream, and the
state shows the outcome; `supplier` raises nothing, and nor does the `next` of
the supplier that it answers; `say` answers what its `lineOut` answers, `1`
when the stream cannot be opened. The second example shows them with the
methods that do raise.

```rexx
f = 'spec-stream-notready-zq.tmp'
call lineout f, 'one'
call lineout f
s = .stream~new('./' || f)
n = .stream~new('spec-stream-notready-none-zq.tmp')
w = .stream~new('spec-stream-notready-nodir-zq/x')
call on notready name trap
say s~linein
say '[' || s~linein || ']'
say '[' || n~linein || ']' n~state
say '[' || s~charin(, 3) || ']'
say '[' || s~charin(9, 1) || ']'
say w~lineout('x') w~state
signal on notready name stop
x = s~linein
say 'not reached'
stop: say 'stopped:' condition('c') condition('d')
s~close
call sysfiledelete f
exit
trap: say '  NOTREADY' condition('d')
  return
```

```output
one
[]
  NOTREADY ./spec-stream-notready-zq.tmp
[] ERROR
  NOTREADY spec-stream-notready-none-zq.tmp
[]
  NOTREADY ./spec-stream-notready-zq.tmp
[]
  NOTREADY ./spec-stream-notready-zq.tmp
1 ERROR
  NOTREADY spec-stream-notready-nodir-zq/x
stopped: NOTREADY ./spec-stream-notready-zq.tmp
```

```rexx
f = 'spec-stream-notready2-zq.tmp'
call lineout f, 'one'
call lineout f
s = .stream~new(f)
n = .stream~new('spec-stream-notready2-none-zq.tmp')
w = .stream~new('spec-stream-notready2-nodir-zq/x')
call on notready name trap
say 'arrayIn' s~arrayin~items s~state
say 'again' s~arrayin('C')~items s~arrayin~items
say 'makeArray' s~makearray~items
s~close
p = s~supplier
say 'made' p~available
p~next
say 'moved' p~available
say 'none' n~arrayin~items n~state n~makearray~items n~supplier~available
say 'say' w~say('x') w~state
say '--'
say 'lines' n~lines n~state
say 'command' w~command('open')~left(6)
say 'arrayOut' w~arrayout(.array~of(1, 2))
s~close
call sysfiledelete f
exit
trap: say '  trap' condition('d')
  return
```

```output
arrayIn 1 NOTREADY
again 0 0
makeArray 0
made 1
moved 0
none 0 ERROR 0 0
say 1 ERROR
--
lines 0 ERROR
  trap spec-stream-notready2-none-zq.tmp
command ERROR:
  trap spec-stream-notready2-nodir-zq/x
arrayOut 2
  trap spec-stream-notready2-nodir-zq/x
```

## Opening, closing and positioning

r[class.stream.open]
`open` opens the stream as [OPEN](r:bif.stream.open.result) does, with the
options of [the option rule](r:bif.stream.open.mode) in its one argument, a
string that may be left out, and answers `READY:`, or `ERROR:` with the host's
number and the NOTREADY condition when it cannot. An option that is not
allowed, such as a word that no option starts with, raises `SYNTAX 93.0`, and
the stream is not open after it, also when it was. The state is that of [the
state rule](r:class.stream.state). Opening a stream that is open opens it
afresh, as [the function does](r:bif.stream.open.again). When `open` with
`BINARY` and no `RECLENGTH` raises `SYNTAX 93.0`, the stream is `UNKNOWN`
afterwards, as [after the command](r:bif.stream.open.binary.failed).

```rexx
f = 'spec-stream-open-zq.tmp'
call lineout f, 'abc'
call lineout f
s = .stream~new(f)
say s~open('read') s~state
say s~lineout('x') s~state
say s~open s~state '['s~charin(, 2)']'
say s~open('REP') s~query('size')
say s~close
say s~open s~state
signal on syntax name bad
say s~open('bogus')
bad: say condition('o')~code s~state
say s~open s~state
signal on syntax name bad2
say s~open('read write')
bad2: say condition('o')~code s~state
signal off syntax
n = .stream~new('spec-stream-open-nodir-zq/x')
call on notready name trap
say n~open~left(6) n~state
call sysfiledelete f
exit
trap: say 'NOTREADY' condition('d')
  return
```

```output
READY: READY
1 ERROR
READY: READY [ab]
READY: 0
READY:
READY: READY
93.0 UNKNOWN
READY: READY
93.0 UNKNOWN
ERROR: ERROR
NOTREADY spec-stream-open-nodir-zq/x
```

r[class.stream.close]
`close` closes the stream and answers `READY:`, and the stream is then
`UNKNOWN`; what was written is in the file, and the next use of the stream
opens it afresh, as [CLOSE](r:bif.stream.close) says. When what was written
cannot reach the file, `close` answers `ERROR:` and the host's number, raises
NOTREADY and leaves the state `ERROR` ([the rule](r:bif.stream.write.failed.close)). A
stream that is not
open has nothing to close: `close` answers the null string and the state is
`UNKNOWN`.

```rexx
f = 'spec-stream-close-zq.tmp'
s = .stream~new(f)
say '['s~close']' s~state
say s~lineout('first') s~state
say s~close s~state
say '['s~close']' s~state
say s~linein s~state
say s~close
say .stream~new(f)~chars
call sysfiledelete f
```

```output
[] UNKNOWN
0 READY
READY: UNKNOWN
[] UNKNOWN
first READY
READY:
6
```

r[class.stream.flush]
`flush` answers `READY:` and leaves the state as it was, [as FLUSH
does](r:bif.stream.flush), also for a stream that is not open. What it forces
out is in the file afterwards, so a stream that reads the file after the
writing stream was flushed sees it. An instance may keep what it writes until
it is flushed or closed, as the stream that a function names may: another
stream on the same file, an instance or a function, may not see it before
then, as the second example shows.

```rexx
f = 'spec-stream-flush-zq.tmp'
s = .stream~new(f)
say s~flush s~state
say s~lineout('data') s~flush s~state
r = .stream~new(f)
say r~linein r~state
say r~close s~close
call sysfiledelete f
```

```output
READY: UNKNOWN
0 READY: READY
data READY
READY: READY:
```

```rexx
f = 'spec-stream-flush-seen-zq.tmp'
a = .stream~new(f)
x = a~lineout('one')
b = .stream~new(f)
say '[' || b~linein || ']' b~state
x = b~close
x = a~flush
b = .stream~new(f)
say '[' || b~linein || ']' b~state
x = b~close
x = a~close
call lineout f, 'two'
b = .stream~new(f)
say b~lines
x = b~close
call lineout f
call sysfiledelete f
```

```output
[] NOTREADY
[one] READY
1
```

r[class.stream.query]
`query` answers what [QUERY](r:bif.stream.query.words) answers for the word in
its one argument, a string: the position, the size, the type, the file name
that exists, the times and the handle, with the options and the shortenings
that the rules of QUERY give; its words are separated by
[whitespace](r:conv.string.whitespace), and a tab between the options is [Deviation
168](r:bif.stream.deviation.168). The word `SEEK` is `POSITION`, and an argument that is the null string or only
whitespace answers as `DATETIME` does. A word that is none of those, and words after it
that the query does not take, raise `SYNTAX 93.0`; a missing argument raises
`SYNTAX 93.901`. The answers are strings, the null string where the function
answers it. It sends no message.

```rexx
f = 'spec-stream-query-zq.tmp'
call charout f, 'abcdef' || '0a'x || 'gh'
call charout f
s = .stream~new(f)
say '['s~query('position')']' '['s~query('handle')']' s~query('size')
say s~query('streamtype') s~query('exists')~endsWith(f) s~state
x = s~charin(, 3)
say s~query('position') s~query('position read') s~query('position write')
say s~query('p w c') s~query('position read line') s~query('streamtype')
say s~query('size')~class~id s~query('handle')~datatype('W')
say s~query('timestamp')~length s~query('datetime')~length
call try 's~query("bogus")'
call try 's~query("size 1")'
call try 's~query("position x")'
call try 's~query'
call try 's~query("size", 1)'
s~close
say '['s~query('position')']' s~query('size') s~query('streamtype')
call sysfiledelete f
say '['s~query('size')']' '['s~query('exists')']' s~query('streamtype')
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
[] [] 9
UNKNOWN 1 UNKNOWN
4 4 10
10 1 PERSISTENT
String 1
19 17
s~query("bogus") => 93.0
s~query("size 1") => 93.0
s~query("position x") => 93.0
s~query => 93.901
s~query("size", 1) => 93.902
[] 9 UNKNOWN
[] [] UNKNOWN
```

r[class.stream.seek]
`seek` and `position` do the same: they set a position of the stream and
answer the new one, as [SEEK](r:bif.stream.seek) does, with the offset and the
options in their one argument, a string; a tab between them is [Deviation
168](r:bif.stream.deviation.168). A missing argument raises `SYNTAX
88.901`, an offset that is not a whole number or an option that is none of
those of SEEK `SYNTAX 93.0`, and an argument that holds no offset, the null
string for one, `SYNTAX 93.903`. Neither method sends a message, and neither
sends the other; [`command`](r:class.stream.command.sends) sends `position`
for both of its commands.

```rexx
f = 'spec-stream-seek-zq.tmp'
call charout f, '0123456789'
call charout f
s = .stream~new(f)
say s~seek(3) s~query('position read') s~query('position write')
say s~position('=5 read') s~position('+2 read') s~position('-1 read')
say s~position('<2 read') '[' || s~charin(, 1) || ']'
say s~seek('4 write') s~seek('8 read') s~query('position')
say s~position(' 6  read  char ') s~seek('<0 write')
say s~seek('20 read') '[' || s~charin(, 1) || ']'
call try 's~seek'
call try 's~position'
call try 's~seek("x")'
call try 's~seek("2 bogus")'
call try 's~seek("2 read write")'
call try 's~seek("")'
call try 's~position(" ")'
call try 's~seek(1, 2)'
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
3 3 3
5 7 6
9 [8]
4 8 8
6 11
20 []
s~seek => 88.901
s~position => 88.901
s~seek("x") => 93.0
s~seek("2 bogus") => 93.0
s~seek("2 read write") => 93.0
s~seek("") => 93.903
s~position(" ") => 93.903
s~seek(1, 2) => 88.922
```

r[class.stream.command]
`command` carries out the command in its one argument, a string, as [the
command of STREAM](r:bif.stream.command) does: the first word names the
command and may be shortened, in either case, and the commands are `OPEN`,
`CLOSE`, `FLUSH`, `SEEK`, `POSITION` and `QUERY`, with the options and the
answers that their rules give. A first word that no command starts with, and
so the name of another method, raises `SYNTAX 93.914`; words after `CLOSE` or
`FLUSH`, an option or a word that the command does not know raise `SYNTAX
93.0`, and `SEEK` or `POSITION` without an offset `SYNTAX 93.903`. A missing
argument raises `SYNTAX 93.901`. The answer is the answer of the method that
carries the command out, [which the next rule
names](r:class.stream.command.sends). A command that is the null string or only whitespace closes the stream, as `close` does, and answers what `close` answers.

```rexx
f = 'spec-stream-command-zq.tmp'
call charout f, 'abcdef'
call charout f
s = .stream~new(f)
say s~command('open read') s~command('seek 3 read') s~command('query position')
say s~command('QUERY size') s~command('q st') s~command('f') s~command('c')
say s~command('o') s~command('p =2') s~command('se <1 read') s~command('cl')
say '['s~command('close')']' s~state
call try 's~command("frob")'
call try 's~command("state")'
call try 's~command("description")'
call try 's~command("opened")'
call try 's~command("close now")'
call try 's~command("flush now")'
call try 's~command("seek")'
call try 's~command("seek x")'
call try 's~command("open bogus")'
call try 's~command("query bogus")'
call try 's~command'
call try 's~command(1)'
call try 's~command("query size", 2)'
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
READY: 3 3
6 PERSISTENT READY: READY:
READY: 2 6 READY:
[] UNKNOWN
s~command("frob") => 93.914
s~command("state") => 93.914
s~command("description") => 93.914
s~command("opened") => 93.914
s~command("close now") => 93.0
s~command("flush now") => 93.0
s~command("seek") => 93.903
s~command("seek x") => 93.0
s~command("open bogus") => 93.0
s~command("query bogus") => 93.0
s~command => 93.901
s~command(1) => 93.914
s~command("query size", 2) => 93.902
```

```rexx
f = 'spec-stream-cmdq-zq.tmp'
call charout f, 'abcdef'
call charout f
s = .stream~new(f)
say s~command('open read') s~command('seek 3 read') s~command('query seek') s~command('QUERY SEEK write')
say (s~command('query') == s~query('datetime')) (s~query('') == s~query('datetime')) (s~query('  ') == s~query('datetime'))
say '['s~command('')']' s~state
say '['s~command('')']' s~state
say s~open s~state '['s~command('  ')']' s~state
say s~query('seek') '['s~query('seek read')']' length(s~query(''))
call try 's~query("seek read write")'
call try 's~query("seeker")'
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
READY: 3 3 0
1 1 1
[READY:] UNKNOWN
[] UNKNOWN
READY: READY [READY:] UNKNOWN
 [] 17
s~query("seek read write") => 93.0
s~query("seeker") => 93.0
```

r[class.stream.command.sends]
`command` sends one message to the receiver for a command that it carries out,
after it has split the first word from the rest, and none for a command it
refuses. `CLOSE` sends `close` and `FLUSH` sends `flush`, with no argument.
`OPEN` sends `open`, `SEEK` and `POSITION` send `position`, and `QUERY` sends
`query`, each with one argument: the rest of the command after the word and
one blank, in upper case, with the other blanks and tabs as they were. `SEEK` sends
`position`, not `seek`. The answer of the message is the answer of `command`,
whatever it is, and an error that the message raises is the error of
`command`. A command that has words after `CLOSE` or `FLUSH`, or an unknown
first word, sends nothing. A command that is the null string or only whitespace
sends `close` with no argument, and `QUERY` with nothing after it sends `query`
with the null string. In the example a log lists each message as its
name, the number of its arguments after a `#`, and the argument in brackets.

```rexx
f = 'spec-stream-commandsends-zq.tmp'
call charout f, 'abcdef'
call charout f
s = .spy~new(f)
call show 'open read'
call show 'OPEN  Read'
call show 'seek =2 read'
call show 'SE 3'
call show 'position <1 write'
call show 'p'
call show 'query  size '
call show 'q st'
call show 'flush'
call show 'f'
call show 'close'
call show 'c'
call show 'close now'
call show 'flush now'
call show 'frob'
call show 'state'
call show 'open bogus'
s~log = ''
s~answer = 'made up'
say '[' || s~command('close') || ']' s~log
s~log = ''
s~answer = .nil
say '[' || s~command('query size') || ']' s~log
s~answer = 'RANS'
s~log = ''
x = s~seek(2)
say 'seek:' s~log
s~log = ''
x = s~query('size')
say 'query:' s~log
x = s~open('read')
s~log = ''
s~uninit
say 'uninit: [' || s~log || ']'
call sysfiledelete f
exit
show:
  s~log = ''
  signal on syntax name bad
  r = s~command(arg(1))
  say left(arg(1), 20) '=> [' || r || ']' s~log
  s~close
  return
bad: say left(arg(1), 20) '=>' condition('o')~code s~log
  return
::class spy subclass stream
::attribute log
::attribute answer
::method init
  expose log answer
  log = ''
  answer = 'RANS'
  forward class (super)
::method open
  expose log answer
  log = log 'open#' || arg() || '[' || arg(1) || ']'
  if answer \= 'RANS' then return answer
  forward class (super)
::method close
  expose log answer
  log = log 'close#' || arg()
  if answer \= 'RANS' then return answer
  forward class (super)
::method flush
  expose log
  log = log 'flush#' || arg()
  forward class (super)
::method position
  expose log
  log = log 'position#' || arg() || '[' || arg(1) || ']'
  forward class (super)
::method seek
  expose log
  log = log 'seek#' || arg() || '[' || arg(1) || ']'
  forward class (super)
::method query
  expose log answer
  log = log 'query#' || arg() || '[' || arg(1) || ']'
  if answer \= 'RANS' then return answer
  forward class (super)
```

```output
open read            => [READY:]  open#1[READ]
OPEN  Read           => [READY:]  open#1[ READ]
seek =2 read         => [2]  position#1[=2 READ]
SE 3                 => [3]  position#1[3]
position <1 write    => [6]  position#1[<1 WRITE]
p                    => 93.903  position#1[]
query  size          => [6]  query#1[ SIZE ]
q st                 => [UNKNOWN]  query#1[ST]
flush                => [READY:]  flush#0
f                    => [READY:]  flush#0
close                => []  close#0
c                    => []  close#0
close now            => 93.0 
flush now            => 93.0 
frob                 => 93.914 
state                => 93.914 
open bogus           => 93.0  open#1[BOGUS]
[made up]  close#0
[The NIL object]  query#1[SIZE]
seek:  seek#1[2]
query:  query#1[size]
uninit: []
```

```rexx
s = .spy~new('spec-stream-spy-zq.tmp')
say '['s~command('')']' s~log
s~log = ''
say '['s~command('   ')']' s~log
s~log = ''
say '['s~command('query')']' s~log
s~log = ''
say '['s~command('query ')']' s~log
s~log = ''
say '['s~command('query seek')']' s~log
::class spy subclass stream
::attribute log
::method init
  self~log = ''
  forward class (super) continue
::method close
  self~log = self~log 'close#'arg()
  forward class (super)
::method query
  self~log = self~log 'query#'arg() || '['arg(1)']'
  forward class (super)
::method position
  self~log = self~log 'position#'arg() || '['arg(1)']'
  forward class (super)
```

```output
[]  close#0
[]  close#0
[]  query#1[]
[]  query#1[]
[]  query#1[SEEK]
```

## Writing lines and arrays

r[class.stream.say]
`say` writes a line, as `lineOut` does with one argument: the answer of `say`
is the answer of that `lineOut`, 0 when the line was written, as
[LINEOUT](r:bif.lineout.result) answers, and its string is checked [as the
string of `lineOut` is](r:class.stream.args.strings). The argument is
optional; without it `say` writes an empty line. It takes at most one
argument. The messages that `say` sends are those of [the next
rule](r:class.stream.say.sends).

```rexx
f = 'spec-stream-say-zq.tmp'
s = .stream~new(f)
say s~say('one') s~state
say s~say
say s~say(12)
say s~say('a b')
signal on syntax name bad
say s~say(.nil)
bad: say condition('o')~code
signal off syntax
signal on syntax name bad2
say s~say('x', 'y')
bad2: say condition('o')~code
s~close
say translate(charin(f, 1, 100), '~', '0a'x)
call sysfiledelete f
```

```output
0 READY
0
0
0
88.909
93.902
one~~12~a b~
```

r[class.stream.say.sends]
`say` sends `lineOut` to the receiver, with one argument, the argument of
`say` itself and not its string value, or the null string when it has none. It
sends nothing else and reads nothing from its argument: a subclass that
overrides `lineOut` sees every `say`, and it is `lineOut` that checks the
string. The answer of `say` is the answer of that message, whatever it is, or
no value when the message answers none, so that its answer as a term raises
`SYNTAX 91.999`.

```rexx
f = 'spec-stream-saysends-zq.tmp'
s = .loud~new(f)
say s~say('one')
say s~say
say s~say(12)
x = s~say(.shown~new)
signal on syntax name bad0
x = s~say(.nil)
bad0: say condition('o')~code
s~answer = 'zz'
say s~say('two')
s~answer = 'NOANSWER'
signal on syntax name bad
say s~say('three')
bad: say condition('o')~code
signal off syntax
s~close
call sysfiledelete f
exit
::class shown
::method makestring
  return 'made'
::class loud subclass stream
::attribute answer
::method init
  expose answer
  answer = 'RANS'
  forward class (super)
::method lineout
  expose answer
  if arg(1) == .nil then kind = '.nil'
  else kind = arg(1)~class~id
  say '  lineout gets' arg() 'argument:' kind
  if answer = 'NOANSWER' then return
  if answer \= 'RANS' then return answer
  forward class (super)
```

```output
  lineout gets 1 argument: String
0
  lineout gets 1 argument: String
0
  lineout gets 1 argument: String
0
  lineout gets 1 argument: SHOWN
  lineout gets 1 argument: .nil
88.909
  lineout gets 1 argument: String
zz
  lineout gets 1 argument: String
91.999
```

r[class.stream.arrayin]
`arrayIn` reads the stream from its read position to its end and answers a new
`Array` of strings. With no argument, or with an argument whose first
character is `L` in either case, the items are the lines, without their [line
ends](r:bif.index.stream.line-end), the first one a partial line when the
stream was read part of the way into it; with an argument whose first
character is `C` they are the characters, a line end among them, one to an
item. Any other argument, the null string and a number among them, raises
`SYNTAX 93.915`. The stream is read as [LINEIN](r:bif.linein.result) and
[CHARIN](r:bif.charin.result) read, and the read position is at the end
afterwards: the state is `NOTREADY` ([the end of the
characters](r:class.stream.arrayin.end)). A stream that is at its
end, and one that cannot be read, give an empty array, and a stream that
cannot be read is `ERROR`.

```rexx
f = 'spec-stream-arrayin-zq.tmp'
call charout f, 'alpha' || '0a'x || 'be' || '0d0a'x || '0a'x || 'gamma' || '0a'x
call charout f, 'last'
call charout f
s = .stream~new(f)
say s~charin(, 2)
a = s~arrayin
say a~class~id a~items '[' || a~makeString('L', '|') || ']' s~state
say s~arrayin~items s~state '['s~linein']'
s~close
a = s~arrayin('chars')
say a~items a~at(1) a~at(6)~c2x a~at(a~items)
do o over 'L', 'l', 'lines', 'LX', 'Chars', 'c', 'cats'
  s~close
  say o s~arrayin(o)~items
end
do o over '', 'x', 1, ' L'
  call try o
end
n = .stream~new('spec-stream-arrayin-none-zq.tmp')
say n~arrayin~items n~state n~description~left(6)
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  say '[' || arg(1) || ']' s~arrayin(arg(1))~items
  return
bad: say '[' || arg(1) || ']' condition('o')~code
  return
```

```output
al
Array 5 [pha|be||gamma|last] NOTREADY
0 NOTREADY []
21 a 0A t
L 5
l 5
lines 5
LX 5
Chars 21
c 21
cats 21
[] 93.915
[x] 93.915
[1] 93.915
[ L] 93.915
0 ERROR ERROR:
```

r[class.stream.arrayin.end]
A read that finds nothing at the end of the data leaves the stream `NOTREADY`
with the description `NOTREADY:EOF`, [as for the
functions](r:bif.stream.description.end), and that holds for the `charIn` that
`arrayIn` sends to read the characters, at the end of them.

```rexx
f = 'spec-stream-arrayin-end-zq.tmp'
call charout f, 'ab'
call charout f
s = .stream~new(f)
say s~arrayin('chars')~items s~state s~description
s~close
say s~charin(, 2) s~state '[' || s~charin || ']' s~state s~description
s~close
call sysfiledelete f
```

```output
2 NOTREADY NOTREADY:EOF
ab READY [] NOTREADY NOTREADY:EOF
```

r[class.stream.arrayin.sends]
`arrayIn` reads its argument as a string argument, as [Deviation
183](r:class.stream.deviation.183) says, and sends it no other message to find
the option; when the first character is neither `L` nor `C` the option is
wrong and `SYNTAX 93.915` is raised. Then, for the
lines, it sends `lines` with no argument to the receiver once, before it
reads, and reads that answer as a whole number that is not negative, whatever
it is used for: another answer raises `SYNTAX 93.906`, and the array is the
same whatever the number is. The lines are then read from the stream directly;
no `lineIn` is sent. For the characters it sends `chars` with no argument
once, with the same check of the answer, and then `charIn`, with no argument,
once for each character and once more: it stops when a `charIn` raises
NOTREADY, and the answer of that one is not an item. The `charIn` of `Stream`
raises it at the end of the data, and so does one that a subclass writes with
`RAISE NOTREADY`. The answer of `arrayIn` is the array. Where a large `lines`
answer starts to be refused is not specified.

```rexx
f = 'spec-stream-arrayinsends-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
.local~log = ''
s = .spy~new(f)
s~count = 5
a = s~arrayin
say a~items a~makeString('L', ',') .local~log
do n over 0, ' 3 ', '1e1', 2.5, -1, 'x', .nil
  s~close
  s~count = n
  call try n
end
s~close
s~count = 0
.local~log = ''
a = s~arrayin('chars')
say a~items a~makeString('L', ',') .local~log
s~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  .local~log = ''
  a = s~arrayin
  say '[' || arg(1) || ']' '->' a~items .local~log
  return
bad: say '[' || arg(1) || ']' '=>' condition('o')~code .local~log
  return
::class spy subclass stream
::attribute count
::attribute reads
::method lines
  .local~log = .local~log 'lines'
  return self~count
::method chars
  .local~log = .local~log 'chars'
  self~reads = 0
  return self~count
::method linein
  .local~log = .local~log 'linein'
  forward class (super)
::method charin
  .local~log = .local~log 'charin'
  self~reads = self~reads + 1
  if self~reads > 3 then raise notready
  return 'c' || self~reads
```

```output
2 one,two  lines
[0] -> 2  lines
[ 3 ] -> 2  lines
[1e1] -> 2  lines
[2.5] => 93.906  lines
[-1] => 93.906  lines
[x] => 93.906  lines
[The NIL object] => 93.906  lines
3 c1,c2,c3  chars charin charin charin charin
```

r[class.stream.makearray]
`makeArray` does what [`arrayIn`](r:class.stream.arrayin) does, with the same
argument: it answers a new `Array` of the lines of the stream, or of its
characters, and an argument that `arrayIn` refuses is refused with the same
error. It takes at most one argument. The message `request` with the argument
`ARRAY`, sent to a stream, is answered by `makeArray` too, so the lines of a
stream are what `arrayOut` of another stream writes when it is given the
stream.

```rexx
f = 'spec-stream-makearray-zq.tmp'
g = 'spec-stream-makearray2-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
s = .stream~new(f)
a = s~makearray
say a~class~id a~items a~makeString('L', ',') s~state
s~close
say s~makearray('chars')~items
s~close
say s~makearray('c')~items
s~close
call try 's~makearray("x")'
call try 's~makearray(1)'
call try 's~makearray("l", 2)'
call try 's~request("ARRAY")~items'
s~close
d = .stream~new(g)
say d~arrayout(s) d~close
say .stream~new(g)~makearray~makeString('L', ',')
s~close
call sysfiledelete f
call sysfiledelete g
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
Array 2 one,two NOTREADY
8
8
s~makearray("x") => 93.915
s~makearray(1) => 93.915
s~makearray("l", 2) => 93.902
s~request("ARRAY")~items => 2
0 READY:
one,two
```

r[class.stream.makearray.sends]
`makeArray` sends `arrayIn` to the receiver, once, with the argument of
`makeArray` when it has one and with no argument when it has none, and sends
nothing else. It answers what `arrayIn` answers, an object that is no array
included.

```rexx
f = 'spec-stream-makearraysends-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
t = .spy~new(f)
say t~makearray~items t~log
t~close
say t~makearray('c')~items t~log
t~close
t~answer = 'zz'
say t~makearray('l') t~log
t~answer = .nil
say (t~makearray == .nil) t~log
t~answer = 'RANS'
t~close
call sysfiledelete f
exit
::class spy subclass stream
::attribute log
::attribute answer
::method init
  self~log = ''
  self~answer = 'RANS'
  forward class (super)
::method arrayin
  self~log = self~log 'arrayin#' || arg() || '[' || arg(1) || ']'
  if self~answer \= 'RANS' then return self~answer
  forward class (super)
```

```output
2  arrayin#0[]
8  arrayin#0[] arrayin#1[c]
zz  arrayin#0[] arrayin#1[c] arrayin#1[l]
1  arrayin#0[] arrayin#1[c] arrayin#1[l] arrayin#0[]
```

r[class.stream.arrayout]
`arrayOut` writes the items of the collection in its first argument to the
stream, one `lineOut` for each item, or one `charOut` for each when the second
argument says characters, and answers the number of items that were not
written: 0 when all were. The first argument is sent `request` with the
argument `ARRAY`, which an `Array`, a `List`, a `Set`, a `Queue` and a stream
answer with an array of their items, and the items are written in the order of
that array, an empty slot giving none; an argument whose answer is not an
array, `.nil` among them, raises `SYNTAX 98.913`. The second argument is
optional: it is read as a string argument ([Deviation
183](r:class.stream.deviation.183)), and its first character must be `L` for
lines or `C` for characters, in either case, or `SYNTAX 93.0` is raised. The
option is read before the first argument is sent `request`, and a call
whose option and first argument are both in error raises the error of one of
them, as [the precedence rule](r:conv.error.precedence) says. An item is
written as `lineOut` and `charOut` read their string, so an item that has no
`makeString` method raises `SYNTAX 88.909` in the write of that item, after the
items before it were written. When a write raises NOTREADY the writing ends at
that item, which was not written: the answer is the number of items from it to
the end. A missing first argument raises `SYNTAX 93.901` when there is no other
argument, and `SYNTAX 93.903` when the option follows it; that check comes
before the option is read. More than two arguments raise `SYNTAX 93.902`. An
empty array writes nothing and does not open the stream.
Whether the answer of `request`, or what the option's `makeString` answers, is
an array or a string is a property of its class, and no message is sent to it
for that.

```rexx
f = 'spec-stream-arrayout-zq.tmp'
s = .stream~new(f)
say s~arrayout(.array~of('one', 'two')) s~state
say s~arrayout(.list~of('three')) s~arrayout(.array~of(4, 5), 'C')
say s~arrayout(.array~new(3)~~put('six', 1)~~put('eight', 3), 'lines')
say s~arrayout(.array~new) s~arrayout(.array~new(2))
say s~arrayout(.array~of('x', 'y'), 'L')
say s~arrayout(.array~of('z'), 'c')
say s~arrayout(.set~of('set')) s~arrayout(.queue~of('q1', 'q2'))
e = .stream~new('spec-stream-arrayout-empty-zq.tmp')
say e~arrayout(.array~new) e~state '[' || e~query('exists') || ']'
s~close
say translate(charin(f, 1, 200), '~', '0a'x)
call try 's~arrayout'
call try 's~arrayout(, "L")'
call try 's~arrayout(.array~of(1), "x")'
call try 's~arrayout(.nil)'
call try 's~arrayout(.object~new)'
call try 's~arrayout(.array~of(1), "L", 3)'
call try 's~arrayout(.array~of("p", .nil, "q"))'
call try 's~arrayout(.array~of("a", .object~new), "C")'
s~close
say translate(charin(f, 1, 200), '~', '0a'x)
r = .stream~new(f)
r~open('read')
say r~arrayout(.array~of('a', 'b', 'c')) r~state r~arrayout(.array~new)
r~close
call sysfiledelete f
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class opt
::attribute word
::method init
  self~word = arg(1)
::method left
  return self~word
```

```output
0 READY
0 0
0
0 0
0
0
0 0
0 UNKNOWN []
one~two~three~45six~eight~x~y~zset~q1~q2~
s~arrayout => 93.901
s~arrayout(, "L") => 93.903
s~arrayout(.array~of(1), "x") => 93.0
s~arrayout(.nil) => 98.913
s~arrayout(.object~new) => 98.913
s~arrayout(.array~of(1), "L", 3) => 93.902
s~arrayout(.array~of("p", .nil, "q")) => 88.909
s~arrayout(.array~of("a", .object~new), "C") => 88.909
one~two~three~45six~eight~x~y~zset~q1~q2~p~a
3 ERROR 0
```

```rexx
.local~log = ''
s = .stream~new('spec_never_written.txt')
say try(s, .giver~new) try(s, .array~of('a'), .giver~new)
say 'sent' .local~log~words 'times'
exit
try: procedure
  use arg s, items, option
  signal on syntax name bad
  if arg(3, 'E') then s~arrayOut(items, option)
  else s~arrayOut(items)
  return 'written'
bad: return 'refused'
::class giver
::method makeArray
  return .claims~new
::method makeString
  return .claims~new
::class claims
::method isA
  .local~log = .local~log 'isA'
  return 1
::method isInstanceOf
  .local~log = .local~log 'isInstanceOf'
  return 1
```

```output
refused refused
sent 0 times
```

r[class.stream.arrayout.sends]
`arrayOut` sends, in this order: `request('ARRAY')` to the first argument, and then
`lineOut`, or `charOut` for the characters, to the receiver for each item in
turn, with the item itself as the one argument. It sends no other message to
the receiver, the array or an item; what the sends answer is not looked at,
except that a NOTREADY that a send raises ends the writing, as [the rule of
`arrayOut`](r:class.stream.arrayout) says. That condition reaches `arrayOut`
in two cases: the method that answers the send hands the message on with
`FORWARD` and no `CONTINUE`, and the `lineOut` of `Stream` raises it; or that
method raises it itself with `RAISE`. The writing then ends at that item, as
[the rule of `arrayOut`](r:class.stream.arrayout) says. It does not
reach `arrayOut` when the method sends the message on and answers afterwards,
as `FORWARD CONTINUE` and a message to `SUPER` do, nor when the `RAISE` is in
a routine that the method calls: `arrayOut` then sends `lineOut` for every
item and answers 0. An item is not read by `arrayOut`.

```rexx
f = 'spec-stream-arrayoutsends-zq.tmp'
call lineout f, 'orig'
call lineout f
items = .array~of('a', .shown~new, 'c')
do mode over 'record', 'forward', 'continue', 'super', 'raise', 'helper'
  s = .spy~new(f)
  s~mode = mode
  s~open('read')
  say left(mode, 9) s~arrayout(items) s~state s~log
  s~close
end
.local~log = ''
s = .spy~new(f)
s~mode = 'record'
say s~arrayout(.arr~of('p', 'q'), 'L') .local~log s~log
call sysfiledelete f
exit
::routine help
  raise notready
  return 0
::class shown
::method makestring
  return 'shown'
::class spy subclass stream
::attribute log
::attribute mode
::method init
  self~log = ''
  forward class (super)
::method lineout
  self~log = self~log 'lineOut(' || arg(1)~class~id || ')'
  .local~log = .local~log 'lineOut'
  select
    when self~mode = 'record' then return 0
    when self~mode = 'forward' then forward class (super)
    when self~mode = 'continue' then do
      forward class (super) continue
      return result
    end
    when self~mode = 'super' then return self~lineout:super(arg(1))
    when self~mode = 'raise' then do
      raise notready
      return 0
    end
    when self~mode = 'helper' then do
      call help
      return 0
    end
  end
::method charout
  self~log = self~log 'charOut'
  return 0
::class arr subclass array
::method request
  .local~log = .local~log 'request(' || arg(1) || ')'
  forward class (super)
```

```output
record    0 READY  lineOut(String) lineOut(SHOWN) lineOut(String)
forward   3 ERROR  lineOut(String)
continue  0 ERROR  lineOut(String) lineOut(SHOWN) lineOut(String)
super     0 ERROR  lineOut(String) lineOut(SHOWN) lineOut(String)
raise     3 READY  lineOut(String)
helper    0 READY  lineOut(String) lineOut(SHOWN) lineOut(String)
0  request(ARRAY) lineOut lineOut  lineOut(String) lineOut(String)
```

r[class.stream.supplier]
`supplier` answers a new [`StreamSupplier`](streamsupplier.md) that stands for
the lines of the receiver that are left, as [the rule of that
class](r:class.streamsupplier.entry) says: it is at the line that the stream
reads next, and making it reads that line. A stream that was read part of the
way into a line gives a supplier whose first item is the rest of that line, as
a plain `lineIn` would answer it there, and whose index is the number of the
line that the read position is in ([Deviation
140](r:class.stream.deviation.140)); the items after it are the following
lines, and the next `lineIn` answers the line after the first item. It takes
no argument: one raises `SYNTAX 93.902`. A stream that has no line left, or
cannot be read, gives a supplier that is not available; a last line that has
no line end and was read already is no line left. The messages that the stream
is sent are those of [the next rule](r:class.stream.supplier.sends).

```rexx
f = 'spec-stream-supplier-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
s = .stream~new(f)
p = s~supplier
say p~class~id p~index p~item p~available
say s~linein
q = s~supplier
say q~index q~item
q~next
say q~available
p~next
say p~index p~item p~available
s~close
n = .stream~new('spec-stream-supplier-none-zq.tmp')
say n~supplier~available n~state
s = .stream~new(f)
signal on syntax name bad
x = s~supplier(1)
bad: say condition('o')~code
s~close
call sysfiledelete f
```

```output
StreamSupplier 1 one 1
two
3 three
0
2 two 1
0 UNKNOWN
93.902
```

```rexx
f = 'spec-stream-supplier-mid-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
s = .stream~new(f)
x = s~charin(, 5)
p = s~supplier
say p~index p~item
p~next
say p~index p~item
s~close
call sysfiledelete f
```

```output
2 wo
3 three
```

```rexx
f = 'spec-stream-supplier-last-zq.tmp'
call charout f, 'one' || '0a'x || 'two'
call charout f
s = .stream~new(f)
say s~linein s~linein s~state
p = s~supplier
say p~available s~state
s~close
call sysfiledelete f
```

```output
one two READY
0 NOTREADY
```

r[class.stream.supplier.sends]
The supplier that `supplier` makes sends the stream, in this order, `state`,
then `open` with the argument `read` when that answer is `UNKNOWN`, then
`state` again and then one `lineIn` when it is made: with no argument when the stream
was read part of the way into a line, so that its answer is the rest of that
line as [Deviation 140](r:class.stream.deviation.140) says, and otherwise with
one argument, the number of the line to read. For each `next` it sends
`lineIn` with the number of the next line; the other methods of the supplier
send nothing. `supplier` sends nothing else, apart from the `close` that
[the rule of `StreamSupplier`](r:class.streamsupplier.sends) says. The first
answer of `state` is used for that `open` and that `close` only. When the second is `READY`, the supplier starts at the line that the
read position is in, which it learns from the stream by messages that are not part of this
specification, and otherwise
at line 1; when the second answer is `READY` for a stream that is not open,
`supplier` raises `SYNTAX 41.1` and sends no `lineIn`. An entry is the answer
of a `lineIn` that does not raise NOTREADY. A `lineIn` that raises it ends the
supplier, which is then not available, and what that `lineIn` answers is not
an item. A `lineIn` that answers no value raises `SYNTAX 91.999`.

```rexx
f = 'spec-stream-suppliersends-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
do pre over 0, 1
  s = .spy~new(f)
  do pre
    x = s~linein
  end
  s~log = ''
  p = s~supplier
  say 'read' pre p~class~id p~index p~item p~available s~log
  s~log = ''
  p~next
  say '  next' p~index p~item s~log
  s~close
end
s = .spy~new('spec-stream-suppliersends-none-zq.tmp')
p = s~supplier
l = s~log
say p~available s~state l
s~close
call sysfiledelete f
exit
::class spy subclass stream
::attribute log
::method init
  self~log = ''
  forward class (super)
::method state
  self~log = self~log 'state'
  forward class (super)
::method linein
  self~log = self~log 'lineIn(' || arg(1) || ')'
  forward class (super)
```

```output
read 0 StreamSupplier 1 one 1  state state lineIn(1)
  next 2 two  lineIn(2)
read 1 StreamSupplier 2 two 1  state state lineIn(2)
  next 3 three  lineIn(3)
0 UNKNOWN  state state lineIn(1)
```

```rexx
f = 'spec-stream-supplierstate-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
do w over 'UNKNOWN READY', 'READY NOTREADY'
  s = .fake~new(f)
  x = s~linein
  s~answers = w
  p = s~supplier
  say w '->' p~index p~item
  s~close
end
s = .fake~new(f)
s~answers = 'READY READY'
signal on syntax name bad
p = s~supplier
bad: say condition('o')~code
s~close
call sysfiledelete f
exit
::class fake subclass stream
::attribute answers
::method init
  self~answers = ''
  forward class (super)
::method state
  if self~answers == '' then forward class (super)
  w = self~answers~word(1)
  self~answers = self~answers~subword(2)
  return w
```

```output
UNKNOWN READY -> 1 one
READY NOTREADY -> 1 one
41.1
```

```rexx
f = 'spec-stream-supplierlinein-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
do m over 'FAKE', 'RAISE', 'NOVAL'
  call walk m
end
call sysfiledelete f
exit
walk:
  s = .ov~new(f)
  s~mode = arg(1)
  signal on syntax name bad
  p = s~supplier
  out = ''
  do while p~available
    out = out p~index || '=' || p~item
    p~next
  end
  say arg(1) || ':' || out p~available
  s~close
  return
bad:
  say arg(1) '=>' condition('o')~code
  s~close
  return
::class ov subclass stream
::attribute mode
::method linein
  use arg n
  if n < 3 then forward class (super)
  if n > 4 then raise notready
  select
    when self~mode == 'FAKE' then return 'fake' || n
    when self~mode == 'RAISE' then raise notready
    otherwise return
  end
```

```output
FAKE: 1=one 2=two 3=fake3 4=fake4 0
RAISE: 1=one 2=two 0
NOVAL => 91.999
```

r[class.stream.supplier.transient]
For a transient stream, such as `STDIN`, the supplier does not number the
lines it asks for: every `lineIn` that the supplier sends, the first and each
later one, has no argument, whether or not the stream has been read from, as
by `lineIn`, `charIn` or `lines`, and the answers to `state` do not change
that. A stream that was not open is opened for reading first, as [the rule of
the sends](r:class.stream.supplier.sends) says, which is what tells the
supplier that it is transient. The index of the supplier counts from 1 at the
first line it reads, whatever the number of that line in the stream. The examples run with an empty standard input, so they show these
sends and the end of the supplier and not lines of data; a transient stream
that holds lines is not shown by an example.

```rexx
call try 'unread'
call try 'read'
exit
try:
  s = .spy~new('STDIN')
  if arg(1) == 'read' then x = s~lines
  signal on syntax name bad
  p = s~supplier
  say arg(1) p~available s~log
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class spy subclass stream
::attribute log
::method init
  self~log = ''
  forward class (super)
::method state
  self~log = self~log 'state'
  forward class (super)
::method linein
  self~log = self~log 'lineIn(' || arg(1) || ')'
  forward class (super)
```

```output
unread 0  state state lineIn()
read 0  state state lineIn()
```

r[class.stream.uninit]
`uninit` closes the stream when it is open, as `close` does, so that what was
written is in the file. The interpreter may send it to an instance that the
program can no longer reach, as [the rule of
`UNINIT`](r:env.invocation.uninit) says; whether and when it does is not
specified. A program may send it too, and it answers no value: its answer as a
term raises `SYNTAX 91.999`. It takes no argument: one raises `SYNTAX 88.922`.
It sends no message. After it, the instance raises `SYNTAX 48.1` from `open`
and from the methods that read, write, position or describe it: `lineIn`,
`lineOut`, `charIn`, `charOut`, `lines`, `chars`, `arrayIn`, `supplier`,
`flush`, `position`, `seek`, `state`, `description`, `qualify`, `query` and
`command`. `close` and `uninit` then close nothing and answer no value, and
`string` answers the name. What `init` does then is not specified.

```rexx
f = 'spec-stream-uninit-zq.tmp'
s = .stream~new(f)
x = s~lineout('kept')
call try 's~uninit(1)'
s~uninit
say .stream~new(f)~linein
t = .stream~new(f)
x = t~linein
signal on syntax name bad
say t~uninit
bad: say condition('o')~code
call sysfiledelete f
exit
try:
  signal on syntax name bad2
  interpret 'r =' arg(1)
  say arg(1) '=> no error'
  return
bad2: say arg(1) '=>' condition('o')~code
  return
```

```output
s~uninit(1) => 88.922
kept
91.999
```

```rexx
s = .stream~new('spec-stream-uninit2-zq.tmp')
s~uninit
do m over 'open', 'lineIn', 'lineOut', 'charIn', 'charOut', 'chars', 'lines', -
    'flush', 'state', 'description', 'qualify', 'arrayIn', 'supplier', 'close', -
    'uninit'
  call try m
end
call try 'position', 1
call try 'seek', 1
call try 'query', 'exists'
call try 'command', 'query exists'
say s~string
exit
try:
  signal on syntax name bad
  r = 'no value'
  if arg(1) == 'close' | arg(1) == 'uninit' then s~send(arg(1))
  else r = s~sendWith(arg(1), arg(1, 'a')~section(2))
  say arg(1) '=>' r
  return
bad: say arg(1) '=>' condition('o')~code
  return
```

```output
open => 48.1
lineIn => 48.1
lineOut => 48.1
charIn => 48.1
charOut => 48.1
chars => 48.1
lines => 48.1
flush => 48.1
state => 48.1
description => 48.1
qualify => 48.1
arrayIn => 48.1
supplier => 48.1
close => no value
uninit => no value
position => 48.1
seek => 48.1
query => 48.1
command => 48.1
spec-stream-uninit2-zq.tmp
```

## Deviations

r[class.stream.deviation.40]
The writes of `.STDOUT` and `.OUTPUT` go to the stream that SAY writes to. When that is a
pipe or a file, it is buffered and handed over at the points that Deviation 40
names, unless [`rexx -u`](r:env.invocation.unbuffered) or `REXX_UNBUFFERED`
makes it unbuffered, and a write error is reported by the writes after the
hand-over that met it. ooRexx writes each string at once. A stream that a program
makes with `.stream~new('STDOUT')` is not buffered, as [its
rule](r:class.stream.standard.unbuffered) says.

r[class.stream.deviation.55]
A stream opened `WRITE` reads nothing, as [the
function](r:bif.stream.deviation.55) says, and so every method that reads
fails on it: `lineIn` and `charIn` answer the null string and the state is
`ERROR`, `lines` and `chars` answer 0, a supplier of the stream is not
available, and `arrayIn` answers an empty array. ooRexx opens such a stream
for reading and writing, so that these methods read the file.

```rexx
f = 'spec-stream-dev55-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
s = .stream~new(f)
say s~open('write') s~state
say '[' || s~linein || ']' s~state s~description~left(6)
say s~lines s~chars s~supplier~available s~arrayin~items
say '[' || s~charin || ']' s~state
s~close
call sysfiledelete f
```

```output
READY: READY
[] ERROR ERROR:
0 0 0 0
[] ERROR
```

r[class.stream.deviation.58]
`lines('C')` answers the number of lines that remain after the read position,
also after a read of characters that ends inside a line, which still counts,
as [the function](r:bif.lines.deviation.58) does. So does `lines` with no
argument, whose option is [`C`](r:class.stream.lines). The count that ooRexx
answers, for the option `C` and for no option, can be wrong after a character
read or a line positioning: in the example it answers 1 where this answers 2
on the second `say` line, and 1 for both where this answers 3 on the last.

```rexx
f = 'spec-stream-dev58-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
s = .stream~new(f)
say s~lines s~lines('C')
x = s~charin(, 5)
say s~lines s~lines('C') s~lines('N')
x = s~linein
say s~lines s~lines('C')
x = s~charin(1, 0)
say s~lines s~lines('C')
s~close
call sysfiledelete f
```

```output
3 3
2 2 1
1 1
3 3
```

r[class.stream.deviation.59]
`seek` and `position` of a position below 1, or of the write position of a
stream that is open for reading only, answer 0, raise NOTREADY, leave the
state `NOTREADY` and move nothing, as [the
function](r:bif.stream.deviation.59) does. ooRexx answers a position that it
did not check, with the state `READY`.

```rexx
f = 'spec-stream-dev59-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
call on notready name trap
s = .stream~new(f)
say s~open('read') s~state
say s~seek('0 read') s~state
say s~open('read') s~state
say s~position('=1 write') s~state
s~close
call sysfiledelete f
exit
trap: say 'NOTREADY raised'
return
```

```output
READY: READY
0 NOTREADY
NOTREADY raised
READY: READY
0 NOTREADY
NOTREADY raised
```

r[class.stream.deviation.109]
An instance of a subclass of `String` that is given as a name, a string to
write, an option, an offset, a start, a count or any other string argument of
a `Stream` is read by its own characters, and `request`, `makeString` and
`string` are not sent to it ([Deviation 109](r:class.string.deviation.109)).
ooRexx sends such an instance `request` with `STRING`, so an override can
change what is read. The example prints what the own characters of the
instances give, and the number of messages that were sent to them, which is 0.
Each line is trapped, so that every line runs also where an override changes
what is read.
Such an instance that an option, a `query` request or a `command` answers to
`request` with `STRING`, or to `string` when it has no `makeString`, is read by
its own characters too, and no message is sent to it ([the conversion
rule](r:conv.string.object)). In the last example each of those answers is an
instance that logs every message it is sent, and none is logged.

```rexx
f = 'spec-stream-dev109-zq.tmp'
other = 'spec-stream-dev109-other-zq.tmp'
.environment~sent = 0
s = .stream~new(.digits~new(f))
call try 's~string'
call try 's~lineout(.digits~new("abc"))'
call try 's~charout(.digits~new("def"))'
call try 's~say(.digits~new("ghi"))'
call try 's~arrayout(.array~of(.digits~new("jkl")))'
call try 's~close'
say translate(charin(f, 1, 100), '~', '0a'x)
call try 's~open(.digits~new("read"))'
call try 's~seek(.digits~new("2"))'
call try 's~position(.digits~new("=3 read"))'
call try 's~lines(.digits~new("c"))'
call try 's~charin(.digits~new("2"), .digits~new("1"))'
call try 's~linein(.digits~new("1"), .digits~new("1"))'
call try 's~query(.digits~new("size"))'
call try 's~command(.digits~new("query size"))'
call try 's~close'
say 'sent' .environment~sent
call sysfiledelete f
call sysfiledelete other
exit
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || ']'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class digits subclass string
::method makestring
  .environment~sent = .environment~sent + 1
  return 'spec-stream-dev109-other-zq.tmp'
::method request
  .environment~sent = .environment~sent + 1
  return 'spec-stream-dev109-other-zq.tmp'
::method string
  .environment~sent = .environment~sent + 1
  return 'spec-stream-dev109-other-zq.tmp'
```

```output
s~string => [spec-stream-dev109-zq.tmp]
s~lineout(.digits~new("abc")) => [0]
s~charout(.digits~new("def")) => [0]
s~say(.digits~new("ghi")) => [0]
s~arrayout(.array~of(.digits~new("jkl"))) => [0]
s~close => [READY:]
abc~defghi~jkl~
s~open(.digits~new("read")) => [READY:]
s~seek(.digits~new("2")) => [2]
s~position(.digits~new("=3 read")) => [3]
s~lines(.digits~new("c")) => [3]
s~charin(.digits~new("2"), .digits~new("1")) => [b]
s~linein(.digits~new("1"), .digits~new("1")) => [abc]
s~query(.digits~new("size")) => [15]
s~command(.digits~new("query size")) => [15]
s~close => [READY:]
sent 0
```

```rexx
f = 'spec-stream-dev109-answer-zq.tmp'
s = .stream~new(f)
s~open('write replace')
call try "s~arrayOut(.array~of('a', 'b'), .wrapper~new('lines'))"
s~close
s~open('read')
call try "s~arrayIn(.wrapper~new('lines'))~items"
call try "s~makeArray(.wrapper~new('lines'))~items"
call try "s~query(.wrapper~new('size'))"
call try "s~query(.stringonly~new('exists'))~length > 0"
call try "s~command(.wrapper~new('query size'))"
s~close
call sysfiledelete f
exit
try:
  .local~log = ''
  interpret 'r =' arg(1)
  say arg(1) '=> [' || r || '] |'.log
  return
::class wrapper
::method init
  expose text
  use arg text
::method request
  expose text
  return .logged~new(text)
::class stringonly
::method init
  expose text
  use arg text
::method string
  expose text
  return .logged~new(text)
::class logged subclass string
::method '=='
  .local~log = .log '=='
  forward class (super)
::method '\=='
  .local~log = .log '\=='
  forward class (super)
::method upper
  .local~log = .log 'upper'
  forward class (super)
::method countStr
  .local~log = .log 'countStr'
  forward class (super)
::method left
  .local~log = .log 'left'
  forward class (super)
::method substr
  .local~log = .log 'substr'
  forward class (super)
::method pos
  .local~log = .log 'pos'
  forward class (super)
::method translate
  .local~log = .log 'translate'
  forward class (super)
::method verify
  .local~log = .log 'verify'
  forward class (super)
::method makeString
  .local~log = .log 'makeString'
  forward class (super)
::method request
  .local~log = .log 'request'
  forward class (super)
::method string
  .local~log = .log 'string'
  forward class (super)
```

```output
s~arrayOut(.array~of('a', 'b'), .wrapper~new('lines')) => [0] |
s~arrayIn(.wrapper~new('lines'))~items => [2] |
s~makeArray(.wrapper~new('lines'))~items => [0] |
s~query(.wrapper~new('size')) => [4] |
s~query(.stringonly~new('exists'))~length > 0 => [1] |
s~command(.wrapper~new('query size')) => [4] |
```

r[class.stream.deviation.135]
A class that a program declares as a subclass of `Stream`, whose `init` does
not send `init` to its superclass, by `self~init:super` or `FORWARD`, makes a
stream that is not set up, and every instance method of the class other than
`init` that it is sent raises `SYNTAX 98.901`, `state`, `description`,
`qualify`, `string`, `query`, `lineIn`, `lines`, `close` and the others among
them. ooRexx raises `SYNTAX 48.1` from `state`, `description`, `qualify`,
`query`, `lineIn`, `lines`, `lineOut`, `arrayIn` and `supplier`, answers the
internal name `STREAM_NAME` from `string`, and answers no value from `close`;
the example is not run against it. Each line of the example is trapped, so that
every line runs.

```rexx
o = .lazy~new('spec-stream-dev135-zq.tmp')
call try "o~state"
call try "o~description"
call try "o~string"
call try "o~qualify"
call try "o~query('size')"
call try "o~linein"
call try "o~lines"
call try "o~lineout('x')"
call try "o~arrayin"
call try "o~supplier"
call try "o~close"
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class lazy subclass stream
::method init
  nop
```

```output
o~state => 98.901
o~description => 98.901
o~string => 98.901
o~qualify => 98.901
o~query('size') => 98.901
o~linein => 98.901
o~lines => 98.901
o~lineout('x') => 98.901
o~arrayin => 98.901
o~supplier => 98.901
o~close => 98.901
```

r[class.stream.deviation.139]
A stream answers `query('size')`, `chars` and `lines` for the file as it is
when it is asked, so they include data that another stream on the same file
has written and flushed since this stream was first read or asked. ooRexx
keeps the size that the stream found when it first read or was first asked, so
that its `query('size')` is out of date from then on, its `chars` is counted
from that size, and its `lines` can miss the lines written since; the example
is not run against it.

```rexx
f = 'spec-stream-dev139-zq.tmp'
call lineout f, 'one'
call lineout f
a = .stream~new(f)
b = .stream~new(f)
say b~linein
say b~query('size') b~chars b~lines('C')
x = a~lineout('two')
a~flush
say b~query('size') b~chars b~lines('C')
x = a~lineout('three')
a~flush
say b~query('size') b~chars b~lines('C')
a~close
b~close
call sysfiledelete f
```

```output
one
4 0 0
8 4 1
14 10 2
```

```rexx
f = 'spec-stream-dev139-lines-zq.tmp'
call lineout f, 'one'
call lineout f
a = .stream~new(f)
b = .stream~new(f)
say b~lines
x = a~lineout('two')
a~flush
say b~lines('C') b~chars
x = a~lineout('three')
a~flush
say b~lines('C') b~chars
say b~linein
say b~lines('C') b~chars
a~close
b~close
call sysfiledelete f
```

```output
1
2 8
3 14
one
2 10
```

r[class.stream.deviation.140]
A supplier starts at the read position of the stream: its first item is what a
plain `lineIn` would answer there, which is the rest of the line when the
stream was read part of the way into it, and its index is the number of the
line that the read position is in. The items after it are the lines that
follow. ooRexx answers the whole of the line when the read position is inside
the first line, as the example shows, and answers as this rule says from the
second line on, though it gets that answer by sending `lineIn` with the number
of the line, where [the rule of the sends](r:class.stream.supplier.sends)
sends `lineIn` with no argument, as the second example shows; the examples
are not run against it.

```rexx
f = 'spec-stream-dev140-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
s = .stream~new(f)
x = s~charin(, 2)
p = s~supplier
say p~index p~item '[' || s~linein || ']'
p~next
say p~index p~item
s~close
call sysfiledelete f
```

```output
1 e [two]
2 two
```

```rexx
f = 'spec-stream-dev140-sends-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f, 'three'
call lineout f
s = .spy~new(f)
x = s~charin(, 5)
s~log = ''
p = s~supplier
say p~index p~item s~log
s~log = ''
p~next
say p~index p~item s~log
s~close
call sysfiledelete f
exit
::class spy subclass stream
::attribute log
::method init
  self~log = ''
  forward class (super)
::method state
  self~log = self~log 'state'
  forward class (super)
::method linein
  if arg(1, 'e') then self~log = self~log 'lineIn(' || arg(1) || ')'
  else self~log = self~log 'lineIn()'
  forward class (super)
```

```output
2 wo  state state lineIn()
3 three  lineIn(3)
```

r[class.stream.deviation.142]
A copy of a `Stream`, made by `copy`, is a new stream of the class of the
original with the name of the original, and it is not open: its `state` is
`UNKNOWN` until it is opened or used, and it is not the original. Its other
object variables are copied as [`copy`](r:class.object.copy) copies them, and
it is not sent `init`; only what makes it a stream is that of a new stream. It
has a read position of its own, so that reading from it begins at the start of
the file, and the original keeps its state and its position. ooRexx's copy
shares the original's internal state, and the process ends abnormally when it
ends; the example is not run against it.

```rexx
f = 'spec-stream-copy-zq.tmp'
call lineout f, 'one'
call lineout f, 'two'
call lineout f
s = .stream~new(f)
say s~linein s~state
c = s~copy
say (c~class == s~class) (c == s) (c~string == s~string)
say s~state c~state
say c~linein c~state
say s~linein
say s~close c~close
say c~state s~state
call sysfiledelete f
```

```output
one READY
1 0 1
READY UNKNOWN
one READY
two
READY: READY:
UNKNOWN UNKNOWN
```

r[class.stream.deviation.206]
The methods of `Stream` that use the object's state are `arrayOut`, `charIn`,
`charOut`, `chars`, `close`, `description`, `flush`, `init`, `lineIn`,
`lineOut`, `lines`, `open`, `position`, `qualify`, `seek`, `state`, `string` and
`uninit`. Each raises `SYNTAX 98.907` where it is given to an object that is not
a `Stream`, as [the Object rule](r:class.object.deviation.206) says. `arrayIn`,
`command`, `makeArray`, `query`, `say` and `supplier` use none of the state and
run wherever they are given; what they send to the receiver decides what they
do. ooRexx runs the borrowed methods with the variables of the scope they run
in: given to a plain object, most of them raise `SYNTAX 48.1`, `string` answers
`STREAM_NAME` and `close` answers nothing.

```rexx
call try .stream~method('QUALIFY')
call try .stream~method('STRING')
call try .stream~method('CLOSE')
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
```

r[class.stream.chars.deviation.320]
A stream that holds characters which its device refuses reads nothing, as [the
rule of a failed write](r:bif.stream.write.failed.read) says, also where
`chars` has found that a character is there to read (Deviation 320). ooRexx
answers that one character to the next `charIn`, and only then fails. `arrayIn`
of characters [sends `chars` first](r:class.stream.arrayin.sends), so its array
is empty here and has one item on ooRexx.

```rexx
s = .stream~new('/dev/full')
s~open('both')
s~charOut('abc')
say s~chars s~state
say length(s~charIn) s~state
s = .stream~new('/dev/full')
s~open('both')
s~charOut('abc')
say s~arrayIn('C')~items s~state
```

```output
1 READY
0 ERROR
0 ERROR
```
