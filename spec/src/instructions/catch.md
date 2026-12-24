---
element: CATCH
kind: instruction
syntax: "DO ... [CATCH [name =] condition [code] [, condition [code]]... [instructions]]... [FINALLY ...] END [name]"
rexxref: "CATCH and FINALLY Blocks > CATCH Clauses"
deviations: [196, 197, 239]
---

# CATCH

CATCH is a clause at the end of a DO, LOOP or SELECT block. It names the
conditions it catches, and the instructions that follow it, up to the next
CATCH, the FINALLY or the END of the block, form its clause. While the block
runs, a condition it names that is raised there ends the block and runs the
clause instead of going to a trap. This page specifies where a CATCH stands,
what it names, which conditions it catches and from where, what the program
sees in its clause, and how it is traced. The FINALLY clause that may follow
is [FINALLY](finally.md)'s; traps are [the traps chapter](../conditions/traps.md)'s.

## Where it stands

r[instr.catch.form]
A CATCH belongs to the innermost DO, LOOP or SELECT block that is open where
it stands. A block may have any number of them. They come after the
instructions of the block and before its FINALLY, if it has one, and its END.
In a SELECT they follow the last WHEN or OTHERWISE and the instructions of
that branch. The condition list ends the clause, so an instruction may follow
it on the same line after a semicolon. A clause that starts with CATCH and
goes on with `=` or `:` is an assignment or a label ([the keyword
rule](r:instr.index.keywords)).

```rexx
do
  say 1/0
catch syntax; say 'caught'
end
loop label lp i = 1 to 2
  say i
catch notready
end lp
select
  when 1/0 then nop
  otherwise nop
catch syntax
  say 'in the select'
end
catch = 5; say catch
```

```output
caught
1
2
in the select
5
```

r[instr.catch.errors]
A CATCH with no DO, LOOP or SELECT open around it raises `SYNTAX 10.8`, one
that is the instruction of a THEN raises `10.9`, and one that is the
instruction of an ELSE raises `10.11`. A condition list that is empty, or that
has nothing or a string where a name belongs, raises `20.936`; `USER` with no
name after it raises `20.915`; a name that is not a condition, `PROPAGATE`
included, raises `25.939`; a code given as a literal that is not an error
number raises `35.937`; a symbol that starts with a digit or a period and is no
number, as the code after ERROR or FAILURE, raises `35.1`; a variable name
before `=` that is a number raises `31.2`; and anything after a complete item
other than a comma raises `21.904`. These errors are found when the program is
read, as [the rule for a program that is read](r:lex.index.read-first) says.

```rexx
call try 'catch syntax'
call try 'do; if 1 then catch syntax; end'
call try 'do; if 1 then nop; else catch syntax; end'
call try 'do; nop; catch; end'
call try 'do; nop; catch user; end'
call try 'do; nop; catch propagate; end'
call try 'do; nop; catch syntax "abc"; end'
call try 'do; nop; catch error 1x; end'
call try 'do; nop; catch error "1x"; end'
call try 'do; nop; catch 1 = syntax; end'
call try 'do; nop; catch syntax 1 2; end'
exit
try:
  signal on syntax name e
  r = .routine~new('t', arg(1))
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
```

```output
catch syntax => 10.8
do; if 1 then catch syntax; end => 10.9
do; if 1 then nop; else catch syntax; end => 10.11
do; nop; catch; end => 20.936
do; nop; catch user; end => 20.915
do; nop; catch propagate; end => 25.939
do; nop; catch syntax "abc"; end => 35.937
do; nop; catch error 1x; end => 35.1
do; nop; catch error "1x"; end => ok
do; nop; catch 1 = syntax; end => 31.2
do; nop; catch syntax 1 2; end => 21.904
```

## What it names

r[instr.catch.conditions]
A CATCH names one or more conditions, separated by commas: ERROR, FAILURE,
HALT, LOSTDIGITS, NOMETHOD, NOSTRING, NOTREADY, NOVALUE, SYNTAX, `USER`
followed by the name of a user condition, or ANY, which matches every
condition. A condition matches the CATCH if it matches any of its items.

```rexx
do
  call r
catch notready, user stop
  say 'caught' condition('c')
end
do
  x = .nil~nosuchmethod
catch any
  say 'any' condition('c')
end
exit
::routine r
  raise user stop
```

```output
caught USER STOP
any NOMETHOD
```

r[instr.catch.code]
An item for SYNTAX, ERROR or FAILURE may be followed by a code, which narrows
it to the conditions with that code. The code is a literal, a number or a
string, or a simple symbol whose value is the code, a minus sign allowed
before a number for ERROR and FAILURE. A SYNTAX code with no fraction matches
every error of that major number, and one with a fraction only that error.
An ERROR or FAILURE code matches a return code that is a string when it is a
string equal to it, character for character, as the environment, a security
manager or a `RAISE` spelled it: `04` matches a return code of `04` and not
one of `4`. [Codes that are not strings](r:instr.catch.code.object) match as
the next rule says. A symbol is read when the condition is raised, among the variables of the code
that holds the block, not those of a routine that is running when the
condition is raised, and a symbol with no value stands for its own name without
raising NOVALUE.

```rexx
code = 42.3
do
  call r
catch syntax 41
  say 'not this one'
catch syntax code
  say 'caught' condition('o')~code
end
do
  say 1/0
catch syntax 42
  say 'major' condition('o')~code
end
exit
r: procedure
  code = 41
  x = 1/0
```

```output
caught 42.3
major 42.3
```

> A code variable whose value is the result of arithmetic compares that
> value's string, as the settings it was computed under spell it.

```rexx
third = 1 / 3
big = 2 ** 40
do
  call fail '0.333333333'
catch error third
  say 'third'
end
do
  call fail '1.09951163E+12'
catch error big
  say 'big'
end
::routine fail
  use arg rc
  raise error (rc)
```

```output
third
big
```

r[instr.catch.code.object]
The return code of an ERROR or FAILURE can be an object that is not a string,
from a command handler or a `RAISE`, and a code variable can hold one. An
instance of a subclass of `String` is not a string here. A code and a return
code of which one is a string and the other is not do not match, and no method
of either runs. Where neither is a string, the message `==` is sent to the code
with the return code as its argument, and its answer is read as [a truth
value](r:expr.logical.truth), with the code of [an IF](r:instr.if.value): the
clause matches when the answer is `1`, `.true` or an object that converts to
`1`, does not match when it is `0`, any other answer raises `SYNTAX 34.1`, and
an `==` that answers nothing raises `SYNTAX 91.999`, as it does where an IF
reads it; each error is raised as a condition that leaves `==` is ([Deviation
239](r:instr.catch.deviation.239)). The clauses are tried as [the order
rule](r:instr.catch.order) says and the search stops at the first that matches,
so `==` is not sent to a code after it; how many times it is sent to one code
while one condition is raised is unspecified. `==` runs with no caller. A
condition that leaves it, a SYNTAX error or a condition `THROW` throws, is
raised in place of the condition the clause was matching, where that one was
raised, and the CATCH clauses that could take that one are offered it. A
condition that a `RAISE` in it raises in its caller is raised nowhere, and `==`
answers the value of the `RAISE`'s `RETURN` or `EXIT`, if any. A condition
raised in `==` and taken there leaves the condition being matched as it was: the
clause that takes that one sees its own `RC`, `ADDITIONAL` and traceback.

```rexx
obj = .object~new
do
  call fail obj
catch error 'an Object'
  say 'not this one'
catch error obj
  say 'the same object'
end
any = .matcher~new
do
  call fail .array~of(1)
catch error any
  say 'by ==' rc~class~id
end
do
  call fail 4
catch error any
  say 'not this one'
catch error
  say 'a string' rc
end
quiet = .raiser~new
do
  call fail .object~new
catch error 77
  say 'not this one'
catch error quiet
  say 'matched'
end
bad = .broken~new
do
  call fail .object~new
catch error bad
  say 'not this one'
catch syntax
  say 'syntax' condition('o')~code
end
::routine fail
  use arg rc
  raise error (rc)
::class matcher
::method '=='
  return .true
::class raiser
::method '=='
  raise error 77 return .true
::class broken
::method '=='
  return 1/0
```

```output
the same object
by == Array
a string 4
matched
syntax 42.3
```

```rexx
picky = .picky~new
do
  call fail .array~of(7)
catch error picky
  o = condition('o')
  say rc~class~id o~additional~class~id o~traceback~items
end
::routine fail
  use arg rc
  raise error (rc) additional (.array~of(1))
::class picky
::method '=='
  do
    x = 1 / 0
  catch syntax
    nop
  end
  do
    throw user inner additional (.directory~new)
  catch user inner
    nop
  end
  return .true
```

```output
Array Array 2
```

r[instr.catch.order]
The CATCH clauses of a block are tried in the order they stand, and the
first that matches is the one that runs. A condition that none of them
matches goes on as if the block had no CATCH clause.

```rexx
do
  say 1/0
catch notready
  say 'notready'
catch syntax 42.3
  say 'the second'
catch syntax
  say 'the third'
end
```

```output
the second
```

## What it covers

r[instr.catch.covers]
A block's CATCH clauses catch the conditions raised while the block runs:
in its instructions, the WHEN and OTHERWISE parts of a SELECT, the expressions
of a loop's header and of SELECT CASE, an INTERPRET in the block, and the
internal routines it calls, with or without PROCEDURE. A condition raised in
an external routine or a method is caught only if it leaves that routine or
method, as a SYNTAX error does. A condition that a RAISE raises for an
internal routine the block calls, directly or through other internal routines,
is caught as a condition raised in that internal routine is, ahead of a trap
that the internal routine inherited and after one it set itself. Such a RAISE
is a RAISE with RETURN in an internal routine that the internal routine calls,
a RAISE with RETURN in INTERPRET text in the internal routine, or a RAISE in an
external routine or a method that the internal routine calls ([RAISE](raise.md)
says which code each form raises its condition for). A RAISE with RETURN in an
internal routine that the block calls itself raises its condition at that CALL,
in the block, which catches it. The block does not catch a condition that a
RAISE in its own instructions raises, nor one that a RAISE with EXIT, the form
with neither option, raises in an internal routine it calls: RAISE raises that
condition for the caller of the code that holds it, past the block. In the
main program, which has no caller, such a RAISE ends the program, and no
CATCH or trap takes the condition, save the SYNTAX that a HALT or NOMETHOD
becomes ([the rule for the main program](r:instr.raise.main)). The
exception is RAISE SYNTAX, which is raised where it runs. The CATCH clauses do not cover each other: a condition raised in one of
them goes past the block.
A HALT or NOMETHOD that a RAISE with no RETURN raises is offered in its
original kind to the caller of the program, routine or method whose code the
RAISE is in ([RAISE](r:instr.raise.exit)): a CATCH HALT or CATCH NOMETHOD of
the caller takes it as that condition, whatever CATCH SYNTAX clauses are listed
before it there. When nothing of the caller takes it, it becomes a SYNTAX error
([the untrapped rule](r:instr.raise.untrapped)) of that program, routine or
method, raised at the clause of its code that runs: the RAISE itself, or the
CALL or INTERPRET that led to it. Its position is still the line of the RAISE,
and its traceback has a line for each level it leaves
([Deviation 187](r:instr.finally.deviation.187)). The blocks of that code that are open at
that clause are still open when the error is raised, so their CATCH clauses
catch it, ahead of the traps of that code. The blocks of the internal routines
and INTERPRET text the error leaves on its way do not catch it, and their
FINALLY clauses run as it leaves them. An error that nothing in the routine or
method takes leaves it, and a CATCH SYNTAX of the caller takes it as `SYNTAX
4` or `SYNTAX 97`. The program that was started has no caller to be offered
the condition, so a CATCH HALT there does not take a HALT that a RAISE in it
raises, and a CATCH SYNTAX does.
A SELECT none of whose WHEN tests is true and that has no OTHERWISE raises
`SYNTAX 7.3` inside the block, at the line of its first CATCH clause, so its
own CATCH clauses can catch it.

```rexx
do
  call ext
catch syntax
  say 'syntax' rc
catch halt
  say 'halt' condition('C')
end
do
  call ext
catch syntax
  say 'syntax' rc
end
exit
::routine ext
do
  call r
catch syntax
  say 'ext' rc
end
return
r: raise halt
```

```output
halt HALT
ext 4
```

```rexx
call on user done name h
do
  call r
  say 'not reached'
catch c = user done
  say 'caught' c~condition c~description
end
exit
h: say 'trap'; return
r: procedure
  do
    .w~new~run
  finally
    say 'r finally'
  end
  say 'not reached'
::class w
::method run
  raise user done description 'from run'
```

```output
r finally
caught USER DONE from run
```

```rexx
call on user done name h
do
  call r1
  say 'not reached'
catch c = user done
  say 'caught' c~description
end
exit
h: say 'trap'; return
r1:
  call r2
  say 'not reached'
  return
r2:
  raise user done description 'for r1' return
```

```output
caught for r1
```

```rexx
do i = 1 to 1/0
  say i
catch syntax
  say 'header' i
end
do
  call r
  say 'not reached'
catch syntax
  say 'from the routine at line' sigl
end
do
  interpret 'x = 1/0'
catch syntax
  say 'from interpret'
end
do
  do
    say 1/0
  catch syntax
    say 'inner'
    say 1/0
  catch syntax
    say 'not the inner block'
  end
catch syntax
  say 'outer'
end
exit
r: procedure
  x = 1/0
```

```output
header I
from the routine at line 7
from interpret
inner
outer
```

```rexx
select
  when 0 then nop
catch syntax 7
  say 'caught' condition('o')~code sigl
end
```

```output
caught 7.3 3
```

```rexx
do
  raise halt
catch syntax
  say 'own code' rc
end
do
  call ext
catch syntax
  say 'not the caller'
end
exit
::routine ext
do
  call r
catch syntax
  say 'ext' rc sigl
finally
  say 'finally in ext'
end
do
  interpret "do; raise halt; catch syntax; say 'not the text'; end"
catch syntax
  say 'ext' rc
end
exit
r:
  do
    interpret "do; raise nomethod; catch syntax; say 'not the text'; end"
  catch syntax
    say 'not the internal routine'
  end
```

```output
own code 4
ext 97 14
finally in ext
ext 4
```

```rexx
call on error name t
do
  call f
catch error
  say 'the caller' condition('d')
end
do
  'exit 5'
catch error 5
  say 'a command' rc
end
do
  raise error 5 exit 6
catch error
  say 'not caught'
end
say 'not reached'
exit
t: say 'not the trap'; return
::routine f
do
  raise error 5 description 'from f' return
catch error
  say 'not in f'
end
```

```output rc=6
the caller from f
a command 5
```

r[instr.catch.ends]
A condition that a CATCH catches ends the block, and every block and loop
inside it that is still open, at the point where it was raised. A loop's
control variable keeps the value it had. The CATCH clause then runs, and when
it reaches its end, control passes to the clause after the END of the block;
for a loop, no further pass runs.

```rexx
loop j = 1 to 5
  if j = 3 then x = 1/0
  say 'j' j
catch syntax
  say 'caught at' j
end
say 'after' j
```

```output
j 1
j 2
caught at 3
after 3
```

r[instr.catch.inside]
In a CATCH clause the block has ended: its CATCH clauses no longer catch, and
the traps of the program are as they were. A LEAVE or an ITERATE with no
name in the CATCH of a block that is not a loop acts on the loop around the
block. One with no name in the CATCH of a loop, or one whose name selects
the block that owns the CATCH, raises `SYNTAX 28.6` for LEAVE and `28.7` for
ITERATE, naming the line of that block, when it runs. A LEAVE or ITERATE that
selects a loop outside the block acts on that loop.

```rexx
do i = 1 to 3
  do
    if i = 2 then x = 1/0
    say i
  catch syntax
    iterate
  end
end
signal on syntax
loop k = 1 to 2
  x = 1/0
catch syntax
  leave
end
exit
syntax: say condition('o')~code
```

```output
1
3
28.6
```

## Where a condition goes

r[instr.catch.precedence]
While a block with CATCH clauses runs, a condition that one of them matches is
caught by it rather than by a SIGNAL ON or CALL ON trap of the same code,
whether the trap was set before the block or inside it. After the block, the
trap answers again. An internal routine that sets a trap of its own catches
the condition in its own trap first; a trap that the routine only inherited
from its caller yields to the caller's CATCH. With blocks nested, the
innermost that matches catches the condition.

```rexx
signal on syntax
do
  signal on syntax
  x = 1/0
catch syntax
  say 'catch'
end
do
  call r
  say 'back'
catch syntax
  say 'not this one'
end
x = 1/0
exit
r:
  signal on syntax name rtrap
  x = 1/0
  return
rtrap: say 'own trap'
  return
syntax: say 'trap' sigl
```

```output
catch
own trap
back
trap 14
```

r[instr.catch.precedence.callers]
For a condition that an internal routine raises, the trap in force in that
routine decides whether the traps or the CATCH clauses of its callers come
first. A trap that one of the callers set yields to the CATCH clauses of that
caller and of the routines between, and comes before those further out. Where
no trap for the condition is in force, the CATCH clauses of all the callers
come before any trap that a caller set. A CALL ON trap does not count for a
thrown condition. The condition passes the traps of the routines it leaves on
its way to the CATCH clause. A FINALLY clause that runs on that way ends this:
after it the condition goes on as one raised by the instructions of its block,
and is offered to the traps in force in that routine then.

```rexx
do
  call middle
catch syntax
  say 'the block, past the trap of MIDDLE'
end
do
  call middle_with_finally
catch syntax
  say 'not this one'
end
exit
middle:
  signal on syntax name first
  call inner
  return
middle_with_finally:
  signal on syntax name first
  do
    call inner
  finally
    say 'finally'
  end
  return
inner:
  signal off syntax
  x = 1/0
  return
first: say 'the trap'
  return
```

```output
the block, past the trap of MIDDLE
finally
the trap
```

```rexx
do
  call middle
catch user late
  say 'not this one'
end
exit
middle:
  call on user late name first
  do
    call inner
  finally
    say 'finally'
  end
  say 'after the block'
  return
inner:
  call off user late
  call raises
  return
first: say 'the trap'
  return
::routine raises
  raise user late
```

```output
finally
the trap
after the block
```

r[instr.catch.trapped]
NOVALUE, NOSTRING and LOSTDIGITS are raised only where a trap for them is on.
A CATCH naming the condition or ANY counts as such a trap while its block
runs, in the internal routines the block calls as well. While a block with a
CATCH for NOVALUE or NOSTRING runs, the condition that `::OPTIONS NOVALUE
SYNTAX` or `::OPTIONS NOSTRING SYNTAX` would turn into a SYNTAX error is
raised as itself and caught; after the block the option applies again.

```rexx
numeric digits 5
do
  y = 1234567 + 1
catch lostdigits
  say 'lostdigits'
end
do
  call r
catch novalue
  say 'novalue' condition('d')
end
do
  say 'x' .object~new
catch nostring
  say 'nostring' condition('d')
end
say 'x' .object~new
exit
r: procedure
  say zz
```

```output
lostdigits
novalue ZZ
nostring an Object
x an Object
```

r[instr.catch.options]
A CATCH clause that matches the ERROR or FAILURE of a command takes it before
`::OPTIONS ERROR SYNTAX` or `::OPTIONS FAILURE SYNTAX` can make a SYNTAX error
of it, as a trap for the condition would: the clause catches the condition as
itself, with `RC` the command's return code. The same holds for a NOTREADY,
NOSTRING or LOSTDIGITS that a command handler raises, and for an ERROR,
FAILURE, LOSTDIGITS, NOSTRING or NOTREADY that a native routine or method
raises, ahead of the `::OPTIONS` for that condition. Such a condition has a
return code for a clause to compare only where it is raised from a condition
object with an `RC` entry, whose value is the code, compared as a string or
[as an object](r:instr.catch.code.object). A clause whose code does not
match leaves the option to act. A FAILURE that no clause or trap takes becomes
an ERROR as [the fallback rule](r:cond.error.fallback) says, unless
`::OPTIONS FAILURE SYNTAX` makes a SYNTAX error of it first, and a CATCH ERROR
then takes that ERROR.

```rexx
do
  address system 'exit 3'
catch error
  say 'error' rc
end
do
  address system 'exit 4'
catch error 5
  say 'not this one'
catch syntax
  say 'syntax' condition('o')~code
end
do
  address nosuchenv 'echo x'
catch error
  say 'as' condition('c')
end
.commandhandler~register('RAISER', .raiser~new)
do
  address raiser 'x'
catch error
  say 'handler' rc
end
do
  call inner
catch error
  say 'caller' rc
end
exit
inner: procedure
  address system 'exit 3'
  return
::options error syntax
::class raiser subclass commandhandler
::method command
  use arg command, context
  context~raiseError(7)
```

```output
error 3
syntax 98.970
as ERROR
handler 7
caller 3
```

```rexx
.commandhandler~register('RAISER', .raiser~new)
say run('NOTREADY')
say run('NOSTRING')
say run('LOSTDIGITS')
say run('ERROR')
exit
run: procedure
  signal on syntax
  do
    address raiser arg(1)
  catch notready
    return 'caught' condition('c')
  catch nostring
    return 'caught' condition('c')
  catch lostdigits
    return 'caught' condition('c')
  catch error
    return 'caught' condition('c')
  end
  return 'after'
syntax: return 'SYNTAX' condition('o')~code
::options notready syntax
::options nostring syntax
::options lostdigits syntax
::options error syntax
::class raiser subclass commandhandler
::method command
  use arg command, context
  context~raise(command, 5)
```

```output
caught NOTREADY
caught NOSTRING
caught LOSTDIGITS
caught ERROR
```

```rexx
say run('NOTREADY')
say run('NOSTRING')
say run('LOSTDIGITS')
say run('ERROR')
say run('FAILURE')
say other('ERROR')
d = .directory~new
d~condition = 'ERROR'
d~rc = 4
do
  call fxconditionobject d
catch c = error 4
  say 'caught' c~rc
end
exit
run: procedure
  signal on syntax
  do
    call fxcondition arg(1), 'desc', 'extra'
  catch notready
    return 'caught' condition('c')
  catch nostring
    return 'caught' condition('c')
  catch lostdigits
    return 'caught' condition('c')
  catch error
    return 'caught' condition('c')
  catch failure
    return 'caught' condition('c')
  end
  return 'after'
other: procedure
  signal on syntax
  do
    call fxcondition arg(1), 'desc', 'extra'
  catch user x
    return 'caught'
  end
  return 'after'
syntax: return 'SYNTAX' condition('o')~code
::requires 'specfixture' LIBRARY
::options notready syntax
::options nostring syntax
::options lostdigits syntax
::options error syntax
::options failure syntax
```

```output
caught NOTREADY
caught NOSTRING
caught LOSTDIGITS
caught ERROR
caught FAILURE
SYNTAX 98.970
caught 4
```

## What the clause sees

r[instr.catch.information]
When a CATCH clause starts, the condition it caught is the current one, as for
a trap: `CONDITION('C')` answers its name, `CONDITION('D')` its description,
`CONDITION('I')` answers `CATCH`, `CONDITION('S')` answers `OFF`, and the
INSTRUCTION entry of the condition object is `CATCH`. `RC` is set for SYNTAX,
ERROR and FAILURE, and `SIGL` to the line where the condition was raised, or
to the line of the CALL or INTERPRET of the block through which it arrived.
After the block, `CONDITION` goes on answering the caught condition until
another is caught.

```rexx
rc = 'old'
do
  nop
  x = 1/0
catch syntax
  say rc sigl condition('c') condition('i') condition('s')
end
say condition('c') condition('i')
```

```output
42 4 SYNTAX CATCH OFF
SYNTAX CATCH
```

r[instr.catch.handlers]
Where the clause that a CATCH clause takes a condition from also raised
conditions that `CALL ON` traps took, their handlers run when the CATCH clause
starts, before its first instruction, in the order the conditions were raised,
as they would at the end of that clause. They are called from that clause, at
the indentation of the instructions of the CATCH clause: the traceback of a
condition one of them raises that nothing takes ends with that clause, as the
handler's caller, at that indentation. Where the condition the CATCH clause
takes sets `RC`, they see it set already.

```rexx
call on notready
rc = 'before'
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'clause' condition('c') sigl rc
end
exit
notready:
  say 'handler' sigl condition('c') rc
  return
```

```output
handler 4 NOTREADY 42
clause SYNTAX 4 42
```

r[instr.catch.handlers.error]
An error that a [handler run as a CATCH clause starts](r:instr.catch.handlers)
raises and does not take itself leaves the CATCH clause as an error that the
clause's own instructions raise does: the block's CATCH clauses don't take it
([what they cover](r:instr.catch.covers)), the block's FINALLY clause runs
([`r[instr.finally.runs]`](r:instr.finally.runs)), and the error goes on to a
block further out, a trap or the caller.

```rexx
call on notready
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'clause'
finally
  say 'fin'
end
say 'not reached'
exit
notready:
  y = 1 + 'a'
  return
```

```output rc=215
fin
```

r[instr.catch.variable]
A CATCH whose condition list is preceded by a variable and `=` assigns that
variable, when its clause starts, a copy of the condition object. The
variable may be simple, a stem or compound. Only the clause that runs assigns
its variable.

```rexx
do
  x = 1/0
catch s.k = syntax
  say s.k~code s.k~instruction
catch other = notready
end
say symbol('other')
```

```output
42.3 CATCH
LIT
```

r[instr.catch.frames]
The condition object that a CATCH clause takes describes the level that runs
the block as it stood when the condition was raised, as [for a FINALLY
clause](r:instr.finally.frames): its `StackFrame` in `STACKFRAMES`, and its
line in `TRACEBACK`, name the clause the condition was raised in, or the clause
whose call or message it left, indented as that clause is, however many blocks
inside the block of the CATCH clause it is.

```rexx
do
  do
    do
      x = 1/0
    end
  end
catch c = syntax
  say c~traceback~firstItem
end
do
  do
    call r
  finally
    nop
  end
catch c = syntax
  do frame over c~stackframes
    say frame~traceline
  end
end
exit
r: raise syntax 40.1 array('r')
```

```output
     4 *-*       x = 1/0
    22 *-*       raise syntax 40.1 array('r')
    12 *-*     call r
```

## Tracing

r[instr.catch.trace]
A CATCH clause is traced only when it catches, as the whole clause, its
condition list included, at the indentation of the block that owns it; its
instructions are traced one level deeper, and the END of the block follows.
The search for a matching clause is not traced. Under `TRACE I` the assignment
of a CATCH variable is traced as an assignment. In interactive tracing, the
program pauses after the CATCH clause, before its first instruction, where the
condition and `RC` and `SIGL` can be inspected. An error in a line typed at a
pause in the block is reported at the pause, as any error in such a line is,
and the block's CATCH clauses do not see it, nor any other condition that the
line raises ([a line's conditions](r:env.debugging.input.raise)). Where the
clause that the condition came from also raised conditions that `CALL ON`
traps took, the CATCH clause is traced, and in interactive tracing the program
pauses after it, before [their handlers](r:instr.catch.handlers) run, and not
again after them. A `=` typed at that pause goes on to the handlers. Where a
handler fails, the CATCH clause does not run, and the next condition it takes
traces it, and pauses after it, as at any other time.

```rexx
.traceoutput~destination(.output)
trace r
do
  x = 1/0
catch notready
  say 'no'
catch syntax
  say 'yes'
end
```

```output
     3 *-* do
     4 *-*   x = 1/0
     7 *-* catch syntax
     8 *-*   say 'yes'
       >>>     "yes"
yes
     9 *-* end
```

```rexx
.traceoutput~destination(.output)
call on notready
trace r
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'caught'
end
exit
notready:
  say 'handler'
  return
```

```output
     4 *-* do
     5 *-*   x = linein('no-such-file.txt') || (1/0)
     6 *-* catch syntax
    10 *-*     notready:
    11 *-*     say 'handler'
       >>>       "handler"
handler
    12 *-*     return
     7 *-*   say 'caught'
       >>>     "caught"
caught
     8 *-* end
     9 *-* exit
```

```rexx
.traceoutput~destination(.output)
call on notready
n = 0
signal on syntax name again
again:
n = n + 1
if n = 2 then call off notready
if n = 3 then exit
trace r
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'caught' n
end
exit
notready:
  say 'handler' n
  signal off syntax
  say 1/0
```

```output
    10 *-* do
    11 *-*   x = linein('no-such-file.txt') || (1/0)
    12 *-* catch syntax
    16 *-*     notready:
    17 *-*     say 'handler' n
       >>>       "handler 1"
handler 1
    18 *-*     signal off syntax
    19 *-*     say 1/0
     5 *-* again:
     6 *-* n = n + 1
       >>>   "2"
     7 *-* if n = 2 
       >>>   "1"
     7 *-*   then
     7 *-*     call off notready
     8 *-* if n = 3 
       >>>   "0"
     9 *-* trace r
    10 *-* do
    11 *-*   x = linein('no-such-file.txt') || (1/0)
    12 *-* catch syntax
    13 *-*   say 'caught' n
       >>>     "caught 2"
caught 2
    14 *-* end
    15 *-* exit
```

```rexx
.debuginput~destination(.in~new(.array~of('', 'say "at the pause"', '=', -
  'say "after the label"', '', '', 'say "after caught"', '', '')))
.traceoutput~destination(.show~new)
call on notready
trace ?r
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'caught'
end
exit
notready:
  say 'handler'
  return
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class show
::method lineout
  use arg l
  l = '' || l
  select
    when l~strip~left(5) = '+++ "' then nop
    when l~strip~left(3) = '+++' then .stdout~lineout('<notice>')
    otherwise .stdout~lineout(l)
  end
  return 0
```

```output
     6 *-* do
<notice>
     7 *-*   x = linein('no-such-file.txt') || (1/0)
     8 *-* catch syntax
at the pause
    12 *-*     notready:
after the label
    13 *-*     say 'handler'
       >>>       "handler"
handler
    14 *-*     return
     9 *-*   say 'caught'
       >>>     "caught"
caught
after caught
    10 *-* end
    11 *-* exit
```

r[instr.catch.trace.nested]
A handler whose own block has a CATCH clause that takes a condition with a
handler owed opens that clause in the same way, and leaves the first clause's
trace line and pause as they were: the first clause is traced and pauses once,
before its handlers run, and not again when they return. An `EXIT` typed at
that pause ends the program once the handlers have run. A handler that
fails leaves the clause unopened, and the next condition the clause takes traces
it and pauses after it, as at any other time.

```rexx
.traceoutput~destination(.output)
call on notready
trace r
do n = 1 to 2
  do
    x = linein('no-such-file.txt') || (1/0)
  catch syntax
    say 'caught' n
  end
end
exit
notready:
  if n = 1 then do
    call on notready name nr2
    do
      y = linein('no-such-file2.txt') || (2/0)
    catch syntax
      say 'handler caught'
    end
  end
  say 'handler' n
  return
nr2:
  say 'nr2'
  return
```

```output
     4 *-* do n = 1 to 2
       >K>   "TO" => "2"
     5 *-*   do
     6 *-*     x = linein('no-such-file.txt') || (1/0)
     7 *-*   catch syntax
    12 *-*       notready:
    13 *-*       if n = 1 
       >>>         "1"
    13 *-*         then
    13 *-*           do
    14 *-*             call on notready name nr2
    15 *-*             do
    16 *-*               y = linein('no-such-file2.txt') || (2/0)
    17 *-*             catch syntax
    23 *-*                 nr2:
    24 *-*                 say 'nr2'
       >>>                   "nr2"
nr2
    25 *-*                 return
    18 *-*               say 'handler caught'
       >>>                 "handler caught"
handler caught
    19 *-*             end
    20 *-*           end
    21 *-*       say 'handler' n
       >>>         "handler 1"
handler 1
    22 *-*       return
     8 *-*     say 'caught' n
       >>>       "caught 1"
caught 1
     9 *-*   end
    10 *-* end
     4 *-* do n = 1 to 2
       >>>     "1"
       >>>     "2"
     5 *-*   do
     6 *-*     x = linein('no-such-file.txt') || (1/0)
     7 *-*   catch syntax
    12 *-*       notready:
    13 *-*       if n = 1 
       >>>         "0"
    21 *-*       say 'handler' n
       >>>         "handler 2"
handler 2
    22 *-*       return
     8 *-*     say 'caught' n
       >>>       "caught 2"
caught 2
     9 *-*   end
    10 *-* end
     4 *-* do n = 1 to 2
       >>>     "2"
       >>>     "3"
    11 *-* exit
```

```rexx
.debuginput~destination(.in~new(.array~of('say "P1"', '', 'say "P2"', '', 'say "X"', '', 'say "Y"', '', 'say "Z"', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '')))
.traceoutput~destination(.show~new)
call on notready
trace ?r
do n = 1 to 2
  do
    x = linein('no-such-file.txt') || (1/0)
  catch syntax
    say 'caught' n
  end
end
exit
notready:
  if n = 1 then do
    call on notready name nr2
    do
      y = linein('no-such-file2.txt') || (2/0)
    catch syntax
      say 'handler caught'
    end
  end
  say 'handler' n
  return
nr2:
  say 'nr2'
  return
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class show
::method lineout
  use arg l
  l = '' || l
  select
    when l~strip~left(5) = '+++ "' then nop
    when l~strip~left(3) = '+++' then .stdout~lineout('<notice>')
    otherwise .stdout~lineout(l)
  end
  return 0
```

```output
     5 *-* do n = 1 to 2
       >K>   "TO" => "2"
<notice>
P1
     6 *-*   do
P2
     7 *-*     x = linein('no-such-file.txt') || (1/0)
     8 *-*   catch syntax
X
    13 *-*       notready:
Y
    14 *-*       if n = 1 
       >>>         "1"
Z
    14 *-*         then
    14 *-*           do
    15 *-*             call on notready name nr2
    16 *-*             do
    17 *-*               y = linein('no-such-file2.txt') || (2/0)
    18 *-*             catch syntax
    24 *-*                 nr2:
    25 *-*                 say 'nr2'
       >>>                   "nr2"
nr2
    26 *-*                 return
    19 *-*               say 'handler caught'
       >>>                 "handler caught"
handler caught
    20 *-*             end
    21 *-*           end
    22 *-*       say 'handler' n
       >>>         "handler 1"
handler 1
    23 *-*       return
     9 *-*     say 'caught' n
       >>>       "caught 1"
caught 1
    10 *-*   end
    11 *-* end
     5 *-* do n = 1 to 2
       >>>     "1"
       >>>     "2"
     6 *-*   do
     7 *-*     x = linein('no-such-file.txt') || (1/0)
     8 *-*   catch syntax
    13 *-*       notready:
    14 *-*       if n = 1 
       >>>         "0"
    22 *-*       say 'handler' n
       >>>         "handler 2"
handler 2
    23 *-*       return
     9 *-*     say 'caught' n
       >>>       "caught 2"
caught 2
    10 *-*   end
    11 *-* end
     5 *-* do n = 1 to 2
       >>>     "2"
       >>>     "3"
    12 *-* exit
```

```rexx
.debuginput~destination(.in~new(.array~of('say "P1"', '', 'say "P2"', '', 'exit 3')))
.traceoutput~destination(.show~new)
call on notready
trace ?r
do n = 1 to 2
  do
    x = linein('no-such-file.txt') || (1/0)
  catch syntax
    say 'caught' n
  end
end
exit
notready:
  if n = 1 then do
    call on notready name nr2
    do
      y = linein('no-such-file2.txt') || (2/0)
    catch syntax
      say 'handler caught'
    end
  end
  say 'handler' n
  return
nr2:
  say 'nr2'
  return
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class show
::method lineout
  use arg l
  l = '' || l -- the trace lines themselves are left out
  if l~strip~left(3) = '+++', l~strip~left(5) \= '+++ "' then
    .stdout~lineout('<notice>')
  return 0
```

```output rc=3
<notice>
P1
P2
nr2
handler caught
handler 1
```

```rexx
.debuginput~destination(.in~new(.array~of('', 'say "P1"', '', 'say "P2"', '', 'say "P3"', '', -
  'say "P4"', '', 'say "P5"', '', 'say "P6"', '', 'say "P7"', '', 'say "P8"', '', 'say "P9"', '', 'say "P10"', '', 'say "P11"', '')))
.traceoutput~destination(.show~new)
call on notready
n = 0
signal on syntax name again
again:
n = n + 1
if n = 2 then call off notready
if n = 3 then exit
trace ?r
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'caught' n
end
exit
notready:
  say 'handler' n
  signal off syntax
  say 1/0
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class show
::method lineout
  use arg l
  l = '' || l
  select
    when l~strip~left(5) = '+++ "' then nop
    when l~strip~left(3) = '+++' then .stdout~lineout('<notice>')
    otherwise .stdout~lineout(l)
  end
  return 0
```

```output
    12 *-* do
<notice>
    13 *-*   x = linein('no-such-file.txt') || (1/0)
    14 *-* catch syntax
P1
    18 *-*     notready:
P2
    19 *-*     say 'handler' n
       >>>       "handler 1"
handler 1
P3
    20 *-*     signal off syntax
    21 *-*     say 1/0
     7 *-* again:
P4
     8 *-* n = n + 1
       >>>   "2"
P5
     9 *-* if n = 2 
       >>>   "1"
P6
     9 *-*   then
     9 *-*     call off notready
    10 *-* if n = 3 
       >>>   "0"
P7
    11 *-* trace ?r
P8
    12 *-* do
P9
    13 *-*   x = linein('no-such-file.txt') || (1/0)
    14 *-* catch syntax
P10
    15 *-*   say 'caught' n
       >>>     "caught 2"
caught 2
P11
    16 *-* end
    17 *-* exit
```

## Deviations

r[instr.catch.handler.error.transfer]
An error that a `CALL ON` handler raises and does not take itself, where a
block with a CATCH clause encloses the clause that owed the handler, goes on as
[the rules](r:instr.catch.handlers) say: past a CATCH clause that is starting,
through the block's FINALLY clause, to a CATCH clause further out that takes
it, or to a `SIGNAL ON` trap in place of the clause's own condition
([`r[cond.traps.signal.call]`](r:cond.traps.signal.call)). When the clause
raises nothing, the handler runs as the clause ends, inside the block, and a
CATCH clause around the clause, the block's own or one further out, takes the
error ([`r[instr.catch.covers]`](r:instr.catch.covers)).
A USER condition raised with RETURN by that handler is likewise taken by an enclosing matching CATCH.

```rexx
call on notready
do
  do
    x = linein('no-such-file.txt') || (1/0)
  catch syntax
    say 'inner' condition('o')~code
  finally
    say 'fin'
  end
catch syntax
  say 'outer' condition('o')~code
end
say 'done'
exit
notready:
  say 'h' sigl
  x = 1 + 'a'
  return
```

```output
h 4
fin
outer 41.1
done
```

```rexx
call on notready name h
signal on syntax
do
  x = linein('no-such-file.txt') || (1/0)
catch halt
  say 'caught halt' rc
end
say 'after'
exit
syntax: say 'syntax' sigl rc condition('o')~code; exit
::routine h
  raise halt
```

```output rc=252
syntax 4 42 42.3
```

```rexx
call on notready
do
  x = linein('no-such-file.txt')
catch syntax
  say 'caught' condition('o')~code
end
say 'done'
exit
notready:
  say 'h' sigl
  x = 1 + 'a'
  return
```

```output
h 3
caught 41.1
done
```

```rexx
call on user c1 name h1
do
  zq = raiser()
  say 'in block'
catch user c2
  say 'caught' condition('c')
end
say 'after'
exit
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  raise user c2 return 1
```

```output
h1 3
caught USER C2
after
```

r[instr.catch.deviation.196]
A condition that meets a `SIGNAL ON ... NAME` trap whose label is missing
raises `SYNTAX 16.1` ([`r[cond.traps.signal.label]`](r:cond.traps.signal.label)),
whether or not the clause is in a block with a CATCH clause that would take
it: the error is raised where the condition is answered, not in the block, so
the CATCH clause doesn't take it (Deviation 196). On r13934 the enclosing CATCH takes 16.1; the example prints `caught`, `fin`, and `after` and exits 0.

```rexx
signal on novalue name nolab
do
  y = zz
  say 'next'
catch syntax
  say 'caught'
finally
  say 'fin'
end
say 'after'
```

```output rc=240
fin
```

r[instr.catch.deviation.197]
An EXIT typed at the pause after a CATCH clause, before [the handlers its
clause owes](r:instr.catch.trace) run, ends the program, routine or method,
once they have run, as an EXIT in a clause does. The handlers run as at any other time: their clauses
are traced at their usual indentation, and the program pauses after each, so
below the third line, `say "Q"`, is read at the pause after the handler's
label (Deviation 197). ooRexx runs the handler without
pausing, and traces its clauses one level less deep, except where the block is
in an internal routine, where it runs none; both end with the typed value.

```rexx
.debuginput~destination(.in~new(.array~of('', 'exit 3', 'say "Q"')))
.traceoutput~destination(.show~new)
call on notready
trace ?r
do
  x = linein('no-such-file.txt') || (1/0)
catch syntax
  say 'caught'
end
exit
notready:
  say 'h'
  return
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class show
::method lineout
  use arg l
  l = '' || l
  select
    when l~strip~left(5) = '+++ "' then nop
    when l~strip~left(3) = '+++' then .stdout~lineout('<notice>')
    otherwise .stdout~lineout(l)
  end
  return 0
```

```output rc=3
     5 *-* do
<notice>
     6 *-*   x = linein('no-such-file.txt') || (1/0)
     7 *-* catch syntax
    11 *-*     notready:
Q
    12 *-*     say 'h'
       >>>       "h"
h
    13 *-*     return
```

r[instr.catch.deviation.239]
The answer of the `==` that a CATCH code that is not a string is sent is read
as a truth value (Deviation 239): `1`, `.true` and an
object that converts to `1` match, `0` does not, any other answer raises
`SYNTAX 34.1`, and an `==` that answers nothing raises `SYNTAX 91.999`; the
clauses of the block are offered either error. ooRexx matches only when the
answer is the `.true` object itself, and takes every other answer, the string
`1` and an object that converts to `1` included, and no answer as no match
without an error, so it prints `not matched` six times.

```rexx
m = .liar~new
do v over .array~of('1', '0', ' 1', .one~new, .nil, 'none')
  .local~answer = v
  do
    call fail .array~of(1)
  catch error m
    say 'matched'
  catch error
    say 'not matched'
  catch syntax
    say 'syntax' condition('o')~code
  end
end
::routine fail
  use arg rc
  raise error (rc)
::class liar
::method '=='
  if .local~answer == 'none' then return
  return .local~answer
::class one
::method makestring
  return 1
```

```output
matched
not matched
syntax 34.1
matched
syntax 34.1
syntax 91.999
```
