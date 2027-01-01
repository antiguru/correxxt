---
element: "Native routines and methods"
kind: concept
deviations: [95, 173, 297, 324, 327, 329, 330]
---

# Native routines and methods

A routine or method of a library with a package entry declares the types of
its arguments and of its result. The interpreter converts each argument to its
type before the code runs, and converts the result back to a Rexx object after
it. While it runs, the code can see the caller's variables and settings, raise
conditions, and send messages. The examples use [the fixture library
`specfixture`](index.md#the-fixture-libraries).

## Arguments

r[native.calls.conversion]
The arguments are converted in order, before the routine runs, and the first
that does not convert raises the error of its type; the routine does not run.
A 32-bit integer is a whole number from `-2147483648` to `2147483647`, written
in any way Rexx accepts a number, with blanks around it, a decimal point or an
exponent, and anything else raises `SYNTAX 88.907`. Its number is rounded to 20
significant digits first, and keeps its sign, so `-0.` followed by twenty-one
nines is `-1`. The argument is the string
the caller passed, so an expression whose result NUMERIC DIGITS rounds is
compared as rounded. A positive whole number that is not above 0 raises
`88.905`, and a nonnegative whole number below 0 raises `88.904`. A binary
floating-point number is read from all the digits of a Rexx number, or is
`nan`, `+infinity` or `-infinity`, and anything else raises `88.921`. A
logical value is `0` or `1`, and anything else raises `34.901`. A string is
the [string value](r:conv.string.object) of the argument, and `.nil` raises
`88.909`. An Array is the argument when it is one, and otherwise the Array that
its `makeArray` method answers, so a string is an Array of its lines.

```rexx
call t "fxadd(2147483647, 0) fxadd(' 7 ', 0) fxadd(1.0, 2E0)"
call t "fxadd('a', 1)"
call t "fxadd(2147483648, 0)"
call t "fxadd(-2147483648, 0)"
call t "fxadd(1, 1.5)"
call t "fxpositive(5) fxpositive(0)"
call t "fxnonnegative(0) fxnonnegative(-1)"
call t "fxadd('-0.' || copies(9, 21), 0) fxadd('0.' || copies(9, 21), 0)"
call t "fxnonnegative('-0.' || copies(9, 21))"
call t "fxdouble(2.5) fxdouble('x')"
call t "fxlogical(1) fxlogical(0) fxlogical('true')"
call t "fxstring(12) fxstring(.nil)"
call t "fxitems(.array~of(1, , 3)) fxitems('a' || '0a'x || 'b')"
exit
t: parse arg expr
  signal on syntax name e
  interpret 'v =' expr
  say expr '=>' v
  return
e: say expr '=>' condition('o')~code
  return
::requires 'specfixture' LIBRARY
```

```output
fxadd(2147483647, 0) fxadd(' 7 ', 0) fxadd(1.0, 2E0) => 2147483647 7 3
fxadd('a', 1) => 88.907
fxadd(2147483648, 0) => 88.907
fxadd(-2147483648, 0) => 88.907
fxadd(1, 1.5) => 88.907
fxpositive(5) fxpositive(0) => 88.905
fxnonnegative(0) fxnonnegative(-1) => 88.904
fxadd('-0.' || copies(9, 21), 0) fxadd('0.' || copies(9, 21), 0) => -1 1
fxnonnegative('-0.' || copies(9, 21)) => 88.904
fxdouble(2.5) fxdouble('x') => 88.921
fxlogical(1) fxlogical(0) fxlogical('true') => 34.901
fxstring(12) fxstring(.nil) => 88.909
fxitems(.array~of(1, , 3)) fxitems('a' || '0a'x || 'b') => 2 2
```

r[native.calls.conversion.raised]
A condition that an argument's conversion raises and does not trap, such as
one that the argument's `makestring` method raises, is raised in the caller in
place of the call, which does not run, for a method as for a routine. A thrown
condition keeps its entries, its description and additional information among
them.

```rexx
do
  say fxstring(.n5zqs~new)
catch c = user x
  say 'routine' c~description~class '/' c~additional~class
end
do
  say .n6zqs~new~raise(.n5zqs~new)
catch c = user x
  say 'method' c~description~class '/' c~additional~class
end
::requires 'specfixture' LIBRARY
::class n5zqs
::method makestring
  throw user x description (.array~of(1)) additional (.array~of('more'))
::class n6zqs
::method raise external 'LIBRARY specfixture FxMethodRaise'
```

```output
routine The String class / The Array class
method The String class / The Array class
```

r[native.calls.conversion.pointer-string]
A pointer string is read as the host C library's `sscanf` reads the
argument's string value, up to its first NUL character, with the format
`0x%p`: the `0x` that a pointer string converted back to Rexx begins with,
then the host's spelling of a pointer. A string from which it reads no pointer
raises `88.919`. Which other spellings read, and as what, is the host's:
glibc, for one, also reads the `(nil)` it writes for a null pointer, a sign
and a second `0x`, and its versions differ on a `0x` that no hex digit
follows.

r[native.calls.count]
A required argument that is omitted raises `SYNTAX 88.901`, and more arguments
than the routine declares raise `88.922`. An optional argument that is omitted
is seen as omitted by the routine, and one that is given is converted as a
required one is.

```rexx
call t "fxadd(1)"
call t "fxadd(, 1)"
call t "fxadd(1, 2, 3)"
call t "fxoptional() fxoptional(,) fxoptional(3)"
call t "fxoptional('x')"
exit
t: parse arg expr
  signal on syntax name e
  interpret 'v =' expr
  say expr '=>' v
  return
e: say expr '=>' condition('o')~code
  return
::requires 'specfixture' LIBRARY
```

```output
fxadd(1) => 88.901
fxadd(, 1) => 88.901
fxadd(1, 2, 3) => 88.922
fxoptional() fxoptional(,) fxoptional(3) => omitted omitted 3
fxoptional('x') => 88.907
```

r[native.calls.arglist]
A routine may take its arguments as one Array, as `ARG(1, 'A')` would give
them: its size counts the places up to the last argument given, and its items
the arguments given.

```rexx
say fxargs(1, , 3) '/' fxargs() '/' fxargs(, ) '/' fxargs(1, )
::requires 'specfixture' LIBRARY
```

```output
3 2 / 0 0 / 0 0 / 1 1
```

r[native.calls.name]
A routine may ask for the name it was called by, which is the name as the call
wrote it: in capitals for a symbol, and as spelled for a quoted name.

```rexx
say fxname() FxName() 'fXnAmE'()
::requires 'specfixture' LIBRARY
```

```output
FXNAME FXNAME fXnAmE
```

r[native.calls.isstring]
`IsString` answers whether an object is an instance of String: true for any
such instance, a number that an operator made included, and false for any
other object, an instance of a subclass of String among them. A true answer
means the string accessors, such as `StringLength` and `StringData`, can read
the object as it is.

```rexx
say fxIsString('abc') fxIsString(1.1) fxIsString(.string~new('x')),
  fxIsString(.sub~new('y')) fxIsString(.array~new) fxIsString(.nil)
::class sub subclass string
::requires 'specfixture' LIBRARY
```

```output
1 1 1 0 0 0
```

r[native.calls.deviation.173]
`IsString` answers true for every instance of String, so equal strings get
the same answer however they were made (Deviation 173).
ooRexx answers false for a number that an operator made and for some numbers
written as literals, whose internal form is a number object rather than a
string: `12`, `'12'` and `10000000000` among them, but not `3.5` or `'0'`.
The same holds for the description that `DecodeConditionInfo` reports from a
condition directory whose `DESCRIPTION` entry holds such a number: ooRexx
reports none for `2 + 3` or `12`. A `RAISE` or `THROW` converts its
description to a string first, so only a directory built by a program has
such an entry.

```rexx
say fxIsString(80 + 1) fxIsString(1 + .1) fxIsString(1 / 3) fxIsString(-1.1),
  fxIsString(12) fxIsString('12') fxIsString(3.5) (1 / 3)~class~id
::requires 'specfixture' LIBRARY
```

```output
1 1 1 1 1 1 1 String
```

## Results

r[native.calls.result]
An object result is the object itself. A routine that answers no result makes
a function call raise `SYNTAX 44.1`, and makes a CALL drop the variable
`RESULT`. A 32-bit integer, a whole number or a logical value is written as a
Rexx whole number. A binary floating-point number is rounded to 9 significant
digits and written as Rexx arithmetic writes a result under NUMERIC DIGITS 9
and NUMERIC FORM SCIENTIFIC, whatever the caller's settings are; a value that
is not a number is `nan`, `+infinity` or `-infinity`.

```rexx
a = .array~new
say (fxecho(a) == a) fxlogical(1) fxadd(-3, 1)
result = 'set'
call fxnothing
say symbol('RESULT')
signal on syntax name e
say fxnothing()
e: say condition('o')~code
numeric digits 20
numeric form engineering
say fxdouble(1/3) fxdouble(0.0000001) fxdouble(1E-20) fxdouble(1E9)
say fxdouble(12345678901) fxdouble(1E300 * 1E300) fxdouble('nan')
::requires 'specfixture' LIBRARY
```

```output
1 1 -2
LIT
44.1
0.333333333 0.0000001 1E-20 1.00000000E+9
1.23456789E+10 +infinity nan
```

## Conditions

r[native.calls.raise]
A routine or method may raise a `SYNTAX` error with a number and its
substitutions. The code goes on running after it has raised the error, and the
error is raised in the caller when the call returns, with the substitutions
that `RAISE SYNTAX` with that number and those substitutions would give in
`ADDITIONAL`; the
result of the call is not delivered. The fixture's routine raises `40.900` and
then sets a variable of the caller, which shows that it ran on; its method
raises `93.900`. An error that nothing traps ends the program as any `SYNTAX`
error does, and the traceback names the routine. A number that no error has
raises `SYNTAX 98.941`, as [RAISE SYNTAX](r:instr.raise.number) with it would,
naming the number as the major number, a point and the subcode.

```rexx
after = 'unset'
signal on syntax name s
say fxraise('boom')
s: say condition('o')~code '['condition('o')~additional[1]']' after symbol('RESULT')
o = .n2zqk~new
signal on syntax name m
say o~bad('bad thing')
m: say condition('o')~code '['condition('o')~additional[1]']'
::requires 'specfixture' LIBRARY
::class n2zqk
::method bad external "LIBRARY specfixture FxMethodRaise"
```

```output
40.900 [boom] ran on LIT
93.900 [bad thing]
```

```rexx
say fxraise('final')
::requires 'specfixture' LIBRARY
```

```output rc=216
```

```rexx
do number over .array~of(40999, 93009, 2001, 41001, 101027)
  say number '=>' raised(number)
end
exit
raised: procedure
  signal on syntax
  call fxraisenumber arg(1)
  return 'nothing'
syntax: o = condition('o')
  if o~code == 98.941 then return o~code o~additional[1]
  return o~code
::requires 'specfixture' LIBRARY
```

```output
40999 => 98.941 40.999
93009 => 98.941 93.9
2001 => 98.941 2.1
41001 => 41.1
101027 => 98.941 101.27
```

r[native.calls.raise.omitted]
A substitution that the code leaves out has an empty place in `ADDITIONAL`, as an item
that the array of `RAISE SYNTAX` leaves out has, and is a null string in the error's
message.

```rexx
do k = 1 to 4
  call one k
end
exit
one:
  signal on syntax
  select case arg(1)
    when 1 then call fxraisetwo 'a', 'b'
    when 2 then call fxraisetwo 'a'
    when 3 then call fxraisetwo , 'b'
    when 4 then call fxraisetwo
  end
syntax:
  told = condition('o')~additional
  say condition('o')~code told~size told~hasIndex(1) told~hasIndex(2)
  return
::requires 'specfixture' LIBRARY
```

```output
88.907 2 1 1
88.907 2 1 0
88.907 2 0 1
88.907 2 0 0
```

r[native.calls.raise.omitted.deviation.329]
The `items` of that array counts the substitutions that are there. ooRexx counts the
empty places too.

```rexx
signal on syntax
call fxraisetwo 'a'
syntax:
  told = condition('o')~additional
  say told~items told~allItems~items
::requires 'specfixture' LIBRARY
```

```output
1 1
```

r[native.calls.condition]
A routine may raise a condition by name, with a description and an extra
object. The routine's result is delivered and the clause that called it goes
on; the condition is then raised as one that the clause raised, so a `CALL
ON` handler runs after the clause, and `CONDITION` answers the name, the
description and, for `'A'`, the extra object.

```rexx
call on user n2zqfoo name h
say fxcondition('USER N2ZQFOO', 'desc', 'extra')
say 'after'
exit
h: say 'handler' condition('c') condition('d') condition('a') condition('i')
  return
::requires 'specfixture' LIBRARY
```

```output
returned
handler USER N2ZQFOO desc extra CALL
after
```

r[native.calls.condition.syntax]
A `SYNTAX` condition cannot be raised by name, since the name gives it no error
number: the routine raises `SYNTAX 93.984` instead, whatever the case of the
name, and that error is raised in the caller when the call returns, as [the
raise rule](r:native.calls.raise) says, with no substitutions. A routine raises
a `SYNTAX` error by its number, or from a condition object as [the next
rule](r:native.calls.condition-object) says.

```rexx
do name over .array~of('SYNTAX', 'syntax')
  do
    say fxcondition(name, 'desc', 'extra')
  catch c = syntax
    say name c~code c~additional~items
  end
end
::requires 'specfixture' LIBRARY
```

```output
SYNTAX 93.984 0
syntax 93.984 0
```

r[native.calls.condition.frames]
The condition object that a `CALL ON` or `SIGNAL ON` trap gets for such a
condition is made while the routine's call is still under way: its
`STACKFRAMES` start with the routine's own frame, of type `ROUTINE` and named
as the routine was called, followed by the frames of the clauses that called
it, and its `TRACEBACK` has a line for each of those frames.

```rexx
call on user n2zqfoo name h
x = fxcondition('USER N2ZQFOO', 'desc', 'extra')
call r
exit
h: o = condition('o')
  say o~stackframes~items o~traceback~items
  do f over o~stackframes
    if f~type == 'ROUTINE' then say f~type f~name
    else say f~type f~line
  end
  return
r: call on user n2zqfoo name h
  y = fxcondition('USER N2ZQFOO', 'd2', 'e2')
  return
::requires 'specfixture' LIBRARY
```

```output
2 2
ROUTINE FXCONDITION
PROGRAM 2
3 3
ROUTINE FXCONDITION
INTERNALCALL 13
PROGRAM 3
```

r[native.calls.condition.native-caller]
Where native code calls the routine through the interface, with `CallRoutine`,
no trap of the Rexx code that called that native code takes such a condition.
The native code that made the call holds a `HALT` or a `NOMETHOD` as the error
that an untrapped one is, a `SYNTAX` of error 4 or 97. Any other condition is
dropped, and the call answers the result that the condition was raised with,
or else the routine's own. A host that calls a native routine with no Rexx
code running is such native code. When the host instead calls a Rexx routine
or program through `CallRoutine` or `CallProgram`, an untrapped `RAISE`
offered to the host is held on its native context, whether the context
created the instance or attached to it. `HALT` and `NOMETHOD` are held as
the `SYNTAX` errors they become (4.1 and an error in 97), and `SYNTAX`
keeps its own error code. `USER`, `ERROR`, `FAILURE`, `NOTREADY`,
`NOVALUE`, `LOSTDIGITS` and `NOSTRING` are held by name, and the call
answers the result of the raise. `CheckCondition` answers 1 and
`GetConditionInfo` the condition object. The host can clear the condition
with `ClearCondition`. The tests that witness this rule and the next do so
outside this page.

r[native.calls.condition.deviation.297]
A host that raises a condition by name itself, with no Rexx code and no native
routine running, holds the condition until it clears it (Deviation
297), as a routine
holds one that it raises: `CheckCondition` answers 1, and `GetConditionInfo` a
condition object with its name and description. ooRexx drops such a condition
unless it is a `SYNTAX`, a `HALT` included, and `CheckCondition` answers 0.

r[native.calls.condition-object]
A routine may also raise a condition from a condition object, a Directory
whose `CONDITION` entry names it and whose other entries, such as
`DESCRIPTION`, are those of the condition object the condition gets. It is
raised as [the rule above](r:native.calls.condition) says. A `SYNTAX`
condition is raised by its `CODE`, and a `CODE` of the form of [the number of
RAISE SYNTAX](r:instr.raise.number) that no error has raises `SYNTAX 98.941`,
as RAISE SYNTAX does, with the same `ADDITIONAL` item. The `RC` entry of any
other condition is kept as the object it is: the condition object's `RC` is
that object, and so is the `RC` variable a CALL ON or SIGNAL ON trap sets.
`GetConditionInfo`, called by the routine while it holds the condition, gives
the same object. A condition that no trap takes leaves its object to no other
condition.

```rexx
call on user n2zqobj name h
d = .directory~new
d~condition = 'USER N2ZQOBJ'
d~description = 'desc'
say fxconditionobject(d)
do code over .array~of('41.1', '93.9', '40.999', '2.1')
  d = .directory~new
  d~condition = 'SYNTAX'
  d~code = code
  say code '=>' raised(d)
end
exit
h: say 'handler' condition('c') condition('d')
  return
raised: procedure
  signal on syntax
  call fxconditionobject arg(1)
  return 'nothing'
syntax: o = condition('o')
  if o~code == 98.941 then return o~code o~additional[1]
  return o~code
::requires 'specfixture' LIBRARY
```

```output
returned
handler USER N2ZQOBJ desc
41.1 => 41.1
93.9 => 98.941 93.9
40.999 => 98.941 40.999
2.1 => 98.941 2.1
```

```rexx
call on error name h
d = .directory~new
d~condition = 'ERROR'
d~rc = .array~of(1, 2)
call fxconditionobject d
say 'after' rc~class~id
signal on failure name s
d~condition = 'FAILURE'
call fxconditionobject d
exit
h: say 'handler' condition('o')~rc~class~id rc~class~id
  return
s: say 'signal' condition('o')~rc~class~id rc~class~id
::requires 'specfixture' LIBRARY
```

```output
handler Array Array
after Array
signal Array Array
```

```rexx
seen = 'unset'
d = .directory~new
d~condition = 'ERROR'
d~rc = .array~of(1, 2)
say fxconditionrc(d, 'raise') seen~class~id
do
  call fxconditionrc d, 'throw'
catch c = error
  say 'caught' c~rc~class~id seen~class~id
end
say fxconditionobject(d)
signal on syntax name s
x = 1 / 0
exit
s: say condition('o')~code condition('o')~rc~class~id
::requires 'specfixture' LIBRARY
```

```output
returned Array
caught Array Array
returned
42.3 String
```

r[native.calls.condition-object.checks]
A condition object that describes no condition raises an error in place of a
condition, `SYNTAX 93.983`, raised in the caller when the call returns. The
first item of its `ADDITIONAL` is the name of the entry at fault: `CONDITION`
when the Directory has no `CONDITION` entry or one that is not a string; for a
`SYNTAX` condition, `CODE` when the `CODE` entry is missing, is not a string or
is not of the form of [the number of RAISE SYNTAX](r:instr.raise.number), and
`ADDITIONAL` when the `ADDITIONAL` entry is present and not an `Array`. The
`CODE` is checked before the `ADDITIONAL`. The other items of the `ADDITIONAL`
are not specified.

```rexx
d = .directory~new
call try d
d~condition = .array~new
call try d
d = .directory~new
d~condition = 'SYNTAX'
call try d
d~code = 'abc'
call try d
d~code = .array~of('40.1')
call try d
d~code = '40.1'
d~additional = 'x'
call try d
d~code = 'abc'
call try d
exit
try: procedure
  do
    call fxconditionobject arg(1)
  catch c = syntax
    say c~code c~additional[1]
  end
  return
::requires 'specfixture' LIBRARY
```

```output
93.983 CONDITION
93.983 CONDITION
93.983 CODE
93.983 CODE
93.983 CODE
93.983 ADDITIONAL
93.983 CODE
```

r[native.calls.condition-object.entries]
The condition object of a condition raised from a condition object also keeps
every other entry of that Directory, under the index it has there:
`DESCRIPTION`, `ADDITIONAL`, `RESULT`, `EXTRA`, an entry whose index is in
lowercase, and, for a condition other than `SYNTAX`, `CODE`, `RC`, `ERRORTEXT`
and `MESSAGE`. The condition sets its other entries itself: `CONDITION`,
`INSTRUCTION`, `PROPAGATED`, `THROWN` ([the thrown
rule](r:cond.information.object.thrown)), `POSITION`, `TRACEBACK`,
`STACKFRAMES`, `PACKAGE` and `PROGRAM`, these last five except where [the
frames rule](r:native.calls.condition-object.frames) keeps them, and, for
`SYNTAX`, `RC`, `ERRORTEXT` and `MESSAGE`. This holds whether a CALL ON or
SIGNAL ON trap or a CATCH clause takes the condition, a CATCH clause also when
a CALL ON trap for the condition is on as well, and for the object
`GetConditionInfo` gives, also to a routine whose message raised a `SYNTAX`
condition. A routine that clears such a condition leaves none of its entries
to a later condition. The condition object is a copy, not the Directory that
the condition was raised from.

```rexx
d = .directory~new
d~condition = 'SYNTAX'
d~code = '40.1'
d~extra = 'x'
d['lower'] = 'lo'
d~errortext = 'mine'
d~position = 0
d~result = 'res'
signal on syntax
call fxconditionobject d
exit
syntax: o = condition('o')
say o~extra o['lower'] o~errortext~word(1) (o~position > 0) o~result (o == d)
d = .directory~new
d~condition = 'USER U'
d~code = 'cd'
d~result = 'res'
d~propagated = 'pr'
do
  call fxthrowobject d
catch c = user u
  say c~code c~result c~propagated
end
say fxconditionrc(d, 'raise', 'CODE') seen
call on user u name h
call fxconditionobject d
signal on user u name s
call fxconditionobject d
exit
h: say 'handler' condition('o')~code condition('o')~instruction
  return
s: say 'signal' condition('o')~code condition('o')~instruction
::requires 'specfixture' LIBRARY
```

```output
x lo Incorrect 1 res 0
cd res 1
res cd
handler cd CALL
signal cd SIGNAL
```


```rexx
t = .t~new
say fxsendentry(t, 'syn', 'EXTRA') fxsendentry(t, 'syn', 'lower') fxsendentry(t, 'syn', 'RESULT')
say fxdiscard(t, 'syn')
signal on syntax
x = 1 + 'a'
exit
syntax: o = condition('o'); say o~code o~extra o['lower'] o~result
::requires 'specfixture' LIBRARY
::class t
::method syn
  d = .directory~new
  d~condition = 'SYNTAX'
  d~code = '40.1'
  d~extra = 'kept'
  d['lower'] = 'lo'
  d~result = 'res'
  call fxconditionobject d
```

```output
kept lo res
cleared
41.1 The NIL object The NIL object The NIL object
```

```rexx
d = .directory~new; d~condition = 'USER U'; d~extra = 'x'; d~rc = .array~of(7)
call on user u name h
do
  call fxconditionobject d
catch c = user u
  say c~extra c~rc~class~id
end
exit
h: say 'handler'; return
::requires 'specfixture' LIBRARY
```

```output
x Array
```

r[native.calls.condition-object.place]
A condition that a native routine or method raises, or that a method of the class
library that it called raises, arose in the native code. While the routine or
method holds it, the condition object's `PACKAGE` and `PROGRAM` are those of the
package whose `EXTERNAL` directive declares the native code, and it has no
`POSITION`, as native code has no line. Once the call returns with a `SYNTAX` or
thrown condition, the condition is the caller's: the three entries are those of
the clause that made the call, or, where other native code made it, of the clause
that called that code. Native code that no directive declares, such as a routine
that `loadExternalRoutine` answers, has its caller's from the start.

```rexx
o = .n8zqp~new
r = .context~package~findRoutine('FXRAISE')
p = .context~package
say 'library' entry(.array~new, 'put', 'POSITION') (entry(.array~new, 'put', 'PACKAGE') == p)
say 'method' entry(o, 'bad', 'POSITION') (entry(o, 'bad', 'PACKAGE') == p)
say 'routine' entry(r, 'call', 'POSITION') (entry(r, 'call', 'PACKAGE') == p)
signal on syntax
x = entry(o)
syntax: say 'caller' condition('o')~position
::requires 'specfixture' LIBRARY
::routine entry external 'LIBRARY specfixture FxSendEntry'
::class n8zqp
::method bad external 'LIBRARY specfixture FxMethodRaise'
```

```output
library (none) 1
method 5 1
routine 6 1
caller 8
```

r[native.calls.condition-object.place.deviation.330]
That holds however the native code made the call. ooRexx's condition object has none
of the three entries where native code calls a native routine with `CallRoutine`.

```rexx
r = .context~package~findRoutine('FXRAISE')
c = fxcallcondition(r, .array~of('told'))
say c~code c~position (c~package == .context~package) (c~program == .context~package~name)
::requires 'specfixture' LIBRARY
```

```output
40.900 2 1 1
```

r[native.calls.condition-object.shared]
The object that `GetConditionInfo` gives a routine is the condition object
itself. What the routine puts into it, replaces or removes stays so when a
CALL ON or SIGNAL ON trap or a CATCH clause takes the condition, and
CONDITION('D'), the RC variable that the taking sets and, for a condition other
than `SYNTAX`, the result of the call are those of the object as the routine
left it. The taking sets the entry `INSTRUCTION`. A `SYNTAX` condition also
sets `RC`, `ERRORTEXT`, `MESSAGE`, `POSITION`, `PROGRAM`, `PACKAGE` and
`PROPAGATED` again, and has an empty Array for `ADDITIONAL` where the routine
removed it. What a condition does whose `CONDITION` entry, or for a `SYNTAX`
condition whose `CODE` entry, the routine replaced or removed is not specified.

```rexx
call on error name h
r = fxconditionput('ERROR', 'RC', .array~of(1, 2))
say 'after' rc~class~id r
say 'result' fxconditionput('ERROR', 'RESULT', 'other')
call fxconditionput 'ERROR', 'DESCRIPTION', 'changed'
call fxconditionput 'ERROR', 'EXTRA', 'x'
call fxconditionput 'ERROR', 'POSITION'
do
  call fxconditionput 'USER U', 'EXTRA', 'y'
catch c = user u
  say c~extra c~instruction c~propagated condition('d')
end
signal on error name s
call fxconditionput 'ERROR', 'RC', 7
exit
h: o = condition('o')
  say 'handler' condition('d') o~instruction o~extra o~hasIndex('POSITION') o~propagated
  return
s: say 'signal' rc condition('o')~rc condition('o')~instruction
signal on syntax name e
call fxconditionput 'SYNTAX', 'EXTRA', 'z'
e: o = condition('o'); say o~code o~extra o~rc
signal on syntax name f
call fxconditionput 'SYNTAX', 'RC', 5
f: o = condition('o'); say o~code o~rc rc
signal on syntax name g
call fxconditionput 'SYNTAX', 'ADDITIONAL'
g: say condition('o')~additional~items
::requires 'specfixture' LIBRARY
```

```output
handler described CALL The NIL object 1 0
after Array res
result other
handler described CALL The NIL object 1 0
handler changed CALL The NIL object 1 0
handler described CALL x 1 0
handler described CALL The NIL object 0 0
y CATCH 0 described
signal 7 7 SIGNAL
40.1 z 40
40.1 40 40
0
```

r[native.calls.condition-object.frames]
Where the `TRACEBACK` and `STACKFRAMES` entries of that Directory are both
instances of List itself, not of a subclass, the condition object keeps those
two lists, the same objects, in place of the ones the condition would make. A
condition `RaiseConditionObject` raises other than `SYNTAX` then also keeps the
Directory's `PROGRAM`, `POSITION` and `PACKAGE` entries, and has none that the
Directory does not have; a `SYNTAX` condition, and any condition `ThrowObject`
throws, sets those three itself. A `SYNTAX` or thrown condition so raised that
nothing takes is reported with the lines of that `TRACEBACK` as it stands then,
in place of the native call's and the lines of its callers, and the error
message names the line of the clause that made the native call, on an
activity that a `REPLY` or `START` began as on the main one. A
condition object that `CONDITION('O')` gave can so be raised again with the
traceback of the clause where it first arose. Where either entry is missing or
is not such a List, the condition makes all of these entries itself.

```rexx
.traceoutput~destination(.echoes~new)
call inner
exit
inner:
  signal on syntax
  x = 1/0
syntax:
  call fxconditionobject condition('o')
::requires 'specfixture' LIBRARY
::class echoes
::method unknown
  use arg name, args
  if pos('*-*', args[1]) > 0 then .output~lineout(args[1])
```

```output rc=214
     6 *-*   x = 1/0
     2 *-* call inner
```

```rexx
t = .list~of('made up'); s = .list~new
d = .directory~new
d~condition = 'USER BOOM'; d~program = 'pg'
d~traceback = t; d~stackframes = s
signal on user boom
call fxconditionobject d
exit
boom:
  o = condition('o')
  say (o~traceback == t) (o~stackframes == s) o~program o~hasindex('POSITION') o~hasindex('PACKAGE')
  e = d~copy; e~condition = 'SYNTAX'; e~code = 42.3
  do
    call fxconditionobject e
  catch c = syntax
    say (c~traceback == t) (c~stackframes == s) (c~program == 'pg') c~position
  end
  d~stackframes = .queue~new
  signal on user boom name again
  call fxconditionobject d
again:
  o = condition('o')
  say (o~traceback == t) (o~program == 'pg') o~position
  d~stackframes = s
  do
    call fxthrowobject d
  catch c = user boom
    say (c~traceback == t) (c~stackframes == s) (c~program == 'pg') c~position
  end
  d~stackframes = .mylist~new
  do
    call fxconditionobject d
  catch c = user boom
    say (c~traceback == t) (c~program == 'pg')
  end
::requires 'specfixture' LIBRARY
::class mylist subclass list
```

```output
1 1 pg 0 0
1 1 0 13
0 0 19
1 1 0 25
0 0
```

```rexx
.traceoutput~destination(.echoes~new)
t = .list~of('    12 *-* kept'); s = .list~new
d = .directory~new; d~condition = 'USER X'
d~traceback = t; d~stackframes = s
call fxthrowobject d
::requires 'specfixture' LIBRARY
::class echoes
::method unknown
  use arg name, args
  if pos('*-*', args[1]) > 0 then .output~lineout(args[1])
```

```output rc=252
    12 *-* kept
```

```rexx
.traceoutput~destination(.echoes~new)
t = .list~of('    12 *-* kept'); s = .list~new
d = .directory~new; d~condition = 'SYNTAX'; d~code = 40.900
d~additional = .array~of('x'); d~traceback = t; d~stackframes = s
x = .o~new~m(d)
::requires 'specfixture' LIBRARY
::class o
::method m
  use arg d
  reply 'replied'
  call fxthrowobject d
::class echoes
::method unknown
  use arg name, args
  if pos('*-*', args[1]) > 0 then .output~lineout(args[1])
```

```output
    12 *-* kept
```

r[native.calls.condition-object.entries.handler]
A command handler that raises a condition from a condition object raises it
with those entries too, and the `RC` entry of that Directory, when it has one,
is the condition's `RC` and the command's `RC` in place of its `RESULT`
([the handler condition rule](r:native.handlers.condition)).

```rexx
call fxaddhandler 'N3ZQE'
d = .directory~new; d~condition = 'USER U'; d~extra = 'x'; d~rc = .array~of(7)
d['lower'] = 'lo'; d~result = 'res'; d~code = 'cd'
.local['N3ZQE.D'] = d
e = .directory~new; e~condition = 'ERROR'; e~description = 'cmd'; e~extra = 'y'
e~rc = .array~of(5); e~result = 'eres'
.local['N3ZQE.E'] = e
f = .directory~new; f~condition = 'ERROR'; f~description = 'cmd'; f~result = 'fres'
.local['N3ZQE.F'] = f
do
  address N3ZQE 'object N3ZQE.D'
catch c = user u
  say 'catch' c~extra c~rc~class~id c['lower'] c~result c~code
end
call on user u name h
address N3ZQE 'object N3ZQE.D'
call on error name he
address N3ZQE 'object N3ZQE.E'
say 'rc' rc~class~id
address N3ZQE 'object N3ZQE.F'
say 'rc' rc
signal on user u name s
address N3ZQE 'object N3ZQE.D'
exit
h: o = condition('o'); say 'call' o~extra o~rc~class~id o['lower'] o~result o~code
  return
he: o = condition('o'); say 'error' o~extra o~rc~class~id o~rc~string o~result rc~class~id
  return
s: o = condition('o'); say 'signal' o~extra o~rc~class~id o['lower'] o~result o~code
::requires 'specfixture' LIBRARY
```

```output
catch x Array lo res cd
call x Array lo res cd
error y Array an Array eres Array
rc Array
error The NIL object String fres fres String
rc fres
signal x Array lo res cd
```

r[native.calls.condition-object.description]
The description of a condition raised from a condition object is the object
the `DESCRIPTION` entry of that Directory holds, whether it is a string or
not: the condition object's `DESCRIPTION` is that object, and so is what
`CONDITION('D')` answers. The entry is the Directory's own object, which nothing
converts, whatever [RAISE](r:instr.raise.description) makes of a description it
is given. A condition that `ThrowObject` throws with a description that
`IsString` does not [count as a string](r:native.calls.isstring) is reported as
`SYNTAX 4.1` when nothing takes it, as [a thrown
condition](r:instr.throw.untrapped) with such a description is. A condition
that `RaiseConditionObject` raises keeps the string value of such a
description as its text, so a `NOMETHOD` condition that nothing takes is still
`SYNTAX 97.1`, naming that value as the message.

```rexx
call on user n2zqobj name h
d = .directory~new
d~condition = 'USER N2ZQOBJ'
d~description = .array~of(1, 2)
call fxconditionobject d
signal on user n2zqobj name s
call fxconditionobject d
exit
h: say 'call' condition('o')~description~class~id condition('d')~class~id
  return
s: say 'signal' condition('o')~description~class~id condition('d')~class~id
  do
    call fxthrowobject d
  catch c = user n2zqobj
    say 'caught' c~description~class~id c~description[2]
  end
  d~condition = 'SYNTAX'
  d~code = 41.1
  do
    call fxconditionobject d
  catch c = syntax
    say 'syntax' c~code c~description~class~id
  end
::requires 'specfixture' LIBRARY
```

```output
call Array Array
signal Array Array
caught Array 2
syntax 41.1 Array
```

```rexx
.traceoutput~destination(.errorCodes~new)
call r
r: procedure
  d = .directory~new
  d~condition = 'USER BADCOUNT'
  d~description = .sub~new('three')
  call fxthrowobject d
::requires 'specfixture' LIBRARY
::class sub subclass string
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.1:
```

```rexx
.traceoutput~destination(.errorCodes~new)
d = .directory~new
d~condition = 'ERROR'
d~description = .object~new
call fxthrowobject d
::requires 'specfixture' LIBRARY
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code \== '4' then .output~lineout(code)
```

```output rc=252
4.1:
```

```rexx
.traceoutput~destination(.errorCodes~new)
d = .directory~new
d~condition = 'NOMETHOD'
d~description = .array~of(1, 2)
d~additional = .array~of('x')
call fxconditionobject d
::requires 'specfixture' LIBRARY
::class errorCodes
::method unknown
  use arg name, args
  parse value args[1] with first code .
  if first == 'Error' & code~pos('.') > 0 then .output~lineout(code)
```

```output rc=159
97.1:
```

r[native.calls.send]
A routine may send a message to an object and receive its result. A condition
that the message raises and does not trap ends the message and is held for the
routine, which can read it and clear it; a condition that it clears is not
raised in the caller.

```rexx
o = .n2zqs~new
say fxsend(o, 'ok') '/' fxsend(o, 'none') '/' fxsend(o, 'bad')
say 'still running'
::requires 'specfixture' LIBRARY
::class n2zqs
::method ok
  return 'fine'
::method none
  return
::method bad
  raise syntax 40.900 array('in bad')
```

```output
fine / no result / condition 40.900
still running
```

r[native.calls.send.deviation.324]
A condition that a message raises is held for the native code also where a SIGNAL
ON trap of the code that called it takes the condition. The native code runs on to
its return, so that it can release what it holds, and the trap takes the condition
that is held then. ooRexx leaves the native code at the message for any condition
but SYNTAX: nothing after the message runs, and memory or a lock that the code
holds is not released.

```rexx
o = .n5zqs~new
call go
say o~sent
exit
go:
  signal on halt
  say o~steps('ss', 'V', o, 'STOP')
  return
halt:
  say condition('c') condition('d')
  return
::requires 'specfixture' LIBRARY
::class n5zqs
::attribute sent
::method init
  self~sent = 0
::method steps external 'LIBRARY specfixture FxSteps'
::method stop
  self~sent += 1
  raise halt description ('message' self~sent) return
```

```output
HALT message 2
2
```

r[native.calls.send.scope]
`SendMessageScoped` starts the method search at a class, as `~name:class` does.
A class that is not among the receiver's classes, and an object that is no
class, raise error 93.957 before the search, so the receiver's `UNKNOWN` method
does not run. A class that is among them, but has no such method at or above
it, gives the message to `UNKNOWN`, or raises NOMETHOD.

```rexx
o = .n5zqs~new
say fxsendscoped(o, 'who', .n5zqs) fxsendscoped(o, 'who', .n4zqs)
say fxsendscoped(o, 'who', .object)
call refused .string
call refused 5
exit
refused:
  signal on syntax
  say fxsendscoped(o, 'who', arg(1))
  return
syntax:
  say condition('o')~code
  return
::requires 'specfixture' LIBRARY
::class n4zqs
::method who
  return 'first'
::class n5zqs subclass n4zqs
::method who
  return 'second'
::method unknown
  return 'unknown' arg(1)
```

```output
second first
unknown WHO
93.957
93.957
```

r[native.calls.send.entries]
The condition a routine reads after a message has the entries a CATCH clause
around the send would see. A condition that THROW PROPAGATE passed on keeps
the entries it was taken with ([the THROW PROPAGATE rule](r:instr.throw.propagate)),
so its `POSITION` is the line of the THROW and not that of THROW PROPAGATE.
One that a message's `result` raises again is raised from the clause that asked
for it ([the `result` rule](r:class.message.result)), and its `POSITION` is
that clause's line.

```rexx
o = .n4zqs~new
say fxsendentry(o, 'passed', 'POSITION') fxsendentry(o, 'passed', 'PROPAGATED')
say fxsendentry(o, 'passed', 'THROWN') fxsendentry(o, 'ok', 'POSITION')
say fxsendentry(o, 'again', 'POSITION')
::requires 'specfixture' LIBRARY
::class n4zqs
::method passed
  do
    throw user x
  catch user x
    throw propagate
  end
::method ok
  return 'fine'
::method again
  m = .message~new(self, 'passed')
  do
    m~send
  catch user x
  end
  return m~result
```

```output
9 1
1 no condition
21
```

r[native.calls.send.cleared]
A condition that a routine clears without reading it leaves nothing behind: the
description, the return code and the additional information that it was thrown
with are dropped with it, and the next condition raised starts from its own.

```rexx
o = .n3zqs~new
say fxdiscard(o, 'bad')
signal on nomethod name later
.nil~zork
later:
say 'description' condition('d') 'rc' condition('o')~rc
::requires 'specfixture' LIBRARY
::class n3zqs
::method bad
  throw error (7) description 'left over'
```

```output
cleared
description ZORK rc The NIL object
```

r[native.calls.condition-object.code-spelling]
`RaiseConditionObject` raises the condition described by a directory.
For a `SYNTAX` condition the supplied `CODE` spelling is kept in
`CONDITION('O')` and [`CONDITION('E')`](r:bif.condition.extra) reads its suffix.
The error's major number determines `RC`.

```rexx
call native '41'
call native '041'
call native '40.004'
signal on syntax name statement
raise syntax 41
statement:
say 'statement' condition('o')~code rc '['condition('e')']'
exit
native: procedure
  use arg code
  condition = .directory~new
  condition['CONDITION'] = 'SYNTAX'
  condition['CODE'] = code
  signal on syntax name trapped
  call fxconditioncode condition
  return
trapped:
  say 'native' condition('o')~code rc '['condition('e')']'
  return
::requires 'specfixture' LIBRARY
```

```output
native 41 41 []
native 041 41 []
native 40.004 40 [004]
statement 41.0 41 [0]
```

r[native.calls.condition-data]
The interface declares a record of a condition with its texts as strings,
`RexxConditionData`, which no function of the interface fills or reads. Its
fields, in this order, are:
* `code`, a `wholenumber_t`: the condition's code.
* `rc`, a `wholenumber_t`: the condition's return code.
* `message`, an `RXSTRING`: the condition's secondary message.
* `errortext`, an `RXSTRING`: the condition's error text.
* `position`, a `size_t`: the number of the line the condition was raised on.
* `program`, an `RXSTRING`: the name of the program that was running.

## Thrown conditions

r[native.calls.throw]
A routine, a method or a handler may throw a condition with `Throw`, which the
method, call and exit context tables have from the interface versions
`METHOD_INTERFACE_VERSION_5_3_0`, `CALL_INTERFACE_VERSION_5_3_0` and
`EXIT_INTERFACE_VERSION_5_3_0` on. The call does not return: the code after it
does not run and the routine or method delivers no result. Made from a thread
that does not run the call, it does nothing and returns, and the call raises
error 98.983 once it returns (Deviation 19), as every throw member does. The
condition is thrown at the clause that called the routine or method, as
[THROW](r:instr.throw.propagation) throws it where it runs: it goes from caller
to caller until a CATCH clause or a SIGNAL ON trap takes it, a CALL ON trap
never does, its condition object's `THROWN` entry is `1`, and one that nothing
takes is [reported](r:instr.throw.untrapped) as a THROW's is. SYNTAX is thrown
as [THROW SYNTAX](r:instr.throw.syntax) throws it, by an error code written as
in Rexx, with the additional object as its substitutions.

```rexx
after = 'unset'
call on user lost name never
do
  call middle
catch c = user lost
  say 'caught' c~condition c~description c~thrown after
end
do
  call fxthrow 'syntax', '40.1', , .array~of('FX')
catch c = syntax
  say c~code c~thrown c~additional[1]
end
do
  call fxthrow 'Error', 7
catch c = error
  say c~condition c~rc c~thrown
end
exit
never: say 'CALL ON ran'; return
middle:
  call fxthrow 'user lost', , 'gone'
  say 'not reached'
  return
::requires 'specfixture' LIBRARY
```

```output
caught USER LOST gone 1 unset
40.1 1 FX
ERROR 7 1
```

```rexx
say 'start'
call r
say 'not reached'
exit
r: procedure
  call fxthrow 'user nobody', , 'from native code'
::requires 'specfixture' LIBRARY
```

```output rc=252
start
```

```rexx
o = .n2zqm~new
do
  say o~boom('user m')
catch c = user m
  say 'the method threw' c~condition c~thrown
end
::requires 'specfixture' LIBRARY
::class n2zqm
::method boom external "LIBRARY specfixture FxMethodThrow"
```

```output
the method threw USER M 1
```

r[native.calls.throw.arguments]
The name is a condition name that THROW takes, in either case: ERROR,
FAILURE, HALT, LOSTDIGITS, NOMETHOD, NOSTRING, NOTREADY, NOVALUE or SYNTAX, or
USER and one word, the words separated by blanks or tabs. ERROR, FAILURE and
SYNTAX require an RC, the code for SYNTAX, and no other condition takes one.
The description, where there is one, is a String, a number included
([Deviation 173](r:native.calls.deviation.173)). The checks are made in that
order, and then a SYNTAX code and its additional object are checked as THROW
SYNTAX checks them. Where an argument fails a check, the call raises an error
in the routine or method instead of throwing a condition, and does not return:
`SYNTAX 93.979` where the name fails, `SYNTAX 93.980` where the RC is missing,
`SYNTAX 93.981` where an RC is given that the condition does not take,
`SYNTAX 93.982` where the description fails, and the error
[THROW SYNTAX](r:instr.throw.number) raises for a code or an additional object
it does not take.

```rexx
throw = .context~package~findRoutine('FXTHROW')
tests = .array~of(.array~new, .array~of('any'), .array~of('user a b'), -
  .array~of('error'), .array~of('halt', 5), .array~of('halt', , .array~new), -
  .array~of('syntax', 'abc'), .array~of('syntax', '93.9'), -
  .array~of('syntax', 40.1, .array~new), .array~of('syntax', 40.1, , .nil), -
  .array~of('Syntax', '+40.1 '))
do args over tests
  do
    throw~callWith(args)
  catch c = syntax
    say c~code c~thrown
  end
end
::requires 'specfixture' LIBRARY
```

```output
93.979 0
93.979 0
93.979 0
93.980 0
93.981 0
93.982 0
33.905 0
98.940 0
93.982 0
98.939 0
40.1 1
```

r[native.calls.throw.names]
An RC that is an object is kept as it is, and the condition object's `RC` is
that object. Every condition `THROW` takes can be thrown, a tab separating the
words of a `USER` name as a blank does, and a `SYNTAX` condition carries the
description.

```rexx
throw = .context~package~findRoutine('FXTHROW')
tests = .array~of(.array~of('error', .array~new), -
  .array~of('failure', .mystr~new(7)), -
  .array~of('user'||'09'x||'tabbed'), -
  .array~of('halt'), .array~of('lostdigits'), .array~of('nomethod'), -
  .array~of('nostring'), .array~of('notready'), .array~of('novalue'), -
  .array~of('syntax', 40.1, 'text'))
do args over tests
  do
    throw~callWith(args)
  catch c = any
    say c~condition c~thrown c~rc~class '['c~description']'
  end
end
::requires 'specfixture' LIBRARY
::class mystr subclass string
```

```output
ERROR 1 The Array class []
FAILURE 1 The MYSTR class []
USER TABBED 1 The Object class []
HALT 1 The Object class []
LOSTDIGITS 1 The Object class []
NOMETHOD 1 The Object class []
NOSTRING 1 The Object class []
NOTREADY 1 The Object class []
NOVALUE 1 The Object class []
SYNTAX 1 The String class [text]
```

r[native.calls.throw.handler]
A command handler that throws a condition throws it at the clause that issued
the command, from where it goes on as above, and `RC` is not set. A `SYNTAX`
or thrown condition that Rexx code the handler called raised, and that the
handler leaves in place, is raised at that clause the same way: its
`POSITION` is that clause's line, and so is the line an error report for it
names, while its traceback still has the clauses the handler's calls ran.

```rexx
call fxaddhandler 'N2ZQT'
call on user late name never
do
  call issue
catch c = user late
  say 'caught' c~description c~thrown
end
exit
never: say 'CALL ON ran'; return
issue: procedure
  address N2ZQT 'throw USER LATE'
  say 'not reached'
  return
::requires 'specfixture' LIBRARY
```

```output
caught from the handler 1
```

```rexx
call fxaddhandler 'N2ZQT'
rc = 'before'
do
  address N2ZQT 'throw USER LATE'
catch c = user late
  say 'caught' rc
end
::requires 'specfixture' LIBRARY
```

```output
caught before
```

r[native.calls.throw.exit]
A system exit that throws a condition throws it at the clause the exit was
called for: the SAY clause for an `RXSIO` exit, the clause of an `RXMSQ`,
`RXFNC`, `RXCMD`, `RXNOVAL` or `RXVALUE` exit, and for `RXHLT` and `RXTRC`,
which are called after a clause, the clause that has just run. A CATCH clause
around that clause takes it.

r[native.calls.report.unrun]
The report of an error that keeps a program from running goes to the `RXSIO`
exit that the host names, one line at a time as `RXSIOTRC`, as the report of an
error that ends a running program does. `RexxStart` reports a program that does
not translate, a file that is not found or cannot be read, and a macro that is
not in the macrospace this way, also where the argument `//T` asks for the
translation alone. `RexxTranslateProgram` does so too, and reports an output
file that it cannot write. A line that the exit does not handle goes to
standard error. No program runs, so the `RXINI` and `RXTER` exits are not
called. `RexxTranslateInstoreProgram` takes no exits and reports nothing.

r[native.calls.halt.clear]
A registered `RXHLT` exit is called with `RXHLTCLR`, to clear the halt it
reports, where a trap or a CATCH clause takes a HALT condition, whether a halt
request, a `RAISE` or a `THROW` started it: once at each level that takes it,
so again where a `RAISE PROPAGATE` or `THROW PROPAGATE` passes it to a level
that takes it too. A `SIGNAL ON HALT` trap whose label is missing calls the
clear before it raises error 16.1. A HALT that nothing takes calls no clear,
nor does one that reaches its caller only as the error 4.1 it becomes, whatever
clause then meets that error.

r[native.calls.throw-object]
`ThrowObject`, in the thread table from `THREAD_INTERFACE_VERSION_5_3_0` on,
throws the condition a condition object describes. It checks and reads the
object as [`RaiseConditionObject`](r:native.calls.condition-object) does, and
an object that fails the checks raises the error it raises, not thrown. Unlike
`Throw`, the call returns: the condition is held for the routine, which goes on
running, and is thrown when it returns, as `Throw` throws it. The condition
object of the thrown condition is a copy whose `THROWN` entry is `1`; the
object the caller passed keeps the entries it had. A condition other than SYNTAX is thrown as it
is, so `::OPTIONS` that turn a raised condition into an error do not apply to
it, and its `RC` is the object the `RC` entry holds, as
[`Throw`](r:native.calls.throw.names) keeps the object it is given. A `SYNTAX`
error the routine raises after `ThrowObject` is raised in place of the thrown
condition, and nothing of the thrown condition, its `RC` included, goes to the
error.

```rexx
after = 'unset'
d = .directory~new
d~condition = 'USER SAVED'
d~description = 'again'
do
  call fxthrowobject d
catch c = user saved
  say c~description c~thrown after d~hasIndex('THROWN')
end
e = .directory~new
e~condition = 'ERROR'
e~rc = 5
do
  call f e
catch c = error
  say 'caught' c~rc c~thrown
end
do
  call fxthrowobject .directory~new
catch c = syntax
  say c~code c~thrown
end
exit
f: procedure
  call fxthrowobject arg(1)
  return
::requires 'specfixture' LIBRARY
::options error syntax
```

```output
again 1 ran on 0
caught 5 1
93.983 0
```

```rexx
d = .directory~new
d~condition = 'ERROR'
d~rc = .array~of(1, 2)
do
  call fxthrowobject d
catch c = error
  say c~rc~class~id c~rc[2] c~thrown
end
do
  call fxthrowobjectraise d
catch c = syntax
  say c~code c~rc c~thrown
end
::requires 'specfixture' LIBRARY
```

```output
Array 2 1
40.900 40 0
```

r[native.calls.send.thrown]
A thrown condition that leaves code a routine or method runs through
`CallRoutine` or `SendMessage` is held for the routine as a raised one is
([the send rule](r:native.calls.send)), and its condition object's `THROWN`
entry is `1`. Where the routine does not clear it, it is thrown again when the
routine returns, at the clause that called the routine, and goes on from there.

```rexx
o = .thrower~new
do
  call fxsendkeep o, 'go'
  say 'not reached'
catch c = user boom
  say 'caught' c~thrown seen
end
::requires 'specfixture' LIBRARY
::class thrower
::method go
  throw user boom
```

```output
caught 1 1
```

## The caller's state

r[native.calls.variables]
A routine may set, read and drop the variables of its caller, by name, in any
case, compound names included. They are the variables that the caller's
clauses see, so in a procedure they are the procedure's own. A variable that
has no value reads as none.

```rexx
x = 'old'
call fxsetvar 'X', 5
call fxsetvar 'y', 6
call fxsetvar 's.1', 7
say x y s.1 fxgetvar('x') fxgetvar('S.1') fxgetvar('nosuch')
call fxdropvar 'X'
say symbol('X') fxgetvar('X')
call p
exit
p: procedure
  call fxsetvar 'Z', 'inner'
  say z symbol('Y')
  return
::requires 'specfixture' LIBRARY
```

```output
5 6 7 5 7 (unset)
LIT (unset)
inner LIT
```

r[native.calls.variables.symbols]
An environment symbol names no variable: it reads as none, whatever the
environment has under it, and setting or dropping it does nothing. It is a
symbol that starts with a period, unless it is a period alone, a
[number](r:lex.symbols.number), or a number but for the digits missing before
its `E`, after it or both, as `.E5`, `.5E` and `.E` are. Any other symbol that
starts with a digit or a period reads as itself in upper case, and setting or
dropping it does nothing either. A name that is no symbol reads as none.

```rexx
do name over .array~of('.nil', '.true', '.foo', '..', '.1E5V', '.5', '.E', '.e5', '.5E',,
    '5', '1x', '.', 'a b')
  call fxsetvar name, 'new'
  call fxdropvar name
  say name fxgetvar(name)
end
say .nil .true
::requires 'specfixture' LIBRARY
```

```output
.nil (unset)
.true (unset)
.foo (unset)
.. (unset)
.1E5V (unset)
.5 .5
.E .E
.e5 .E5
.5E .5E
5 5
1x 1X
. .
a b (unset)
The NIL object 1
```

r[native.calls.variables.pool]
`RexxVariablePool` answers a request that names an [environment
symbol](r:native.calls.variables.symbols) symbolically with `RXSHV_NEWV`.
`RXSHV_SYFET` gives the string value of what the symbol names where the caller
runs, and `RXSHV_SYSET` and `RXSHV_SYDRO` do nothing. For a request that names
it directly, and for any request that names another symbol that starts with a
digit or a period, the answer is `RXSHV_BADN`.

r[native.calls.variables.pool.stems]
A `RexxVariablePool` request that names a stem symbolically, as `S.`, is for the
stem itself. `RXSHV_SYFET` gives its default value, or the name of the stem
object that `S.` holds when there is none, and the answer is `RXSHV_NEWV` only
where no use has created the stem yet. Named directly, `S.` is the compound
variable whose tail is the null string, so `RXSHV_SET` and `RXSHV_DROPV` change
neither the default value nor another tail. A request that names a stem or one
of its tails creates the stem, as any other use does. A fetch of a compound
variable that has no value gives the name it has in a program: the name of the
stem object, then the tail.

r[native.calls.variables.pool.next]
For a stem variable, `RXSHV_NEXTV` gives the default value of the stem, if it
has one, under the name of the stem object, and then each tail that has a value
under the name of the variable. When no tail has one, it gives the value of the
stem under the name of the variable instead. A simple variable that holds a stem
object gives the string value of the stem.

r[native.calls.numeric]
A routine may read the caller's NUMERIC DIGITS, FUZZ and FORM.

```rexx
say fxnumeric()
numeric digits 20
numeric fuzz 2
numeric form engineering
say fxnumeric()
::requires 'specfixture' LIBRARY
```

```output
9 0 SCIENTIFIC
20 2 ENGINEERING
```

r[native.calls.no-caller]
A routine that native code calls through `CallRoutine` has no caller. The
settings it reads are the defaults, so its NUMERIC DIGITS is 9 whatever the
clause that the native code runs from has set, and it reaches no variables: a
stem that it is given by name is not found, and SYSDUMPVARIABLES lists nothing.
This holds for the routines of the libraries that come with the interpreter as
for any other, and also where no program runs yet, as in a package loader. A
stem object that it is given is that stem.

```rexx
numeric digits 5
x.0 = 2; x.1 = 'b'; x.2 = 'a'
say rxcalcsqrt(2) fxcallroutine(.routines~sqrt, .array~of(2))
say fxcallroutine(.routines~sort, .array~of('x.')) x.1 x.2
say fxcallroutine(.routines~sort, .array~of(x.)) x.1 x.2
say .local~speccalling.sqrt .local~speccalling.stem
::routine sqrt external 'LIBRARY rxmath RxCalcSqrt'
::routine sort external 'LIBRARY rexxutil SysStemSort'
::requires 'rxmath' LIBRARY
::requires 'specfixture' LIBRARY
::requires 'speccalling' LIBRARY
```

```output
1.4142 1.41421356
condition 40.919 b a
0 a b
1.41421356 40919
```

## Objects

r[native.calls.new-array]
The Array that `NewArray` makes for the size 0 has no dimension yet, as the one
that [`new`](r:class.array.new) makes without a size. For any other size it has
one dimension of that size.

```rexx
say fxnewarray(0)~dimension fxnewarray(0)~items .array~new~dimension .array~new(0)~dimension
say fxnewarray(3)~dimension fxnewarray(3)~dimension(1) fxnewarray(3)~items
a = fxnewarray(0); a[2, 2] = 'x'; say a~dimension
::requires 'specfixture' LIBRARY
```

```output
0 0 0 1
1 3 0
2
```

r[native.calls.wrong-object]
A native routine may ask for an entry of a `StringTable` or a `Directory`, or
for the state of a `Supplier`. Every request of this kind names the class of
the object that it works on, an object of a subclass included, and the six
requests for a `StringTable` or a `Directory` also take the other hashed
collections. An object of any other class raises `SYNTAX 98.901` in the
routine. None of its methods runs but `OBJECTNAME`, whose answer names the
object in the error's text.

```rexx
do name over .array~of('StringTablePut', 'StringTableAt', 'StringTableRemove',,
    'DirectoryPut', 'DirectoryAt', 'DirectoryRemove', 'SupplierItem',,
    'SupplierIndex', 'SupplierAvailable', 'SupplierNext')
  call try name, .n6zqw~new
end
call try 'DirectoryAt', .array~of('one')
call try 'DirectoryPut', .table~new
call try 'SupplierItem', .array~of('one')~supplier
exit
try:
  signal on syntax
  say arg(1) fxrequest(arg(1), arg(2))
  return
syntax:
  say arg(1) condition('o')~code
  return
::requires 'specfixture' LIBRARY
::class n6zqw
::method unknown
  say 'ran' arg(1)
```

```output
StringTablePut 98.901
StringTableAt 98.901
StringTableRemove 98.901
DirectoryPut 98.901
DirectoryAt 98.901
DirectoryRemove 98.901
SupplierItem 98.901
SupplierIndex 98.901
SupplierAvailable 98.901
SupplierNext 98.901
DirectoryAt 98.901
DirectoryPut done
SupplierItem one
```

r[native.calls.deviation.327]
The same holds for each request that works on an array, a stem, a package, a
method, a routine or a variable reference: an object of another class raises
`SYNTAX 98.901` ([the rule for collections](r:native.calls.wrong-object)). ooRexx
does not look at the class, and crashes or answers what it finds in the memory
of the object. The example is not run on ooRexx.

```rexx no-oracle
do name over .array~of('ArrayPut', 'ArrayAt', 'ArrayAppend',,
    'ArrayAppendString', 'ArraySize', 'ArrayItems', 'ArrayDimension',,
    'SetStemElement', 'GetStemElement', 'DropStemElement',,
    'SetStemArrayElement', 'GetStemArrayElement', 'DropStemArrayElement',,
    'GetAllStemElements', 'GetStemValue', 'GetPackageRoutines',,
    'GetPackagePublicRoutines', 'GetPackageClasses', 'GetPackagePublicClasses',,
    'GetPackageMethods', 'FindPackageClass', 'GetRoutinePackage',,
    'GetMethodPackage', 'VariableReferenceName', 'VariableReferenceValue',,
    'SetVariableReferenceValue')
  call try name, .n7zqw~new
end
call try 'ArrayItems', .array~of('one', 'two')
exit
try:
  signal on syntax
  say arg(1) fxrequest(arg(1), arg(2))
  return
syntax:
  say arg(1) condition('o')~code
  return
::requires 'specfixture' LIBRARY
::class n7zqw
::method unknown
  say 'ran' arg(1)
```

```output
ArrayPut 98.901
ArrayAt 98.901
ArrayAppend 98.901
ArrayAppendString 98.901
ArraySize 98.901
ArrayItems 98.901
ArrayDimension 98.901
SetStemElement 98.901
GetStemElement 98.901
DropStemElement 98.901
SetStemArrayElement 98.901
GetStemArrayElement 98.901
DropStemArrayElement 98.901
GetAllStemElements 98.901
GetStemValue 98.901
GetPackageRoutines 98.901
GetPackagePublicRoutines 98.901
GetPackageClasses 98.901
GetPackagePublicClasses 98.901
GetPackageMethods 98.901
FindPackageClass 98.901
GetRoutinePackage 98.901
GetMethodPackage 98.901
VariableReferenceName 98.901
VariableReferenceValue 98.901
SetVariableReferenceValue 98.901
ArrayItems 2
```

r[native.calls.released]
An object that a message sent by a native routine answers is held until the
routine returns or releases its reference to the object. An object that it has
released, and that nothing else holds, can be collected while the routine
runs.

```rexx
say fxstilllives(.t, .g, .false) fxstilllives(.t, .g, .true)
::requires 'specfixture' LIBRARY
::class t
::class g
::method run class
  return gc('FORCE')
```

```output
1 0
```

## Methods

r[native.calls.method]
A native method may ask for its receiver, the name of the message, and its
scope, the class whose definition holds it. It may set and read the object
variables of its scope, which are the ones that a Rexx method of the same
scope exposes; a subclass's method works on the subclass's variables of the
same name. A variable that has no value reads as none.

```rexx
o = .n2zqsub~new
say (o~self == o) o~msg o~scope~id
o~oset('V', 1)
o~soset('V', 2)
say o~peek o~speek o~oget('V') o~soget('V') o~oget('W')
::requires 'specfixture' LIBRARY
::class n2zqbase
::method self external "LIBRARY specfixture FxSelf"
::method msg external "LIBRARY specfixture FxMessage"
::method scope external "LIBRARY specfixture FxScope"
::method oset external "LIBRARY specfixture FxObjSet"
::method oget external "LIBRARY specfixture FxObjGet"
::method peek
  expose v
  return v
::class n2zqsub subclass n2zqbase
::method soset external "LIBRARY specfixture FxObjSet"
::method soget external "LIBRARY specfixture FxObjGet"
::method speek
  expose v
  return v
```

```output
1 MSG N2ZQBASE
1 2 1 2 (unset)
```

r[native.calls.guard]
A guarded native method does not take the lock of its scope as it starts, as
[a Rexx method does](r:conc.locks.default), but when it first uses an object
variable, and waits then while another activity holds the lock. It uses one
where it sets, gets or drops the variable or asks for a reference to it, with
[certain names only](r:native.calls.guard.names), where it asks for its
`CSELF`, and, before its code runs, where it declares a `CSELF` argument. A
native method, guarded or not, also takes the lock where it asks for it, as
`GUARD ON` does. It holds the lock until it ends or gives it up. Once it has
given up a lock it held, using an object variable does not take the lock
again; giving it up before it holds it changes nothing. An unguarded method
uses object variables without the lock. Each trial of the
example starts a guarded method of the object on another activity from every
message the native method sends, and says whether that method could run before
the message ended.

```rexx
call trial 'ops', 'svs'
call trial 'ops', 's+s'
call trial 'ops', 'vs-s'
call trial 'ops', 'v-vs'
call trial 'ops', '-svs'
call trial 'loose', 'svs'
call trial 'loose', 's+s'
call trial 'loose', '+s-s'
exit
trial: procedure
  use arg method, steps
  o = .n2zqgrd~new
  w = .n2zqwatch~new(o)
  o~send(method, steps, 'V', w, 'LOOK')
  say method steps':' w~seen
  return
::requires 'specfixture' LIBRARY
::class n2zqgrd
::method ops external "LIBRARY specfixture FxSteps"
::method loose unguarded external "LIBRARY specfixture FxSteps"
::method probe
  return 1
::class n2zqwatch
::attribute seen get
::method init
  expose o seen
  use arg o
  seen = ''
::method look unguarded
  expose o seen
  m = .message~new(o, 'PROBE')
  m~start
  do 50 until m~completed
    call SysSleep 0.005
  end
  seen = (seen word('held free', 1 + m~completed))~strip
```

```output
ops svs: free held
ops s+s: free held
ops vs-s: held free
ops v-vs: free
ops -svs: free held
loose svs: free free
loose s+s: free held
loose +s-s: held free
```

r[native.calls.guard.names]
An object variable has the name of a simple variable or of a stem, a
[symbol](r:lex.symbols.kinds) in lower or upper case and of at most [250
characters](r:lex.symbols.length). Under any other name, such as one with a
tail, a blank or a character that no symbol has, nothing is set and none is
read, and the use does not take the lock. An [environment
symbol](r:native.calls.variables.symbols) names no object variable either, but
its use takes the lock. Each line of the example shows a name, whether its use
takes the lock, and what is read after the name was set.

```rexx
do name over .array~of('V', 'v', 'V.', 'V.A', 'V..', '1X', ' V', 'A B', 'A-B', '',,
    '.', '.5', '.5E2', '.E', '.E5', '.5E', '.V', '.nil', '..', 'V'~copies(250), 'V'~copies(251))
  o = .n2zqgrn~new
  w = .n2zqwatchn~new(o)
  o~ops('vs', name, w, 'LOOK')
  o~set(name, 1)
  shown = name
  if length(name) > 9 then shown = length(name) 'characters'
  say '['shown']' w~seen o~get(name)
end
::requires 'specfixture' LIBRARY
::class n2zqgrn
::method ops external "LIBRARY specfixture FxSteps"
::method set external "LIBRARY specfixture FxObjSet"
::method get external "LIBRARY specfixture FxObjGet"
::method probe
  return 1
::class n2zqwatchn
::attribute seen get
::method init
  expose o
  use arg o
::method look unguarded
  expose o seen
  m = .message~new(o, 'PROBE')
  m~start
  do 20 until m~completed
    call SysSleep 0.005
  end
  seen = word('held free', 1 + m~completed)
```

```output
[V] held 1
[v] held 1
[V.] held 1
[V.A] free (unset)
[V..] free (unset)
[1X] free (unset)
[ V] free (unset)
[A B] free (unset)
[A-B] free (unset)
[] free (unset)
[.] free (unset)
[.5] free (unset)
[.5E2] free (unset)
[.E] free (unset)
[.E5] free (unset)
[.5E] free (unset)
[.V] held (unset)
[.nil] held (unset)
[..] held (unset)
[250 characters] held 1
[251 characters] free (unset)
```

## Deviations

r[native.calls.deviation.95]
An object reference that a native routine or method received or made in one
call, and that the library keeps and uses in a later call, names the same
object for as long as the object exists. A reference that carries its value,
an integer, a string of at most 7 bytes or `.nil`, names that value in any
later call. A reference whose object has been collected since ends the program
with exit code `120` and a message on the standard error that a handle names no
live object, except that a returned number on a 32-bit target may have been
reused and then names its new object (Deviation 85). The API does not define
such a use, and ooRexx may reach the object that took the collected one's
place (Deviation 95).
