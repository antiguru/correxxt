---
element: "Condition traps"
kind: concept
ansi: "8.2.4, 8.4.1"
rexxref: "Conditions and Condition Traps > Action Taken when a Condition Is Trapped"
deviations: [64, 75, 104, 190, 195, 198]
---

# Condition traps

A trap is the setting that tells the interpreter what to do when a condition
is raised, and there is one for each condition. A SIGNAL trap moves control
to a label as SIGNAL does and abandons the clause that raised the condition.
A CALL trap lets the clause finish and then calls a routine, which returns to
the clause after it. This page specifies which trap answers a condition, what
each kind of trap does, the state that keeps a CALL trap from calling itself,
and the code that a trap reaches. What the program learns about the condition
is on [the information page](information.md), and the syntax that sets a trap
is on the pages of [SIGNAL](../instructions/signal.md) and
[CALL](../instructions/call.md).

## Which trap answers

r[cond.traps.choice]
When a condition is raised, the trap of that condition answers it if its state
is `ON` or `DELAY`. When it is `OFF`, the ANY trap answers instead if its
state is `ON` or `DELAY`. When neither is on, the condition is
[untrapped](r:cond.index.untrapped), except that the FAILURE of a command then
goes to the ERROR trap, as [the fallback rule](r:cond.error.fallback) says. A
trap that answers a condition changes only its own state, so every other trap,
ANY included, stays as it was. The two kinds of trap are equal in this: a CALL
trap for the condition wins over a SIGNAL trap for ANY, and a SIGNAL trap for
the condition wins over a CALL trap for ANY. A condition that the ANY trap
catches is still itself: `CONDITION('C')` answers its own name, and the
default label or routine of an ANY trap is `ANY`. A condition whose own trap
was switched off explicitly does not keep ANY from answering. A CALL trap for
ANY answers only the conditions that CALL can trap, and a SIGNAL trap for ANY
answers all of them. A user condition is answered by the trap of its own name,
and the ANY trap catches the user conditions that have none.

```rexx
call on any name a
call on user foo name f
signal on novalue name nv
call r1
call r2
call r3
x = undefinedvar
exit
r1: raise user foo return
r2: raise user bar return
r3: raise halt return
a: say 'a' condition('c'); return
f: say 'f' condition('c'); return
nv: say 'nv' condition('c')
```

```output
f USER FOO
a USER BAR
a HALT
nv NOVALUE
```

```rexx
signal on any name a
call on user foo name f
call r1
call r2
exit
r1: raise user foo return
r2: raise user bar return
f: say 'f' condition('c'); return
a: say 'a' condition('c')
```

```output
f USER FOO
a USER BAR
```

```rexx
address system
call on any name a
x = undefinedvar
say 'ignored'
signal on any
signal off novalue
y = undefinedvar2
any: say 'any' condition('c') condition('s')
signal on any name other
z = 'a' + 'b'
other: say 'other' condition('c')
exit
a: say 'a' condition('c'); return
```

```output
ignored
any NOVALUE OFF
other SYNTAX
```

r[cond.traps.replace]
A trap has one setting at a time, and the latest SIGNAL ON, SIGNAL OFF, CALL
ON or CALL OFF for its condition is that setting: the state, the kind (SIGNAL
or CALL) and the name come from that instruction alone. A CALL ON and a
SIGNAL ON for the same condition therefore do not coexist, whichever came
first, and an ON with no NAME has the default name, not the name of an
earlier ON. The traps of other conditions are not touched.

```rexx
address system
call on error name viaCall
signal on error name viaSignal
'exit 1'
say 'not reached'
viaSignal: say 'viaSignal' condition('i')
call on error name viaCall
'exit 2'
say 'after 2'
call on error name other
call on error
'exit 3'
say 'after 3'
call off error
'exit 4'
say 'after 4'
exit
viaCall: say 'viaCall' rc condition('i'); return
other: say 'other'; return
error: say 'error' rc; return
```

```output
viaSignal SIGNAL
viaCall 2 CALL
after 2
error 3
after 3
after 4
```

r[cond.traps.catch]
While a block with CATCH clauses runs, a condition raised in it is settled
before the levels it is raised in end. A trap that an internal routine below
the block set itself, in that routine or in a routine it calls, answers first.
Otherwise the CATCH clauses of the running blocks are tried, innermost first,
in the level that raised the condition and in the levels that called it
through internal routines and INTERPRET, and the first that matches catches it
([the CATCH rule](r:instr.catch.precedence)). The traps of the level whose
block is running yield to the CATCH, whether they were set before the block or
inside it, and so does a trap an internal routine only inherited. Only when no
CATCH matches does a trap answer as [the choice rule](r:cond.traps.choice)
says, or the condition goes on as an untrapped one. A condition that leaves a
method or an external routine, as a SYNTAX error does, is settled in the same
way in the caller, after the method or routine has ended. A CALL trap that a
CATCH overrides is not called, and its state does not change. Where a RAISE in
an internal routine or an INTERPRET ends in the SYNTAX error of an untrapped
HALT or NOMETHOD, the error is raised at the clause of the program, routine or
method that led to it: the CATCH clauses of the blocks open there catch it,
and those of the internal routines and INTERPRET text it leaves do not
([the covers rule](r:instr.catch.covers)).

```rexx
call on notready name nr
signal on syntax
do
  call r
  say 'back'
catch syntax
  say 'caught at' sigl
end
do
  x = linein('/nonexistent/file')
  say 'not reached'
catch notready
  say 'caught notready'
end
x = linein('/nonexistent/file')
do
  signal on syntax name inside
  x = 1/0
catch syntax
  say 'caught over the trap set inside'
end
do
  call own
  say 'back from own'
catch syntax
  say 'not reached'
end
do
  .t~new~bad
catch syntax
  say 'from the method at' sigl
end
exit
r:
  x = 1/0
own:
  signal on syntax name owntrap
  x = 1/0
owntrap: say 'own trap'
  return
nr: say 'call trap'
  return
inside: say 'inside trap'
syntax: say 'syntax trap'
::class t
::method bad
  return 1/0
```

```output
caught at 4
caught notready
call trap
caught over the trap set inside
own trap
back from own
from the method at 29
```

## SIGNAL traps

r[cond.traps.signal]
When a SIGNAL trap answers a condition, the clause that raised it ends at
once, so that an assignment is not made, and a command whose string was being
evaluated is not sent. A command whose return code raised ERROR or FAILURE has
already run, and `RC` holds its return code. The state of the trap becomes
`OFF`, the condition is recorded as [the information
page](r:cond.information.record) says, and control goes to the label of the
trap as [SIGNAL](r:instr.signal.label) goes to a label, ending the open DO,
LOOP, SELECT and IF constructs of the routine as [that
rule](r:instr.signal.ends) says. The label is the one that the NAME option
gave, and the name of the condition when there was none. The trap is `OFF`
at the label, so a second condition of the same kind that the code there
raises is not trapped unless that code switches the trap on again or an ANY
trap is `ON`, which the answer did not change.

```rexx
signal on syntax
do i = 1 to 3
  say 'loop' i
  if i = 2 then x = 1 + 'a'
end
say 'not reached'
exit
syntax:
say 'trapped' i symbol('x') sigl rc condition('s')
x = 1 + 'b'
say 'not reached either'
```

```output rc=215
loop 1
loop 2
trapped 2 LIT 4 41 OFF
```

```rexx
address system
signal on error name e
'echo sent; exit 3'
say 'not reached'
e: say 'e' rc
signal on novalue name n
'echo' unsetvar
say 'not reached'
n: say 'n' condition('d')
```

```output
sent
e 3
n UNSETVAR
```

```rexx
signal on syntax name s
signal on any name a
x = 1 + 'a'
s: say 's' condition('c') condition('s')
y = 1 + 'b'
say 'not reached'
a: say 'a' condition('c') condition('s')
```

```output
s SYNTAX OFF
a SYNTAX OFF
```

r[cond.traps.signal.call]
When the clause that a SIGNAL trap ends also raised a condition that a [CALL
trap](r:cond.traps.call) answered, the routine of that trap is called before
control goes to the label, from that clause: `SIGL` there is its line, and the
traceback of a condition that the routine raises and that nothing takes ends
with that clause, as the routine's caller, at its indentation. The SIGNAL
trap is still `ON` while the routine runs, so an internal routine starts with
it `ON` as [the scope rule](r:cond.traps.scope) says, and a condition that the
routine raises and does not take itself reaches the trap as one that the clause
raised: the trap answers that condition in place of the first. The trap
becomes `OFF`, and `SIGL` and `RC` are set, when control goes to the label
after the routine has returned, so the routine sees the `RC` that was there
before the clause, and the label sees the line of the clause and the `RC` of
the condition, whatever the routine set. An EXIT in the routine, where it is
an internal routine, ends the program as any other EXIT does
([Deviation 190](r:cond.traps.deviation.190)).
Where the clause leaves a block that
has a FINALLY clause, the routine is called from that FINALLY clause instead,
as [the FINALLY page](r:instr.finally.handlers) says, and the trap is `ON`
there too until the routine has returned. The clause may be one of the text of
an INTERPRET: the routine is then called from the INTERPRET clause, whose line
`SIGL` has, before control goes to the label, as the last example shows. Where
a CATCH or FINALLY clause takes the condition of such a clause instead, the
routine runs where that clause starts, as for a clause written directly
([Deviation 191](r:instr.interpret.deviation.191)). The first example writes
the traceback lines that the error report gives.

```rexx
.traceoutput~destination(.echoes~new)
call on notready
signal on novalue
do
  do
    x = linein('no-such-file.txt') || zz
  end
end
exit
novalue:
  say 'not reached'
notready:
  say 'handler' sigl
  y = 1/0
::class echoes
::method unknown
  use arg name, args
  if pos('*-*', args[1]) > 0 then .output~lineout(args[1])
```

```output rc=214
handler 6
    14 *-*       y = 1/0
     6 *-*     x = linein('no-such-file.txt') || zz
```

```rexx
call on notready
signal on syntax
x = linein('no-such-file.txt') || (1/0)
say 'not reached'
exit
syntax:
  say 'syntax' sigl rc condition('o')~position
  return
notready:
  say 'handler' sigl
  n = twice(2)
  say 'sigl now' sigl
  y = 1 + 'a'
  say 'not reached either'
  return
twice: return arg(1) * 2
```

```output
handler 3
sigl now 11
syntax 13 41 13
syntax 3 42 3
```

```rexx
call on notready name fromRoutine
signal on syntax
x = linein('no-such-file.txt') || (1/0)
say 'not reached'
exit
syntax:
  say 'syntax' sigl rc condition('o')~position
  exit
::routine fromRoutine
  say 'routine'
  y = 1 + 'a'
  say 'not reached either'
```

```output
routine
syntax 3 41 11
```

```rexx
call on notready
signal on syntax
rc = 'before'
x = linein('no-such-file.txt') || (1/0)
exit
syntax:
  say 'label' rc
  exit
notready:
  say 'handler' rc
  return
```

```output
handler before
label 42
```

```rexx
call on notready
signal on syntax
interpret "x = linein('no-such-file.txt') || (1/0)"
say 'not reached'
exit
syntax:
  say 'syntax' sigl rc
  exit
notready:
  say 'handler' sigl
  return
```

```output
handler 3
syntax 3 42
```

r[cond.traps.signal.label]
The label of a SIGNAL trap is looked for when the condition is raised, not
when the trap is switched on. When there is no such label among the labels of
the code that holds the trap, the trap, which is already `OFF`, raises `SYNTAX
16.1` at the same clause, and a SYNTAX trap that is `ON` catches that error
as any other. A routine or a method looks among its own labels, so a name
that is a label of the main program only is no label there.

```rexx
signal on syntax name e
signal on novalue name nolabel
x = undefinedvar
say 'not reached'
exit
e: say condition('o')~code sigl condition('c')
```

```output
16.1 3 SYNTAX
```

```rexx
signal on syntax name lbl
call r
exit
lbl: say 'main lbl' condition('o')~code sigl
::routine r
  signal on syntax name lbl
  x = 1 + 'a'
```

```output
main lbl 16.1 2
```

```rexx
say 'before'
signal on syntax name nolabel
x = 1 + 'a'
```

```output rc=240
before
```

## CALL traps

r[cond.traps.call]
When a CALL trap answers a condition, the clause that raised it finishes
first, so that a command has run and an assignment has been made. The state of
the trap becomes `DELAY`, the condition is recorded, and a routine is called
before the next clause starts. The next clause is the one after it in the same
place, so the call is made inside a DO, a SELECT or an IF that holds the
clause, and between the clauses of the text of an INTERPRET. When the clause
that raised the condition ends the program, as an EXIT in the main program or
the last clause does, the routine of the trap is called before the program
ends. When it is the RETURN of a routine, the routine of the trap is called
after the value of the RETURN is computed and before the caller goes on, and
it sees the variables of the routine that returned. The caller then goes on
with the clause after the CALL, or with the rest of the expression of the
clause that invoked the routine as a function. What an EXIT inside an internal
routine does with a pending CALL trap is
[a Deviation](r:cond.traps.deviation.104). The routine is the one
that [CALL](r:instr.call.search) finds for the name of the trap, which is the
name of the condition when there was no NAME. It gets one argument, the
[condition object](r:cond.information.argument). The call does not change
`RESULT`, and what the routine returns is dropped. When the routine returns,
the trap is `ON` again, and the clause after the one that raised the condition
runs. When the routine is an internal routine, `SIGL` is set as
[a CALL](r:instr.call.sigl) sets it, to the line of the clause that raised the
condition, which for a RETURN or an EXIT is that clause itself and not the
CALL. A routine without PROCEDURE shares the variables of the caller, `RC`
among them. When the routine is a `::ROUTINE`, a built-in function or an
external routine, `SIGL` is not set, and it keeps the value it had.

```rexx
address system
call on error name h
say 'start'
if rc = 'RC' then
  'exit 3'
say 'after if' rc sigl
call one
'exit 4'
say 'result' result
do 2
  select
    when rc = 4 then 'exit 5'
    otherwise nop
  end
  say 'in loop' rc
end
interpret "'exit 6'; say 'in text' rc; say 'text end'"
say 'after interpret'
exit
one: return 'kept'
h: say 'handler' arg() arg(1)~class condition('c') condition('i'),
    condition('s') rc sigl
  return 'dropped'
```

```output
start
handler 1 The Directory class ERROR CALL DELAY 3 5
after if 3 5
handler 1 The Directory class ERROR CALL DELAY 4 8
result kept
handler 1 The Directory class ERROR CALL DELAY 5 12
in loop 5
in loop 5
handler 1 The Directory class ERROR CALL DELAY 6 17
in text 6
text end
after interpret
```

```rexx
call on notready name h
say 'start' sigl
call sub
say 'main after' sigl result
exit
sub:
  say 'in sub'
  return '[' || linein() || ']'
h: say 'h' sigl condition('s')
  return
```

```output
start SIGL
in sub
h 8 DELAY
main after 8 []
```

```rexx
call on notready name h
x = f() g()
say 'after' sigl x
exit
f: return '[' || linein() || ']'
g: say 'g'; return 'G'
h: say 'h' sigl condition('s')
  return
```

```output
h 5 DELAY
g
after 2 [] G
```

```rexx
call on notready name h
exit linein()
h: say 'h' sigl condition('s')
  return
```

```output
h 2 DELAY
```

```rexx
address system
call on error name h
say 'before' sigl
'exit 3'
say 'after' sigl
exit
::routine h
  say 'in h' sigl
```

```output
before SIGL
in h SIGL
after SIGL
```

```rexx
address system
call on error name length
say 'before' sigl
'exit 3'
say 'after' sigl
```

```output
before SIGL
after SIGL
```

r[cond.traps.call.exit]
One clause can raise conditions that several CALL traps answer, and their
routines are called one after the other, in the order the conditions were
raised. An EXIT in one of them that is an internal routine ends the program,
or the `::ROUTINE` or method that the clause is in, as an EXIT there would.
Where the clause is one of the program itself, of a `::ROUTINE` or of a
method, the routines still to be called for it are called first, and then it
ends with the value of the last EXIT that ran, or with none where that EXIT
had none. The trap whose routine exited stays `DELAY` while they run, so it
answers nothing more. Where the clause is one of an internal routine or of the
text of an INTERPRET, the routines still to be called for it are not called,
as the second and third examples show. A clause of a `::ROUTINE` that the
text of an INTERPRET calls is a clause of that routine, not of the text, so
the routines still to be called for it are called, as the fourth example
shows.

```rexx
address system
call on notready name n
call on error name e
'exit 3' || left(linein('no-such-file.txt'), 0)
say 'not reached'
exit
n: say 'n' condition('c'); exit 5
e: say 'e' condition('c') rc
  x = linein('no-such-file.txt')
  say 'e again'
  return
```

```output rc=5
n NOTREADY
e ERROR 3
e again
```

```rexx
address system
call on notready name n
call on error name e
call sub
say 'not reached'
exit
sub: 'exit 3' || left(linein('no-such-file.txt'), 0)
  return
n: say 'n'; exit 5
e: say 'e'; return
```

```output rc=5
n
```

```rexx
address system
call on notready name n
call on error name e
interpret "'exit 3' || left(linein('no-such-file.txt'), 0)"
say 'not reached'
exit
n: say 'n'; exit 5
e: say 'e'; return
```

```output rc=5
n
```

```rexx
interpret 'call r; say "interp after" result'
say 'main after' result
exit
::routine r
address system
call on notready name n
call on error name e
'exit 3' || left(linein('no-such-file.txt'), 0)
say 'not reached'
return 1
n: say 'n'; exit 5
e: say 'e'; exit 6
```

```output
n
e
interp after 6
main after 6
```

r[cond.traps.call.exit.syntax]
After an EXIT that [the rule above](r:cond.traps.call.exit) lets stand, a
SYNTAX error that one of the routines still to be called raises is answered
first by the traps of that routine, as any error is, and an internal routine
has the traps it inherited from the activation the EXIT ended among them. An
error that none of them takes reaches that activation, and so does a RAISE
SYNTAX with EXIT in an internal routine, which is raised at the level of the
activation, not in the routine ([the RAISE rule](r:instr.raise.exit)). A
SIGNAL ON trap of that activation then takes the error and drops it, so that
the EXIT stands. Where that activation has no such trap, nothing else of it
takes the error, not even a CATCH there: the error goes on to the caller of
the `::ROUTINE` or method, whose traps take it as any error that leaves a
routine, and where the activation is the program itself it ends the program as
an untrapped error. The three examples below show these three cases.

```rexx
address system
call on notready name n
call on error name e
signal on syntax
'exit 3' || left(linein('no-such-file.txt'), 0)
say 'not reached'
exit
syntax: say 'syntax' rc; exit 7
n: say 'n'; exit 5
e: say 'e'; raise syntax 41.1; return
```

```output rc=5
n
e
```

```rexx
address system
call on notready name n
call on error name e
do
  'exit 3' || left(linein('no-such-file.txt'), 0)
  say 'not reached'
catch syntax
  say 'caught' condition('o')~code
end
exit
n: say 'n'; exit 5
e: say 'e'; x = 1 + 'a'; return
```

```output rc=215
n
e
```

```rexx
do
  call r
  say 'main after' result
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
catch syntax
  say 'r caught'
end
return 1
n: say 'n'; exit 5
e: say 'e'; y = 1 + 'a'; return
```

```output
n
e
main caught 41.1
```

r[cond.traps.call.state]
A handler that a CALL trap calls is a routine like any other, so the changes
it makes to the states of the traps are undone when it returns: a CALL OFF in
it does not leave the trap `OFF`, and a CALL ON with another name does not
change the name. While it runs, the state of the trap that called it is
`DELAY`, as [CONDITION](r:bif.condition.status) shows. A handler that an error
leaves, where a `SIGNAL ON` trap or a CATCH clause of an activation the
error reaches takes it, has stopped running too, and the trap that called it is `ON` again
([Deviation 198](r:cond.traps.deviation.198)). Where the trap that takes the
error is the handler's own, the program goes on inside the handler, and the
trap stays `DELAY` for as long as it does.

```rexx
n = 0
call on user foo name h
call r
call r
call r
exit
r: raise user foo return
h: n = n + 1
  say 'h' n condition('s')
  if n = 1 then call off user foo
  if n = 2 then call on user foo name h2
  say 'leaving' condition('s')
  return
h2: say 'not called'
  return
```

```output
h 1 DELAY
leaving OFF
h 2 DELAY
leaving ON
h 3 DELAY
leaving DELAY
```

r[cond.traps.call.label]
When the routine of a CALL trap is not found, the call is an ordinary CALL of
a name that is no routine, and raises `SYNTAX 43.1` after the clause that
raised the condition has finished.

```rexx
call on error name nohandlerxyz
address system 'exit 3'
```

```output rc=213
```

## The delayed state

r[cond.traps.delay]
While the state of a CALL trap is `DELAY`, a condition that is raised for it
again does not call the routine. ERROR and FAILURE raised again are ignored
from the moment the first is raised, so of two in one clause only the first
calls the routine. NOTREADY raised again is ignored while the routine runs,
and one raised in the same clause as an earlier one, before the routine has
been called, is held like any other. Every other condition that is raised is held, and the held ones are
answered in the order raised when the state of the trap changes. A CALL OFF
or SIGNAL OFF for the condition drops them. A CALL ON or SIGNAL ON for the
condition answers them at the end of that instruction, with the trap that the
instruction set. When the routine returns, the CALL trap answers them by
calling the routine again. A SIGNAL trap is never `DELAY`.
Differences in the delivery of held conditions are
[Deviation 75](r:cond.traps.deviation.75).

```rexx
call on notready name report
total = readValue('first') + readValue('second')
say 'total' total
exit
readValue: raise notready description (arg(1)) return 1
report: say condition('c') condition('d'); return
```

```output
NOTREADY first
NOTREADY second
total 2
```

```rexx
address system
call on error name h
'exit 3'
say 'main' rc
exit
h: say 'enter h' rc
  'exit 4'
  say 'in h after' rc condition('s')
  return
```

```output
enter h 3
in h after 4 DELAY
main 4
```

```rexx
n = 0
call on notready name h
x = linein()
say 'main after' n
x = linein()
say 'main after' n
exit
h: n = n + 1
  say 'enter h' n condition('s')
  y = linein()
  say 'leave h' n
  return
```

```output
enter h 1 DELAY
leave h 1
main after 1
enter h 2 DELAY
leave h 2
main after 2
```

```rexx
call on notready name h
n = 0
z = linein('/nonexistent-dir/a') || linein('/nonexistent-dir/b')
say 'main after' n
exit
h: n = n + 1
  say 'h' n condition('d')
  return
```

```output
h 1 /nonexistent-dir/a
h 2 /nonexistent-dir/b
main after 2
```

```rexx
call on user foo name h
call r
say 'main after'
exit
r: raise user foo description 'first' return
h: say 'enter h' condition('d') condition('s')
  if condition('d') = 'first' then do
    call r2
    say 'held, before off'
    call off user foo
    say 'after off' condition('s')
  end
  say 'leave h' condition('d')
  return
r2: raise user foo description 'second' return
```

```output
enter h first DELAY
held, before off
after off OFF
leave h first
main after
```

## Where a trap reaches

r[cond.traps.scope]
The states of the traps belong to the code that runs, which is the main
program, a routine, a method or an internal routine, and each starts with
states of its own. An internal routine, which a CALL or a function call
reaches by its label, starts with a copy of the states of its caller, names,
kinds and `DELAY` included, and what it does to the copy is not seen by the
caller after it returns. A `::ROUTINE`, a method and a routine made from
other source text start with every trap `OFF`. The text of an
[INTERPRET](r:instr.interpret.scope) runs in the code that holds it and
shares its states, so a trap that the text switches on stays on after it.
Because an internal routine has a copy, a SIGNAL trap that answers a
condition in it jumps to a label of the code that holds the routine, and a
RETURN there returns from the routine, as [the SIGNAL
rule](r:instr.signal.routine) says.

```rexx
signal on syntax name h
call sub
say 'after call'
call psub
say 'after psub'
exit
sub:
  say 'in sub'
  x = 1 + 'a'
  say 'not reached'
  return
psub: procedure
  say 'in psub'
  x = 1 + 'a'
  return
h: say 'h' condition('s') sigl
  return
```

```output
in sub
h OFF 9
after call
in psub
h OFF 14
after psub
```

```rexx
address system
call on error name h
call inner
'exit 1'
say 'main 1' rc
call ext
say 'main 2'
say .o~new~go
say .routine~new('x', "'exit 7'; return 'made done'")~call
interpret "call off error; 'exit 2'; say 'in interpret'"
'exit 3'
say 'main 3'
call on error name h
interpret "'exit 4'"
exit
inner: procedure
  call off error
  'exit 9'
  say 'inner off'
  return
h: say 'h' rc condition('s'); return
::routine ext
  'exit 5'
  say 'ext done' condition('s')
::class o
::method go
  'exit 6'
  return 'method done'
```

```output
inner off
h 1 DELAY
main 1 1
ext done 
main 2
method done
made done
in interpret
main 3
h 4 DELAY
```

## Deviations

r[cond.traps.deviation.64]
When the CALL that a CALL trap makes fails, and a SYNTAX trap is `ON` in the
code that holds the CALL trap, that trap answers the SYNTAX condition at once,
before the next clause runs, and `SIGL` is the line of the clause that raised
the condition. The CALL fails when the routine is not found, which is `SYNTAX
43.1`, and when a SYNTAX error leaves the routine. In ooRexx the next clause
runs first, and `SIGL` is its line.

```rexx
address system
signal on syntax name s
call on error name nohandlerxyz
'exit 3'
say 'next clause'
exit
s: say 'syntax trap' condition('o')~code sigl
```

```output
syntax trap 43.1 4
```

```rexx
address system
signal on syntax name s
call on error name ext
'exit 3'
say 'next clause'
exit
s: say 's' condition('o')~code sigl condition('o')~position
::routine ext
  say 'ext'
  x = 1 + 'a'
```

```output
ext
s 41.1 4 10
```

r[cond.traps.deviation.75]
A condition that is raised for a CALL trap in the `DELAY` state, from a
routine that the handler calls, is held and answered as [the delay
rule](r:cond.traps.delay) says: the handler is called again when it returns,
or at once when a CALL ON or a SIGNAL ON for the condition runs, and several
such conditions are answered one after the other in the order raised. ooRexx
can resume the caller for another clause before it delivers a held USER
condition, and issuing SIGNAL ON inside a handler can leave a held condition
undelivered. An explicit ERROR raised again by its own handler can call the
ooRexx handler again. Where the handler calls a `::routine` that raises a
USER or HALT condition again with RAISE, or an internal routine that does so
with RAISE ... RETURN, ooRexx drops it, so its handler is called once where the
correxxt one is called again each time the routine returns; below, ooRexx
prints `handler 1`, `handler end 1` and `after 1`. ERROR, FAILURE and NOTREADY
raised that way are ignored by both, as the rule above says.

```rexx
call on user foo name h
call r
say 'main after'
exit
r: raise user foo description 'first' return
h: say 'enter h' condition('d') condition('s')
  if condition('d') = 'first' then call r2
  say 'leave h' condition('d')
  return
r2: raise user foo description 'second' return
```

```output
enter h first DELAY
leave h first
enter h second DELAY
leave h second
main after
```

```rexx
call on user foo name h
call r
say 'main after'
exit
r: raise user foo description 'first' return
h: say 'enter h' condition('d') condition('s')
  if condition('d') = 'first' then do
    call r2
    say 'held, before on'
    call on user foo name h
    say 'after on'
  end
  say 'leave h' condition('d')
  return
r2: raise user foo description 'second' return
```

```output
enter h first DELAY
held, before on
enter h second DELAY
leave h second
after on
leave h first
main after
```

```rexx
call on user foo name h
call r
say 'main after'
exit
r: raise user foo description 'first' return
h: say 'enter h' condition('d') condition('s')
  if condition('d') = 'first' then do
    call r2
    say 'held, before signal on'
    signal on user foo name sg
    say 'not reached'
  end
  say 'leave h' condition('d')
  return
sg: say 'sg' condition('d') condition('i') condition('s')
  return
r2: raise user foo description 'second' return
```

```output
enter h first DELAY
held, before signal on
sg second SIGNAL OFF
main after
```

```rexx
call on user foo name h
call r 'first'
say 'main after'
exit
r: raise user foo description (arg(1)) return
h: say 'enter h' condition('d')
  if condition('d') = 'first' then do
    call r 'second'
    call r 'third'
  end
  say 'leave h' condition('d')
  return
```

```output
enter h first
leave h first
enter h second
leave h second
enter h third
leave h third
main after
```

```rexx
n = 0
call on user x
call r
say 'after' n
exit
x:
  n = n + 1
  say 'handler' n
  if n < 3 then call r
  say 'handler end' n
  return
::routine r
  raise user x
```

```output
handler 1
handler end 1
handler 2
handler end 2
handler 3
handler end 3
after 3
```

r[cond.traps.deviation.104]
When an EXIT inside an internal routine ends the program while a CALL trap is
pending, the routine of the trap is called before the program ends, as for an
EXIT in the main program, and it sees the variables of the routine that holds
the EXIT, with `SIGL` the line of the EXIT. The same holds for an EXIT in the
text of an INTERPRET in the main program, in an internal routine or in a
`::ROUTINE`, where the EXIT ends the routine and the trap is the routine's own;
an EXIT among the `::ROUTINE`'s own clauses calls the trap in ooRexx too.
ooRexx ends the program, or the routine, without calling it, and in the second,
third and fourth examples prints nothing from the handler.

```rexx
call on notready name h
say 'start'
call r
say 'not reached'
exit
r: procedure
  exit linein('spec-cond-traps-nofile-xq7.tmp')
h: say 'handler' condition('c')
  return
```

```output
start
handler NOTREADY
```

```rexx
call on user c1 name h1
interpret "exit raiser()"
exit
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  return
```

```output rc=5
h1 2
```

```rexx
call on user c1 name h1
call r
say 'not reached'
exit
r:
  interpret "exit raiser()"
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  return
```

```output rc=5
h1 6
```

```rexx
call r
say 'after' result
exit
::routine r
  call on user c1 name h1
  interpret "exit raiser()"
  say 'not reached'
  exit
raiser:
  raise user c1 return 5
h1:
  say 'h1' sigl
  return
```

```output
h1 6
after 5
```

r[cond.traps.deviation.190]
When a clause raised a condition that a `SIGNAL ON` trap takes and one that a
`CALL ON` trap answered with an internal routine, an EXIT in that routine, in
an internal routine it calls, or at a label that a trap of the routine moves
control to, ends the program as an EXIT does anywhere else
([`r[cond.traps.signal.call]`](r:cond.traps.signal.call)). Where the clause
leaves no block with a FINALLY clause, control does not reach the label of the
SIGNAL trap. Where it leaves a block that has a FINALLY clause, the routine is
called from that clause, and the EXIT raises `SYNTAX 98.953` there
([the FINALLY page](r:instr.finally.dynamic)), which a trap may take as any
other error. ooRexx ignores the EXIT in both cases: the routine ends, and
control goes on to the label of the SIGNAL trap with the condition the clause
raised, without running the FINALLY clause where there is one. In the first
example ooRexx prints `syntax 3 42`, and in the second `handler` and
`syntax 4 42.3` only ([Deviation 190](../deviations.md)). Where the trap's
routine is a `::routine` or an external routine, an EXIT in it ends only that
routine, as an EXIT of an external routine does anywhere, and control goes on
as if the routine had returned; the third example prints the same on both.

```rexx
call on notready
signal on syntax
x = linein('no-such-file.txt') || (1/0)
say 'not reached'
exit
syntax:
  say 'syntax' sigl rc
  exit
notready:
  say 'handler'
  exit 3
```

```output rc=3
handler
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
  say 'syntax' sigl condition('o')~code
  return
notready:
  say 'handler'
  exit 3
```

```output
handler
syntax 14 98.953
clause
syntax 4 42.3
```

```rexx
call on notready name r
signal on syntax
do
  x = linein('no-such-file.txt') || (1/0)
finally
  say 'clause'
end
exit
syntax:
  say 'syntax' sigl rc
  exit 7
::routine r
  say 'r'
  exit 5
```

```output rc=7
r
clause
syntax 4 42
```

r[cond.traps.deviation.195]
A SYNTAX condition that a `SIGNAL ON SYNTAX` trap answered is answered once
([`r[cond.traps.signal]`](r:cond.traps.signal)). Where an internal `CALL ON`
handler without PROCEDURE was left by that trap, so that its CALL trap stays
`DELAY`, and the program later goes back to the clause, which raises the same
condition for the CALL trap and a SYNTAX condition again, ooRexx answers that
second SYNTAX condition again at the next EXIT, with the same `SIGL` and code
([Deviation 195](../deviations.md)). Below, ooRexx goes on to print
`syntax 3 5 42 42.3` and `end 3`.

```rexx
call on notready name r
signal on syntax
n = 0
again:
if n < 2 then x = linein('no-such-file.txt') || (1/0)
say 'end' n
exit
syntax: n = n + 1; c = condition('o')
  say 'syntax' n sigl rc c~code
  if n > 3 then exit 9
  signal on syntax; signal again
r:
  say 'r'
  y = 1 + 'a'
  return
```

```output
r
syntax 1 14 41 41.1
syntax 2 5 42 42.3
end 2
```

r[cond.traps.deviation.198]
When an error leaves a `CALL ON` handler and a `SIGNAL ON` trap or a CATCH
clause of an activation the error reaches takes it, the handler has stopped
running, and
the CALL trap is `ON` again
([`r[cond.traps.call.state]`](r:cond.traps.call.state)): a condition raised
for it later calls the routine again. ooRexx keeps the trap `DELAY` after such
a handler, so it calls the routine no more until a CALL ON or CALL OFF for the
condition; for the first example below it prints `r`, `syntax 1 5 41 41.1`,
`syntax 2 5 42 42.3` and `end 2` ([Deviation 198](../deviations.md)). Where a
CATCH clause around the clause takes the error, ooRexx also drops the error
itself and goes on as if the handler had returned, so for the second example
it prints `r`, `pass 1`, `pass 2` and `end`.

```rexx
call on notready name r
signal on syntax
n = 0
again:
if n < 2 then x = linein('no-such-file.txt') || (1/0)
say 'end' n
exit
syntax:
  n = n + 1
  c = condition('o')
  say 'syntax' n sigl rc c~code
  signal on syntax
  signal again
r: procedure
  say 'r'
  y = 1 + 'a'
  return
```

```output
r
syntax 1 5 41 41.1
r
syntax 2 5 41 41.1
end 2
```

```rexx
call on notready name r
do i = 1 to 2
  do
    x = linein('no-such-file.txt')
    say 'pass' i
  catch syntax
    say 'caught' i condition('o')~code
  end
end
say 'end'
exit
r: procedure
  say 'r'
  y = 1 + 'a'
  return
```

```output
r
caught 1 41.1
r
caught 2 41.1
end
```
