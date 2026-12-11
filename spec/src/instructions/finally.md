---
element: FINALLY
kind: instruction
syntax: "DO ... [CATCH ...]... [FINALLY [instructions]] END [name]"
rexxref: "CATCH and FINALLY Blocks > FINALLY Clauses"
deviations: [187, 188, 194, 200, 209]
---

# FINALLY

FINALLY is a clause at the end of a DO, LOOP or SELECT block. The instructions
that follow it, up to the END of the block, form the FINALLY clause of the
block. Whenever control leaves the block, by any route, the clause runs first,
and what was leaving the block goes on once the clause ends. This page
specifies where a FINALLY may stand, which instructions its clause may hold,
when the clause runs and what it may not do while it runs, and how it is
traced. The blocks are those of [DO](do.md), [LOOP](loop.md) and
[SELECT](select.md); the CATCH clauses that may come before the FINALLY are
[CATCH](catch.md)'s.

## Where it stands

r[instr.finally.form]
A FINALLY belongs to the innermost DO, LOOP or SELECT block that is open where
it stands, and a block has at most one. It comes after the instructions of the
block, and after its CATCH clauses when it has any, so it is the last clause
before the END. In a SELECT it follows the last WHEN or OTHERWISE and the
instructions of that branch. Like OTHERWISE, the keyword ends a clause of its
own, so an instruction may follow it on the same line without a semicolon, and
the FINALLY clause may be empty. The END of the block closes the FINALLY
clause with it: the END name and the error for a block without an END are
those of the block. A clause that starts with FINALLY and goes on with `=` or
`:` is an assignment or a label, as for any keyword
([the keyword rule](r:instr.index.keywords)).

```rexx
call try 'do; nop; finally; say 1; end'
call try 'do; nop; catch syntax; nop; finally say 1; end'
call try 'loop label lp i = 1 to 2; nop; finally; nop; end lp'
call try 'select; when 1 then nop; otherwise nop; finally; end'
call try 'select case 1; when 1 then nop; finally; nop; end'
call try 'do; finally; end'
call try 'finally = 6; say finally'
call try 'signal finally; finally: say 1'
call try 'do label a; nop; finally; nop; end b'
call try 'loop 2; nop; finally; nop'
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
do; nop; finally; say 1; end => ok
do; nop; catch syntax; nop; finally say 1; end => ok
loop label lp i = 1 to 2; nop; finally; nop; end lp => ok
select; when 1 then nop; otherwise nop; finally; end => ok
select case 1; when 1 then nop; finally; nop; end => ok
do; finally; end => ok
finally = 6; say finally => ok
signal finally; finally: say 1 => ok
do label a; nop; finally; nop; end b => 10.2
loop 2; nop; finally; nop => 14.5
```

r[instr.finally.errors]
A FINALLY with no DO, LOOP or SELECT open around it raises `SYNTAX 10.12`, one
that is the instruction of a THEN raises `10.13`, and one that is the
instruction of an ELSE raises `10.14`. A CATCH or a second FINALLY after the
FINALLY of a block raises `10.15` at that clause, naming the line of the
FINALLY. The FINALLY clause is part of its block for the other rules: a label
among its instructions raises `47.2`, in a SELECT as well, and a WHEN or an
OTHERWISE after the FINALLY of a SELECT belongs to no SELECT, so it raises
`9.1` or `9.2`. A SELECT whose FINALLY comes before any WHEN raises `7.1`.

```rexx
call try 'finally; nop'
call try 'do; if 1 then finally; end'
call try 'select; when 1 then finally; end'
call try 'do; if 1 then nop; else finally; end'
call try 'do; nop; finally; nop; catch syntax; end'
call try 'do; nop; finally; nop; finally; end'
call try 'do; nop; end; finally; nop'
call try 'do; nop; finally; l: nop; end'
call try 'select; when 1 then nop; finally; l: nop; end'
call try 'select; when 1 then nop; finally; when 2 then nop; end'
call try 'select; finally; nop; end'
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
finally; nop => 10.12
do; if 1 then finally; end => 10.13
select; when 1 then finally; end => 10.13
do; if 1 then nop; else finally; end => 10.14
do; nop; finally; nop; catch syntax; end => 10.15
do; nop; finally; nop; finally; end => 10.15
do; nop; end; finally; nop => 10.12
do; nop; finally; l: nop; end => 47.2
select; when 1 then nop; finally; l: nop; end => 47.2
select; when 1 then nop; finally; when 2 then nop; end => 9.1
select; finally; nop; end => 7.1
```

## What its clause may hold

r[instr.finally.static]
No instruction of a FINALLY clause may transfer control out of it, and one
that would raises `SYNTAX 99.951` where it stands, naming its keyword and the
line of the FINALLY. The rule covers every instruction between the FINALLY and
its END, inside the blocks and CATCH clauses nested there as well, and these
instructions break it: RETURN, EXIT, REPLY, SIGNAL to a label and SIGNAL
VALUE, RAISE with RETURN or EXIT, and FORWARD without CONTINUE. A LEAVE or an
ITERATE breaks it unless the block it selects is open inside the FINALLY
clause: one with no name selects the innermost repetitive loop, one with a
name the innermost block of that name ([the LEAVE
rule](r:instr.leave.target)), and the search ends at the FINALLY, so the loop
that owns the FINALLY is outside, and a LEAVE that would select no block at
all breaks the rule too. Where FINALLY clauses are nested, the line named is
that of the innermost one. SIGNAL ON and OFF, CALL, CALL ON, RAISE without
RETURN or EXIT, FORWARD CONTINUE and INTERPRET are allowed.

```rexx
call try 'do; nop; finally; return; end'
call try 'do; nop; finally; exit 1; end'
call try 'do; nop; finally; signal x; end; x: nop'
call try 'do; nop; finally; signal value "X"; end; x: nop'
call try 'do; nop; finally; raise user x return; end'
call try 'do; nop; finally; reply; end'
call try 'do; nop; finally; forward to (.nil); end'
call try 'do; nop; finally; do 2; if 1 then return; end; end'
call try 'loop 2; nop; finally; leave; end'
call try 'loop label l 2; nop; finally; iterate l; end'
call try 'do; nop; finally; leave; end'
call try 'do; nop; finally; leave zz; end'
call try 'do; nop; finally; loop 3; leave; end; end'
call try 'do; nop; finally; do label q; leave q; end; end'
call try 'do; nop; finally; do i = 1 to 2; leave i; end; end'
call try 'do; nop; finally; signal on syntax; call f; raise user x; end'
call try 'do; nop; finally; forward continue to (.nil); end'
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
do; nop; finally; return; end => 99.951
do; nop; finally; exit 1; end => 99.951
do; nop; finally; signal x; end; x: nop => 99.951
do; nop; finally; signal value "X"; end; x: nop => 99.951
do; nop; finally; raise user x return; end => 99.951
do; nop; finally; reply; end => 99.951
do; nop; finally; forward to (.nil); end => 99.951
do; nop; finally; do 2; if 1 then return; end; end => 99.951
loop 2; nop; finally; leave; end => 99.951
loop label l 2; nop; finally; iterate l; end => 99.951
do; nop; finally; leave; end => 99.951
do; nop; finally; leave zz; end => 99.951
do; nop; finally; loop 3; leave; end; end => ok
do; nop; finally; do label q; leave q; end; end => ok
do; nop; finally; do i = 1 to 2; leave i; end; end => ok
do; nop; finally; signal on syntax; call f; raise user x; end => ok
do; nop; finally; forward continue to (.nil); end => ok
```

r[instr.finally.forward]
A FORWARD without CONTINUE is refused when a block with a FINALLY holds it,
whether as one of its own instructions, in one of its CATCH clauses, or inside
a block nested in either. The FINALLY of such a block raises `SYNTAX 99.952`
where it stands, naming the line of the last such FORWARD before it. The
FINALLY is reached before any instruction of its own clause, so this error
comes before a `99.951` in that clause. A FORWARD before the block, or one with
CONTINUE, is no fault.

```rexx
call try 'do; forward to (.nil); finally; nop; end'
call try 'do; nop; catch syntax; do; forward; end; finally; end'
call try 'select; when 1 then forward; finally; end'
call try 'do; forward; finally; return; end'
call try 'forward to (.nil); do; nop; finally; nop; end'
call try 'do; forward continue to (.nil); finally; nop; end'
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
do; forward to (.nil); finally; nop; end => 99.952
do; nop; catch syntax; do; forward; end; finally; end => 99.952
select; when 1 then forward; finally; end => 99.952
do; forward; finally; return; end => 99.952
forward to (.nil); do; nop; finally; nop; end => ok
do; forward continue to (.nil); finally; nop; end => ok
```

r[instr.finally.read]
The errors of the rules above are found when the program is read, as [the rule for a
program that is read](r:lex.index.read-first) says, so no clause of the program
runs, and the exit code is that of the error. In the text of an INTERPRET they
are raised as `SYNTAX` conditions when the INTERPRET runs.

```rexx
say 'before'
do
  nop
finally
  return
end
```

```output rc=157
```

## When it runs

r[instr.finally.runs]
The FINALLY clause runs once each time control leaves its block, whatever the
route: the last instruction of the block or of a CATCH clause running into it,
a loop ending, after its last iteration or with none at all, a LEAVE or an
ITERATE of a loop outside the block, a RETURN, an EXIT, a SIGNAL, a trap
taking control, a condition that no CATCH clause of the block catches, the 7.3
of a SELECT whose WHEN expressions are all false, and the end of the program
that a condition no one traps brings. A loop's own iterations do not leave it,
so the clause of a loop runs once, after the last one.

```rexx
loop i = 1 to 3
  do
    if i = 2 then leave i
  finally
    say 'inner' i
  end
finally
  say 'loop' i
end
say 'after' i
do j = 1 to 0
  nop
finally
  say 'zero iterations' j
end
say f()
signal there
say 'not reached'
there:
do
  x = 1/0
finally
  say 'before the error report'
end
exit
f:
  do
    return 'the value'
  finally
    say 'leaving f'
  end
```

```output rc=214
inner 1
inner 2
loop 2
after 2
zero iterations 1
leaving f
the value
before the error report
```

r[instr.finally.resume]
While the clause runs, what was leaving the block waits, and when the clause
reaches its END that goes on as it would have without the clause: execution
continues after the END, a LEAVE, ITERATE, RETURN, EXIT or SIGNAL completes,
with the value its expression had, and a condition goes on to the next block
that has a CATCH or FINALLY clause, to a trap, or to the caller. The clause
does not see what is waiting, and the waiting values live until it is done
with them, whatever the clause does in the meantime. A SIGNAL sets `SIGL` to
its own line when it completes, so a call in the clause does not change what
the label sees.

```rexx
signal on syntax
loop i = 1 to 3
  do
    if i = 2 then iterate
    say 'body' i
  finally
    say 'clause' i
  end
end
do
  x = 'a' + 1
finally
  say 'clause before the trap'
end
say 'not reached'
syntax:
say 'trapped' condition('O')~code
```

```output
body 1
clause 1
clause 2
body 3
clause 3
clause before the trap
trapped 41.1
```

```rexx
do
  do
    signal there
  finally
    call r
  end
finally
  call r
end
exit
there:
say 'sigl' sigl
exit
r:
  return
```

```output
sigl 3
```

r[instr.finally.order]
The expression of a RETURN or an EXIT is evaluated before the clause runs.
Where control leaves several blocks at once, their FINALLY clauses run from
the innermost outward, and those of the blocks inside a block whose CATCH
clause catches a condition run before that CATCH clause. An EXIT in an
internal routine ends the program, so the FINALLY clauses of the blocks it
leaves in the routine and in each caller it ends run, from the routine
outward.

```rexx
say f()
do
  do
    x = 1/0
  finally
    say 'inner'
  end
catch syntax
  say 'caught'
finally
  say 'outer'
end
call r
say 'not reached'
exit
f:
  v = 1
  do
    return v
  finally
    v = 2
    say 'v is' v
  end
r:
  do
    call s
  finally
    say 'r'
  end
s:
  do
    exit 3
  finally
    say 's'
  end
```

```output rc=3
v is 2
1
inner
caught
outer
s
r
```

r[instr.finally.not-leaving]
Some transfers do not leave the block, and its clause does not run for them: a
CALL ON trap's handler, which returns into the block; a FORWARD with
CONTINUE, which returns to the clause after it; and a REPLY, after which the
method goes on with the block on another activity, where the clause runs when
the block ends.

```rexx
call on halt
do
  call raisesHalt
  say 'back in the block'
finally
  say 'the clause'
end
say .t~new~m
exit
halt:
  say 'handler'
  return
::routine raisesHalt
  raise halt
::class t
::method m
  do
    forward continue message 'n'
    say 'forwarded' result
  finally
    say 'the method clause'
  end
  return 'done'
::method n
  return 'n'
```

```output
handler
back in the block
the clause
forwarded n
the method clause
done
```

r[instr.finally.handlers]
When a failing clause leaves a block with pending CALL handlers, the FINALLY
clause is traced first. If a SIGNAL trap takes the condition, the first
executable clause of FINALLY runs before the handlers. The SIGNAL trap has
already been taken. An error from a handler can replace the held condition.
An internal handler's EXIT ends the program under [Deviation 190](r:cond.traps.deviation.190).
Without a SIGNAL transfer the handlers run before the first FINALLY
instruction. The failed clause is then the handler's caller in a traceback.

```rexx
call on notready
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'clause'
end
exit
notready:
  say 'handler' sigl
  return
```

```output rc=214
handler 3
clause
```

```rexx
call on notready name fromRoutine
signal on syntax
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'clause'
end
exit
syntax:
  say 'syntax' sigl rc condition('o')~code
  exit
::routine fromRoutine
  say 'routine'
  y = 1 + 'a'
```

```output rc=215
clause
routine
```

```rexx
call on notready
signal on syntax
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'clause'
end
exit
syntax:
  say 'syntax' sigl rc condition('o')~code
  return
notready:
  say 'handler' sigl
  y = 1 + 'a'
  return
```

```output rc=215
clause
handler 6
```

> If the ERROR handler fails before any EXIT, FINALLY starts with an error
> pending. The NOTREADY handler's EXIT then raises 98.953 on both interpreters.

```rexx
do
  call r
catch syntax
  say 'main caught' condition('o')~code
end
exit
::routine r
address system
call on notready name n
call on error name e
do
  'exit 3' || left(linein('no-such-file.txt'), 0)
  say 'not reached'
finally
  say 'fin'
end
return
n: say 'n'; exit 5
e: say 'e'; y = 1 + 'a'; return
```

```output
e
n
main caught 98.953
```

r[instr.finally.replace]
A condition raised in the clause, and not caught inside it, ends the clause:
what was waiting is discarded, and the new condition goes on from the block
in its place. A `SIGNAL ON` trap that took the waiting condition is off while
the instructions of the clause run, from when the `CALL ON` routines that run
as it starts have returned (`r[instr.finally.handlers]`), so the same kind of
condition in the clause is not trapped by it; a trap that the clause sets may
take a condition the clause raises. A RAISE without RETURN or EXIT in the clause
ends it as well, as RAISE does, and what was waiting is lost.

```rexx
say f()
signal on syntax
do
  x = 1/0
finally
  say 'cleanup'
  y = 'a' + 1
end
exit
f: procedure
  signal on syntax
  do
    return 'result'
  finally
    x = 1/0
  end
syntax:
  return 'error' rc 'instead of the result'
```

```output rc=215
error 42 instead of the result
cleanup
```

r[instr.finally.information]
The condition that the block is left for is not yet trapped while the clause
runs: `RC`, `SIGL` and `CONDITION()` are what they were before it was raised,
unless a CATCH clause of the block took it, and a trap that takes it once the
clause has run sets them then, with `SIGL` the line where it was raised.

```rexx
signal on syntax
rc = 'unset'
do
  x = 1/0
finally
  say 'in the clause:' rc '['condition('C')']'
end
syntax:
say 'trapped:' rc sigl condition('C')
```

```output
in the clause: unset []
trapped: 42 4 SYNTAX
```

r[instr.finally.frames]
The condition object of a condition that goes on from the block once the
clause has run describes the level that ran the block as it stood when the
condition was raised: the `StackFrame` of that level in `STACKFRAMES`, and its
line in `TRACEBACK`, name the clause the condition was raised in, or the clause
whose call or message it left, not the END of the block or a clause of the
FINALLY clause.

```rexx
signal on syntax
call r
exit
r:
do
  x = 1/0
finally
  say 'cleanup'
end
return
syntax:
  c = condition('o')
  do frame over c~stackframes
    say frame~line frame~traceline
  end
  do line over c~traceback
    say line
  end
  exit
```

```output
cleanup
6      6 *-*     x = 1/0
2      2 *-* call r
     6 *-*     x = 1/0
     2 *-* call r
```

```rexx
signal on syntax
m = .message~new(.t~new, 'bad')
do
  m~send
finally
  say 'cleanup'
end
exit
syntax:
  c = condition('o')
  do frame over c~stackframes
    if frame~line \== .nil then say frame~traceline
  end
  say c~traceback~lastItem
  exit
::class t
::method bad
  x = 1/0
```

```output
cleanup
    18 *-* x = 1/0
     4 *-*   m~send
     4 *-*   m~send
```

```rexx
signal on syntax
call r
exit
r:
do
  call sub
finally
  say 'cleanup'
end
return
syntax:
  c = condition('o')
  do frame over c~stackframes
    say frame~line frame~traceline
  end
  do line over c~traceback
    say line
  end
  exit
::routine sub
  x = 1/0
```

```output
cleanup
21     21 *-* x = 1/0
6      6 *-*     call sub
2      2 *-* call r
    21 *-* x = 1/0
     6 *-*     call sub
     2 *-* call r
```

## What it may not do while it runs

r[instr.finally.dynamic]
No instruction may leave a FINALLY clause that is running. The instructions
that would, which translation cannot see in the clause, raise `SYNTAX 98.953`
where they run, naming their keyword and the line of the FINALLY: a RETURN, an
EXIT, a SIGNAL to a label or SIGNAL VALUE, or a RAISE with RETURN or EXIT, run
by an INTERPRET in the clause or typed at an interactive pause in it, and an
EXIT or a RAISE with EXIT in an internal routine that the clause calls, at any
depth, which includes the routine running off the end of the program. The
error is a condition raised there, so the FINALLY clauses of blocks between
the instruction and the running clause run first. A RETURN from an internal
routine, a RAISE with RETURN in one, and an EXIT of an external routine or a
method leave nothing, and a LEAVE or ITERATE run by an INTERPRET never leaves
the INTERPRET. A RAISE without RETURN or EXIT in an internal routine the
clause calls ends the program as an untrapped RAISE does.

```rexx
call try 'interpret "return"'
call try 'interpret "exit"'
call try 'interpret "signal value ''THERE''"'
call try 'interpret "raise user x return"'
call try 'call leaves'
call try 'call deeper'
call try 'x = leaves()'
call try 'call returns'
call try 'call raisesReturn'
call try 'interpret "do; return; finally; say ''inner clause''; end"'
exit
try:
  do
    do
      nop
    finally
      interpret arg(1)
      say arg(1) '=> ok'
    end
  catch syntax
    say arg(1) '=>' condition('O')~code
  end
  return
there:
leaves: exit
deeper: call leaves; return
returns: return 1
raisesReturn: raise user x return
```

```output
interpret "return" => 98.953
interpret "exit" => 98.953
interpret "signal value 'THERE'" => 98.953
interpret "raise user x return" => 98.953
call leaves => 98.953
call deeper => 98.953
x = leaves() => 98.953
call returns => ok
call raisesReturn => ok
inner clause
interpret "do; return; finally; say 'inner clause'; end" => 98.953
```

## Tracing

r[instr.finally.trace]
The FINALLY clause is traced once, when control reaches it, at the
indentation of its block, and its instructions one level deeper; the END of
the block is traced when the clause reaches it. A loop traces its END after
each iteration and its header once more for the test that ends it, as without
the clause, and then the FINALLY. In interactive tracing, the program does not
pause after the FINALLY itself, only after the instructions of its clause.
The FINALLY clause is traced before pending handlers run. When a SIGNAL
trap takes the condition, the first instruction is traced and executed
before the handler runs (see [pending handlers](r:instr.finally.handlers)).

```rexx
.traceoutput~destination(.output)
trace r
loop i = 1 to 2
  nop
finally
  say 'f'
end
```

```output
     3 *-* loop i = 1 to 2
       >K>   "TO" => "2"
     4 *-*   nop
     7 *-* end
     3 *-* loop i = 1 to 2
       >>>     "1"
       >>>     "2"
     4 *-*   nop
     7 *-* end
     3 *-* loop i = 1 to 2
       >>>     "2"
       >>>     "3"
     5 *-* finally
     6 *-*   say 'f'
       >>>     "f"
f
     7 *-* end
```

> The handler runs after the inner FINALLY clause is traced, and the CATCH
> clause of the outer block takes the condition afterwards.

```rexx
.traceoutput~destination(.output)
call on notready
trace r
do
  do
    x = linein('no-such-file.txt') || (1/0)
  finally
    say 'fin'
  end
catch syntax
  say 'caught'
end
exit
notready: say 'h'; return
```

```output
     4 *-* do
     5 *-*   do
     6 *-*     x = linein('no-such-file.txt') || (1/0)
     7 *-*   finally
    14 *-*       notready:
    14 *-*       say 'h';
       >>>         "h"
h
    14 *-*       return
     8 *-*     say 'fin'
       >>>       "fin"
fin
     9 *-*   end
    10 *-* catch syntax
    11 *-*   say 'caught'
       >>>     "caught"
caught
    12 *-* end
    13 *-* exit
```

> With a `SIGNAL ON SYNTAX` trap, the handler runs after the first FINALLY instruction.

```rexx
.traceoutput~destination(.output)
call on notready
signal on syntax
trace r
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'fin'
end
exit
syntax: say 'sig'; exit
notready: say 'h'; return
```

```output
     5 *-* do
     6 *-*   x = linein('no-such-file.txt') || (1/0)
     7 *-* finally
     8 *-*   say 'fin'
       >>>     "fin"
fin
    12 *-*     notready:
    12 *-*     say 'h';
       >>>       "h"
h
    12 *-*     return
     9 *-* end
    11 *-* syntax:
    11 *-* say 'sig';
       >>>   "sig"
sig
    11 *-* exit
```

## Deviations

r[instr.finally.deviation.187]
A SYNTAX error that a RAISE SYNTAX with no RETURN raises in an internal routine
or an INTERPRET, and the SYNTAX error that an untrapped HALT or NOMETHOD becomes
when a RAISE with no RETURN raises it there, each keeps a level in its traceback
for each internal routine and INTERPRET it leaves, whether or not the blocks it
leaves there have a FINALLY clause: its position is the line of the RAISE, and
its traceback starts there and shows each clause at the indentation of its block
([Deviation 187](../deviations.md)). Where the error leaves a DO, LOOP or SELECT
block with a FINALLY clause in those internal routines and INTERPRET text,
ooRexx drops the levels below the level of the outermost such block, so that the
position and the first line of the traceback are the clause of that level in the
block, and shows a clause inside such a block at the indentation of the
outermost such block around it.

```rexx
do
  call r
catch c = syntax
  do line over c~traceback
    say line
  end
end
exit
r:
  do
    raise halt
  finally
    nop
  end
```

```output
    11 *-*       raise halt
     2 *-*   call r
```

> The level of the internal routine that raises the HALT, and that of the
> INTERPRET text that raises the NOMETHOD, stay in the position and the
> traceback. ooRexx gives the positions 20 and 29 and drops the first line of
> each traceback.

```rexx
do
  call r
catch c = syntax
  say 'position' c~position
  do line over c~traceback
    say line
  end
end
do
  call q
catch c = syntax
  say 'position' c~position
  do line over c~traceback
    say line
  end
end
exit
r:
  do
    call s
  finally
    nop
  end
  return
s:
  raise halt
q:
  do
    interpret 'raise nomethod'
  finally
    nop
  end
  return
```

```output
position 26
    26 *-*         raise halt
    20 *-*       call s
     2 *-*   call r
position 29
    29 *-*       raise nomethod
    29 *-*       interpret 'raise nomethod'
    10 *-*   call q
```

```rexx
do
  call r
catch c = syntax
  say 'position' c~position
  do line over c~traceback
    say line
  end
end
do
  call q
catch c = syntax
  say 'position' c~position
  do line over c~traceback
    say line
  end
end
exit
r:
  do
    call s
  finally
    nop
  end
  return
s:
  raise syntax 41.1 array('a')
q:
  do
    interpret "raise syntax 41.1 array('a')"
  finally
    nop
  end
  return
```

```output
position 26
    26 *-*         raise syntax 41.1 array('a')
    20 *-*       call s
     2 *-*   call r
position 29
    29 *-*       raise syntax 41.1 array('a')
    29 *-*       interpret "raise syntax 41.1 array('a')"
    10 *-*   call q
```

> A SYNTAX error that a RAISE raises keeps the same levels. ooRexx gives the
> positions 20 and 29, drops the first line of each traceback, and shows the
> `CALL` and the `INTERPRET` one level less indented.

r[instr.finally.deviation.188]
A RETURN, EXIT or SIGNAL typed at an interactive pause in a block with a
FINALLY clause leaves the block as the same instruction in the program does,
so the FINALLY clause is traced when it starts, before its instructions
([Deviation 188](../deviations.md)). ooRexx runs the clause in that case
without tracing the FINALLY clause itself after a typed RETURN or SIGNAL, and
without tracing any of it after a typed EXIT. The standard output and exit
code are the same on both.

```rexx
.debuginput~destination(.in~new(.array~of('', 'return')))
.traceoutput~destination(.show~new)
trace ?r
do
  say 'body'
finally
  say 'clause'
end
exit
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
     4 *-* do
<notice>
     5 *-*   say 'body'
       >>>     "body"
body
     6 *-* finally
     7 *-*   say 'clause'
       >>>     "clause"
clause
     8 *-* end
```

r[instr.finally.deviation.194]
An untrapped error in a pending handler replaces the condition held by
FINALLY ([pending handlers](r:instr.finally.handlers)). Earlier ooRexx
releases dropped the handler's error ([Deviation 194](../deviations.md)).
Both interpreters now print `clause` and `r` and end with error 41.1.

```rexx
call on notready name r
signal on novalue
do
  x = linein('no-such-file.txt') || zzq
finally
  say 'clause'
end
exit
novalue: say 'novalue' sigl; exit
::routine r
  say 'r'
  y = 1 + 'a'
```

```output rc=215
clause
r
```

r[instr.finally.deviation.200]
An EXIT in a `CALL ON` handler that a clause of the block owes leaves the
block as an EXIT in the clause would, so the FINALLY clause runs, after the
handlers still to be called for the clause where the program, `::ROUTINE` or
method goes on to call them
([`r[cond.traps.call.exit]`](r:cond.traps.call.exit)), and the EXIT completes
when it reaches its END, with the value of the last EXIT that ran: the first
example below ends with code 5. Where one of those handlers raises an error
that the activation does not take, the FINALLY clause runs before the error
goes on to the caller, or ends the program in the main program,
([`r[cond.traps.call.exit.syntax]`](r:cond.traps.call.exit.syntax)), as the
second example shows. Where no handler is still to be called, ooRexx does the
same. Where one is, it calls the rest from the FINALLY clause as it starts, as
for a condition that leaves the block
([the handlers rule](r:instr.finally.handlers)), so an EXIT in one raises
`SYNTAX 98.953` and an error one raises ends the FINALLY clause before its
first instruction: for the first example it prints `e` and `n` and ends with
error 98.953, and for the second it prints `e`, `n` and `main caught 41.1`. In
an internal routine, or where the whole block is in the text of an INTERPRET,
the rest are not called, and the FINALLY clause runs before the EXIT ends the
program, as the third and fourth examples show; ooRexx calls the rest there
too, as the FINALLY clause starts, and ends with error 98.953
([Deviation 200](../deviations.md)). Where the block is around the INTERPRET
clause, the rest are not called and the FINALLY clause runs, on both.

```rexx
address system
call on notready name n
call on error name e
do
  'exit 3' || left(linein('no-such-file.txt'), 0)
  say 'not reached'
finally
  say 'fin'
end
say 'after'
exit
n: say 'n'; exit 5
e: say 'e'; exit 6
```

```output rc=5
e
n
fin
```

```rexx
do
  call r
catch syntax
  say 'main caught' condition('o')~code
end
exit
::routine r
address system
call on notready name n
call on error name e
do
  'exit 3' || left(linein('no-such-file.txt'), 0)
  say 'not reached'
finally
  say 'fin'
end
return
n: say 'n'; y = 1 + 'a'; return
e: say 'e'; exit 5
```

```output
e
n
fin
main caught 41.1
```

```rexx
call r
say 'not reached'
exit
r:
  address system
  call on notready name n
  call on error name e
  do
    'exit 3' || left(linein('no-such-file.txt'), 0)
    say 'not reached'
  finally
    say 'fin'
  end
  return
n: say 'n'; exit 5
e: say 'e'; exit 6
```

```output rc=6
e
fin
```

```rexx
address system
interpret "call on notready name n; call on error name e;",
  "do; 'exit 3' || left(linein('no-such-file.txt'), 0); say 'not reached';",
  "finally; say 'fin'; end; say 'after'"
say 'not reached'
exit
n: say 'n'; exit 5
e: say 'e'; exit 6
```

```output rc=6
e
fin
```

> The last EXIT result is also returned from a method after its FINALLY runs.

```rexx
say .worker~new~run
exit
::class worker
::method run
address system
call on notready name n
call on error name e
do
  'exit 3' || left(linein('no-such-file.txt'), 0)
  say 'not reached'
finally
  say 'fin'
end
say 'after'
exit
n: say 'n'; exit 5
e: say 'e'; exit 6
```

```output
e
n
fin
5
```

r[instr.finally.deviation.209]
When a pending CALL handler runs as a separate routine from a FINALLY clause
and raises HALT or USER, an enclosing SIGNAL trap takes the new condition at
once. Its SIGL names the clause that called the handler. At r13929 ooRexx
executes one more cleanup clause before taking that trap. r13934 still does
so for a CALL first queued inside FINALLY. A CALL already queued before the
original SIGNAL instead waits through FINALLY on r13934 and runs after the
first clause at the original SIGNAL label ([Deviation 209](../deviations.md)).

```rexx
call on notready name r
signal on syntax
signal on halt
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'clause'
end
exit
syntax:
  say 'syntax' sigl rc
  exit
halt:
  say 'halt' sigl condition('c')
  say 'next' 1/0
  exit
::routine r
  say 'r'
  raise halt
```

```output rc=214
clause
r
halt 7 HALT
```

> Here the NOTREADY call is first queued inside FINALLY. On both upstream
> revisions the second cleanup marker is printed and SIGL is 9.

```rexx
call on notready name pending
signal on syntax name original
signal on user test name fresh
do
 x=1/0
finally
 say 'cleanup-1'
 x=linein('absent.file')
 say 'cleanup-2'
end
exit 12
original:
 say 'original-first' condition('c') sigl
 say 'original-second'
 exit 13
fresh:
 say 'new-trap' condition('c') sigl
 exit 14
::routine pending
 say 'handler' condition('c') sigl
 raise user test
```

```output rc=14
cleanup-1
handler  SIGL
new-trap USER TEST 8
```
