---
element: "Halt and program end"
kind: concept
rexxref: "Concurrency; Builtin Classes > Fundamental Classes > Message Class > halt; Objects and Classes > Object Destruction and Uninitialization"
deviations: [10, 12, 21, 162, 237, 245, 246, 294]
---

# Halt and program end

This page specifies three things that reach an activity from outside its own
clauses: a HALT that another activity or the host asks for, the end of the
main program while other activities still run, and the message `UNINIT` that
the interpreter sends to an object that nothing can reach any more. The
condition HALT itself, its traps and what an untrapped one does are on [the
HALT page](r:cond.halt.raise); [the `halt` method](r:class.message.halt) of
`Message` owns what the method checks and answers; the status of the command
is [the invocation rule](r:env.invocation.status), and when `UNINIT` is sent,
and to what, is [the rule of the invocation page](r:env.invocation.uninit).
This page says where in a program with several activities each of these
lands, and what the others do meanwhile.

The examples force the order of what they print, as
[the chapter](index.md) says. An example that has to show that a wait was not
ended by a HALT cannot rely on a program having reached the wait before it
sends the HALT: each such waiter tells the program that it is about to wait
while it evaluates the clause that waits, by a call of a built-in method in
the last clause of the method that marks it, so that no clause boundary is
left between the mark and the wait, and a HALT is taken only at a clause
boundary.

## HALT sent to an activity

r[conc.halt.sent]
[`halt`](r:class.message.halt) of a message that another activity runs is the
way a program raises HALT in an activity other than its own. The condition is
raised in that activity, at a clause boundary, in the call that the activity
is running then: the method that the message names, or any method or
`::ROUTINE` that method has called and that is still running. Only a trap of
that call can answer it as HALT ([the scope rule](r:cond.traps.scope)). A call
that has no trap for it leaves it untrapped, and it becomes the SYNTAX error
`4.1` there ([the rule](r:cond.halt.untrapped)), which goes up to the callers
as any SYNTAX error does ([the rule](r:cond.information.propagate)): the HALT
trap of a caller is not taken, a SYNTAX trap of a caller is, with no
description, and an error that no call traps ends the message with `4.1`
([`hasError`](r:class.message.haserror)). A trap in the running call itself
sees HALT with the description that `halt` was given. Which clause of the
target is the first to see a HALT that is sent while the target runs is not
specified (Deviation
22). [Deviation 14](r:conc.locks.deviation.14) names a case in which correxxt
takes such a HALT only when another activity's nested wait has ended.

```rexx
g = .gate~new
m1 = g~start('own')
m2 = g~start('caller', 'halt')
m3 = g~start('caller', 'syntax')
g~allBusy
say 'halts answered:' m1~halt('one') m2~halt('two') m3~halt('three')
say m1~result
m2~wait
say m2~hasError m2~errorCondition~code m2~errorCondition~condition
say m3~result
::class gate
::method init
  expose busy
  busy = 0
::method mark unguarded
  expose busy
  busy += 1
::method allBusy unguarded
  expose busy
  guard on when busy = 3
::method own unguarded
  expose busy
  signal on halt
  busy += 1
  do forever
    nop
  end
halt:
  return 'the call that ran took' condition('c') '['condition('d')']'
::method caller unguarded
  use arg kind
  if kind = 'halt' then signal on halt name stopped
  else signal on syntax name stopped
  self~spin
  return 'not reached'
stopped:
  return 'the caller took' condition('c') '['condition('d')']'
::method spin unguarded
  self~mark
  do forever
    nop
  end
```

```output
halts answered: 1 1 1
the call that ran took HALT [one]
1 4.1 SYNTAX
the caller took SYNTAX []
```

> **Note.** The first message loops in the method that traps HALT, so it sees
> HALT and the description `one`. The other two loop in a method that has no
> trap, called by a method that has one: the first of them traps HALT, which
> the `4.1` that the loop's method leaves is not, so its message ends with the
> error; the second traps SYNTAX and takes it, and `CONDITION('D')` is empty.
> Each counts itself in before the loop, and the program sends the HALTs when
> all three have.

r[conc.halt.pending]
A HALT that `halt` sends does not end a wait of the activity that runs the
message for the lock of an object that a guarded method or `GUARD ON` asks for,
or for the [result](r:class.message.result) or the
[end](r:class.message.wait) of a message. The activity goes on only when what
it waits for has happened, and takes the HALT at the first clause boundary
after the one that waited. `halt` answers 1 meanwhile and the message is not
completed. The clause that waited is finished when the HALT is taken: a
variable that it assigns has the answer of the wait. The other waits that a
signal's HALT ends, it ends in the same way ([the
rule](r:conc.halt.pending.deviation.10)).

```rexx
box = .box~new
box~mx~acquire
m = .array~new
do name over .array~of('byResult', 'byEnd')
  m~append(box~start(name))
end
box~allWaiting
say 'all wait:' states(m)
say 'halts answered:' halts(m)
call syssleep 0.3
say 'after the halts:' states(m)
box~finish
say m[1]~result
say m[2]~result
::routine states
  use arg m
  r = ''
  do x over m
    r = r x~completed
  end
  return r~strip
::routine halts
  use arg m
  r = ''
  do i = 1 to m~items
    r = r m[i]~halt(i)
  end
  return r~strip
::class box
::method init
  expose up fin ev mx marks helper
  up = .false
  fin = .false
  ev = .EventSemaphore~new
  mx = .MutexSemaphore~new
  marks = .array~new
  helper = .message~new(self, 'slow')
  helper~start
::method arm unguarded
  expose marks
  use arg name, seconds
  return seconds + 0 * marks~append(name)
::method idle unguarded
  expose marks
  return marks~append('guard') = 0
::method peer unguarded
  expose marks helper
  use arg name
  return .array~of(helper, marks~append(name))~at(1)
::method allWaiting unguarded
  expose marks
  do until marks~items = 2
    call syssleep 0.01
  end
::method open unguarded
  expose up
  up = .true
::method finish unguarded
  expose fin
  fin = .true
::method ev unguarded
  expose ev
  return ev
::method mx unguarded
  expose mx
  return mx
::method slow unguarded
  expose fin
  guard on when fin
  return 'slow done'
::method byGuard unguarded
  expose up
  signal on halt
  guard on when up | self~idle
  return 'not reached'
halt:
  return 'guard wait ended, then' condition('d')
::method byEvent unguarded
  expose ev
  signal on halt
  got = ev~wait(self~arm('event', 60))
  return 'not reached'
halt:
  return 'event wait answered' got 'then' condition('d')
::method byMutex unguarded
  expose mx
  signal on halt
  got = mx~acquire(self~arm('mutex', 60))
  return 'not reached'
halt:
  return 'acquire answered' got 'then' condition('d')
::method byResult unguarded
  signal on halt
  got = self~peer('result')~result
  return 'not reached'
halt:
  return 'result answered' got 'then' condition('d')
::method byEnd unguarded
  signal on halt
  self~peer('end')~wait
  return 'not reached'
halt:
  return 'the end wait ended, then' condition('d')
::method bySleep unguarded
  signal on halt
  call syssleep self~arm('sleep', 1)
  return 'not reached'
halt:
  return 'the sleep ended, then' condition('d')
```

```output
all wait: 0 0
halts answered: 1 1
after the halts: 0 0
result answered slow done then 1
the end wait ended, then 2
```

```rexx
box = .box~new
m1 = box~start('holder')
box~holding
m2 = box~start('byLock')
box~allWaiting
say 'halt answers' m2~halt('stop')
call syssleep 0.3
say 'while the lock is held: completed' m2~completed
box~ev~post
say m1~result
say m2~result
::class box
::method init
  expose held marks ev
  held = .false
  marks = .array~new
  ev = .EventSemaphore~new
::method ev unguarded
  expose ev
  return ev
::method arm unguarded
  expose marks
  return marks~append('lock')
::method holding unguarded
  expose held
  guard off when held
::method allWaiting unguarded
  expose marks
  do until marks~items = 1
    call syssleep 0.01
  end
::method holder
  expose held ev
  held = .true
  ev~wait
  return 'the holder ended'
::method byLock unguarded
  return self~locked(self~arm)
::method locked
  signal on halt
  return 'not reached'
halt:
  return 'the guarded method took' condition('c') 'then' condition('d')
```

```output
halt answers 1
while the lock is held: completed 0
the holder ended
the guarded method took HALT then stop
```

> **Note.** The first example starts two messages that wait for the result
> and for the end of a message that is itself waiting for the program. The
> clause that waits also marks the message: the receiver of `result` and `wait`
> comes from a method whose only clause after `expose` and `use arg` is a
> `RETURN` that appends the mark to an array. No clause boundary is left between
> the mark and the wait, so the program knows that each message is in its
> waiting clause when it sends the HALTs. The 0.3 seconds are a window in which
> a wait that a HALT ended would show. In the second example a guarded method
> holds the lock of the object while it waits for a post. The message asks for
> the same lock by sending a guarded method, whose argument carries the mark, so
> that the HALT is sent while the message waits for the lock. It is taken in the
> guarded method, after its first clause, `signal on halt`, after the program
> has let the holder go.

r[conc.halt.pending.deviation.10]
A HALT that `halt` sends to the message an activity runs ends that activity's
wait for a `GUARD ... WHEN` condition, for the post of an `EventSemaphore`, for
a `MutexSemaphore`, in `SysWaitEventSem`, `SysRequestMutexSem`, `SysSleep`,
`SysWait`, `SysGetKey` or a `SysFileCopy` from or to a named pipe, or for a
command, as a HALT that a signal asks for does ([the
rule](r:conc.halt.deviation.10)): the clause that waited finishes with the
answers that rule gives, RC is `-4` after the command, and the activity takes
the HALT at once. It ends a LINEIN, CHARIN, CHARS or LINES waiting for input of
a named pipe, the standard input or another transient stream in the same way
([the LINEIN rule](r:bif.linein.transient), [the CHARIN
rule](r:bif.charin.transient), [the CHARS rule](r:bif.chars.transient)). The
first such wait that the activity begins in the call it was running then, after
the HALT was asked for and before it takes it, ends at once in the same way.
Unlike a signal's, this HALT ends the command too: the process that ADDRESS
started and every process that descends from it are interrupted with SIGINT, as
Ctrl-C at a terminal interrupts them. A command that ignores or handles SIGINT
runs on, and so does one that a shell started with `&`, since the shell has it
ignore SIGINT; the activity waits for none of them. On Windows the process and
its descendants that share the interpreter's console are terminated, those
started with `start /b` among them, but not a program that `start` gave a
console of its own. ooRexx ends none of these waits for a message's HALT: the
activity goes on waiting until its condition holds, the post or the release
comes, the time is up or the command ends, and then takes the HALT (Deviation
10).

```rexx
box = .box~new
box~mx~acquire
m = .array~new
do name over .array~of('byGuard', 'byEvent', 'byMutex', 'byResult', 'byEnd', 'bySleep')
  m~append(box~start(name))
end
box~allWaiting
say 'all wait:' states(m)
say 'halts answered:' halts(m)
call syssleep 0.3
say 'after the halts:' states(m)
box~open
say m[1]~result
box~ev~post
say m[2]~result
box~mx~release
say m[3]~result
box~finish
say m[4]~result
say m[5]~result
say m[6]~result
::routine states
  use arg m
  r = ''
  do x over m
    r = r x~completed
  end
  return r~strip
::routine halts
  use arg m
  r = ''
  do i = 1 to m~items
    r = r m[i]~halt(i)
  end
  return r~strip
::class box
::method init
  expose up fin ev mx marks helper
  up = .false
  fin = .false
  ev = .EventSemaphore~new
  mx = .MutexSemaphore~new
  marks = .array~new
  helper = .message~new(self, 'slow')
  helper~start
::method arm unguarded
  expose marks
  use arg name, seconds
  return seconds + 0 * marks~append(name)
::method idle unguarded
  expose marks
  return marks~append('guard') = 0
::method peer unguarded
  expose marks helper
  use arg name
  return .array~of(helper, marks~append(name))~at(1)
::method allWaiting unguarded
  expose marks
  do until marks~items = 6
    call syssleep 0.01
  end
::method open unguarded
  expose up
  up = .true
::method finish unguarded
  expose fin
  fin = .true
::method ev unguarded
  expose ev
  return ev
::method mx unguarded
  expose mx
  return mx
::method slow unguarded
  expose fin
  guard on when fin
  return 'slow done'
::method byGuard unguarded
  expose up
  signal on halt
  guard on when up | self~idle
  return 'not reached'
halt:
  return 'guard wait ended, then' condition('d')
::method byEvent unguarded
  expose ev
  signal on halt
  got = ev~wait(self~arm('event', 60))
  return 'not reached'
halt:
  return 'event wait answered' got 'then' condition('d')
::method byMutex unguarded
  expose mx
  signal on halt
  got = mx~acquire(self~arm('mutex', 60))
  return 'not reached'
halt:
  return 'acquire answered' got 'then' condition('d')
::method byResult unguarded
  signal on halt
  got = self~peer('result')~result
  return 'not reached'
halt:
  return 'result answered' got 'then' condition('d')
::method byEnd unguarded
  signal on halt
  self~peer('end')~wait
  return 'not reached'
halt:
  return 'the end wait ended, then' condition('d')
::method bySleep unguarded
  signal on halt
  call syssleep self~arm('sleep', 1)
  return 'not reached'
halt:
  return 'the sleep ended, then' condition('d')
```

```output
all wait: 0 0 0 0 0 0
halts answered: 1 1 1 1 1 1
after the halts: 1 1 1 0 0 1
guard wait ended, then 1
event wait answered 0 then 2
acquire answered 0 then 3
result answered slow done then 4
the end wait ended, then 5
the sleep ended, then 6
```

```rexx
stem = SysTempFileName('conc-halt-????')
up = stem'.up'; go = stem'.go'; late = stem'.late'
m = .runner~new~start('work', up, go, late)
do until SysFileExists(up)
  call syssleep 0.01
end
say 'halt answers' m~halt('stop')
call syssleep 0.3
say 'while the command runs: completed' m~completed
call lineout go, 'now'
call lineout go
say m~result
call syssleep 0.3
say 'the command went on:' SysFileExists(late)
do file over .array~of(up, go, late)
  call SysFileDelete file
end
::class runner
::method work unguarded
  use arg up, go, late
  signal on halt
  script = 'touch' up '; while [ ! -e' go ']; do sleep 0.01; done; touch' late
  address system "sh -c '"script"'; touch" late
  return 'not reached'
halt:
  return 'the command ended with rc' rc', then' condition('d')
```

```output
halt answers 1
while the command runs: completed 1
the command ended with rc -4, then stop
the command went on: 0
```

```rexx
stem = SysTempFileName('conc-halt-????')
up = stem'.up'; go = stem'.go'; late = stem'.late'
script = 'touch' up '; while [ ! -e' go ']; do sleep 0.01; done; touch' late
wait = 'while [ ! -e' go ']; do sleep 0.01; done'
call try 'ignores SIGINT', "trap '' INT;" script
call try 'in the background', '(' script ') &' wait
exit
try:
  parse arg name, command
  m = .runner~new~start('work', command)
  do until SysFileExists(up)
    call syssleep 0.01
  end
  answer = m~halt
  call syssleep 0.3
  say name': completed' m~completed
  call lineout go, 'now'
  call lineout go
  do 1000 until SysFileExists(late)
    call syssleep 0.01
  end
  say m~result', the command went on:' SysFileExists(late)
  do file over .array~of(up, go, late)
    call SysFileDelete file
  end
  return
::class runner
::method work unguarded
  use arg command
  signal on halt
  address system command
  return 'not reached'
halt:
  return 'rc' rc
```

```output
ignores SIGINT: completed 1
rc -4, the command went on: 1
in the background: completed 1
rc -4, the command went on: 1
```

> **Note.** The first example starts six messages that each wait in a
> different way: for a condition, for the post of an event, for the mutex, for
> the result of a message, for the end of a message and in `SysSleep` for a
> second. They are marked as in the first example of the rule before, and the
> program holds the mutex. The 0.3 seconds end before the second of the sleep
> does, so that only a wait that the HALT ended shows as completed. The second
> example makes the command say that it has started by creating a file, so
> that the HALT is sent while the command runs. The program then creates the
> file that the command waits for, and a command that had gone on would create
> the third. The commands of the last example do, the first since it ignores
> SIGINT, the second since it runs in the background of the shell.

r[conc.halt.pending.interpret]
Where the clause that waited is an INTERPRET clause and the wait is in its
expression, the first clause boundary after it is the INTERPRET clause's own
end: the clauses of its text run first, and so do the `CALL ON` handlers that
those clauses' conditions call, and the HALT is taken after them. A `SIGNAL ON
HALT` trap sees the INTERPRET clause's line in `SIGL`; a `CALL ON HALT` handler
runs where [its rule](r:cond.halt.call) says.

```rexx
w = .worker~new
m = w~start('run')
w~waiting
say 'halt answered' m~halt('stop')
w~release
say m~result
::class worker
::method init
  expose marks sem
  marks = .queue~new
  sem = .eventSemaphore~new
::method waiting unguarded
  expose marks
  do while marks~isEmpty
    call syssleep 0.01
  end
::method release unguarded
  expose sem
  sem~post
::method run unguarded
  expose marks sem
  call on notready name hand
  signal on halt
  interpret 'x =' left(marks~append('w') sem~wait, 0) "linein('no-such-file'); say 'in'"
  say 'after'
  return 'ended'
halt: return 'halt at' sigl condition('d')
hand: say 'handler' condition('c'); return
```

```output
halt answered 1
handler NOTREADY
in
halt at 24 stop
```

r[conc.halt.pending.handlers]
Where the clause that waited also raised conditions whose `CALL ON` traps call
internal routines, those routines run first, whether a condition was raised
before the wait or after it, and the HALT is taken after them, at the end of
the clause, in the activation that ran it. A `SIGNAL ON HALT` trap sees the
clause's line in `SIGL`, and with no trap the HALT becomes `SYNTAX 4.1` at
that clause once the routines have run. A HALT that the host's halt exit asks
for at the end of the clause is raised as the first such routine starts
instead, as [the HALT page](r:cond.halt.raise.handlers) says. A halt that a
signal asks for while CHAROUT, LINEOUT, LINEIN or a method of `.OUTPUT` or
`.INPUT` waits on the standard output or input is not one of these: its HALT
comes ahead of the routines, as [CHAROUT](r:bif.charout.std.halt) and
[LINEIN](r:bif.linein.stdin.halt) say.

```rexx
w = .worker~new
m = w~start('run')
w~waiting
say 'halt answered' m~halt('stop')
w~release
say m~result
::class worker
::method init
  expose marks sem
  marks = .queue~new
  sem = .eventSemaphore~new
::method waiting unguarded
  expose marks
  do while marks~isEmpty
    call syssleep 0.01
  end
::method release unguarded
  expose sem
  sem~post
::method run unguarded
  expose marks sem
  call on notready name hand
  signal on halt
  x = linein('no-such-file') left(marks~append('w') sem~wait, 0)
  say 'after'
  return 'ended'
halt: return 'halt at' sigl condition('d')
hand: say 'handler' condition('c') sigl; return
```

```output
halt answered 1
handler NOTREADY 24
halt at 24 stop
```

```rexx
w = .worker~new
m = w~start('run')
w~waiting
say 'halt answered' m~halt('stop')
w~release
say m~result
::class worker
::method init
  expose marks sem
  marks = .queue~new
  sem = .eventSemaphore~new
::method waiting unguarded
  expose marks
  do while marks~isEmpty
    call syssleep 0.01
  end
::method release unguarded
  expose sem
  sem~post
::method run unguarded
  expose marks sem
  call on notready name hand
  x = left(marks~append('w') sem~wait, 0) linein('no-such-file')
  say 'after'
  return 'ended'
halt: return 'halt at' sigl condition('d')
hand: say 'handler' condition('c') sigl; return
```

```output rc=252
halt answered 1
handler NOTREADY 23
```

r[conc.halt.reply]
A message whose method has replied has ended ([the result
rule](r:conc.activities.result)), and a HALT sent to it does not reach the
rest of the method, which runs on as an activity that no message object
stands for: `halt` answers 1, and the continuation goes on without a HALT,
whether it is running or waiting. For a message that was started, [the rule
of `halt`](r:class.message.halt) says that nothing happens; for one that
`send` ran, that rule raises the HALT in the activity that sent it. A HALT
that the host asks for does reach a continuation ([the next
section](r:conc.halt.signal)).

```rexx
t = .t~new
m = t~start('work')
say 'reply:' m~result
t~parked
say 'halt answers' m~halt('stop')
t~release
t~await
say t~log
::class t
::method init
  expose go done parked log
  go = .false
  done = .false
  parked = .false
  log = ''
::method note unguarded
  expose parked
  parked = .true
  return .false
::method parked unguarded
  expose parked
  guard on when parked
::method release unguarded
  expose go
  go = .true
::method await unguarded
  expose done
  guard on when done
::method log unguarded
  expose log
  return log
::method work unguarded
  expose go done log
  signal on halt
  reply 'replied'
  guard on when go | self~note
  log = 'the continuation went on'
  done = .true
  return
halt:
  log = 'the continuation was halted'
  done = .true
```

```output
reply: replied
halt answers 1
the continuation went on
```

## HALT from the host

r[conc.halt.signal]
A request for HALT that the host makes, which [the HALT
page](r:cond.halt.raise) leaves to the host, goes to every activity that is
running or waiting when it is made, the main program's included and the rest
of a method that has replied too; an activity that begins after the request
is not halted by it. Each takes it at a clause boundary of the call it is
running, as [the rule above](r:conc.halt.sent) says, with no description.
On Linux, SIGINT and SIGTERM make this request, and a program can send one to
itself with a command: `kill` of the shell's parent, which is the
interpreter. Deviation 10 says
how the waits of the activities are treated.

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
g = .gate~new
a = g~start('spin', 'first')
b = g~start('spin', 'second')
g~allBusy
signal on halt
address system 'kill -INT $PPID'
do forever
  nop
end
halt:
say 'main took' condition('c') '['condition('d')']'
say a~result
say b~result
say g~start('late')~result
::class gate
::method init
  expose busy
  busy = 0
::method allBusy unguarded
  expose busy
  guard on when busy = 2
::method spin unguarded
  expose busy
  use arg name
  signal on halt
  busy += 1
  do forever
    nop
  end
halt:
  return name 'took' condition('c') '['condition('d')']'
::method late unguarded
  signal on halt
  do 1000
    nop
  end
  return 'a message started after the request ran on'
halt:
  return 'a message started after the request took' condition('c')
::END
```

```output
main took HALT []
first took HALT []
second took HALT []
a message started after the request ran on
```

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
.local~busy = .false
t = .t~new
m = t~start('work')
say 'reply:' m~result
do until .local~busy
  call syssleep 0.01
end
signal on halt
address system 'kill -INT $PPID'
do forever
  nop
end
halt:
say 'main took' condition('c')
t~await
say t~log
::class t
::method init
  expose done log
  done = .false
  log = ''
::method await unguarded
  expose done
  guard on when done
::method log unguarded
  expose log
  return log
::method work unguarded
  expose done log
  signal on halt
  reply 'replied'
  .local~busy = .true
  do forever
    nop
  end
halt:
  log = 'the continuation took' condition('c')
  done = .true
::END
```

```output
reply: replied
main took HALT
the continuation took HALT
```

> **Note.** A signal that a command sends with `kill` to its parent must not
> reach the process that checks the examples, so each example writes the
> program that sends it to a file and runs it with a second interpreter,
> whose output it prints; the program is the text of the `::RESOURCE`. In
> the first example the signal is sent when both messages loop in a method
> that traps HALT, and each of the three activities takes it; the handler of
> the main program then starts a message, which the request does not reach.
> The second sends it while the rest of a method that has replied loops: the
> continuation takes it, which a `halt` of the message does not do.

r[conc.halt.signal.call]
A request that the host makes while native code runs, called as a function, a
routine, a method or a command handler, is noticed by the end of the clause
that called it, however long the call goes on. That holds for a built-in
function, a function of the [utilities](../rexxutil/index.md), a method of a
built-in class, and a routine, a method, a classic function or a command
handler of a [native library](../native/index.md). In the activity that the
program began on it holds however shortly before its end the request comes; in
another activity, a request that comes just before the call returns may be
noticed some clauses later. How much of its work a call does after the request
is not specified, so a program cannot rely on what the call answers.

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
pipe = SysTempFileName('conc-halt-????')
address system 'mkfifo' pipe
address system '(exec 3>'pipe'; kill -INT $PPID; sleep 0.3; echo text >&3) &'
signal on halt
call SysFileSearch 'text', pipe, 'found.'
say 'the search ended with no HALT'
exit
halt: say condition('c') 'in line' sigl
call SysFileDelete pipe
::END
```

```output
HALT in line 5
```

```rexx
names = .array~of('routine', 'method', 'classic function', 'command')
clauses = .array~of('x = FxInterrupt(300)', 'x = .native~new~interrupt(300)', -
  'x = FxClassicInterrupt(300)', "address fixture 'interrupt 300'")
do with index i item name over names
  f = SysTempFileName('conc-halt-????.rex')
  call lineout f, "call FxAddHandler 'fixture'"
  call lineout f, 'signal on halt'
  call lineout f, clauses[i]
  do line over .resources~child
    call lineout f, line
  end
  call lineout f
  address system 'rexx' f with output stem out.
  say name':' out.1
  call SysFileDelete f
end
::resource child
say 'the clause ended with no HALT'
exit
halt: say condition('c') 'in line' sigl
::requires 'specfixture' LIBRARY
::class native
::method interrupt external 'LIBRARY specfixture FxMethodInterrupt'
::END
```

```output
routine: HALT in line 3
method: HALT in line 3
classic function: HALT in line 3
command: HALT in line 3
```

> **Note.** In the first example the shell sends the signal once the search has
> opened the pipe for reading, and writes the text that the search waits for
> only later. In the second each native entry sends the signal to the process
> it runs in and returns three tenths of a second later.

r[conc.halt.signal.work]
A request that the host makes while a clause works through long strings or
long numbers without a call is taken at the end of that clause in the same
way: a [comparison](r:expr.comparison.operators), a concatenation or a
calculation with many digits, a `PARSE` of a long string, a compound variable
with a long tail, or a `DO` with a long number in its header. A request that
comes while the text of an `INTERPRET` is translated is taken at the end of the
`INTERPRET`, after the whole text has run. Where the text ends the program with
`EXIT`, it is not taken, and where that `EXIT` ends a `::ROUTINE` or a method,
the clause that called it takes the request. A request that comes just before
the work is done may be noticed some clauses later.

```rexx
kinds = .array~of('comparison', 'concatenation', 'addition', 'PARSE', 'compound')
clauses = .array~of('x = (a = b)', 'x = c || c', 'x = d + d', -
  "parse var a x 'b' y", 'x = u.c')
do with index i item kind over kinds
  f = SysTempFileName('conc-halt-????.rex')
  call lineout f, 'signal on halt; numeric digits 3000000'
  call lineout f, "a = copies('a', 50000000); b = copies('a', 50000000)"
  call lineout f, "c = copies('a', 10000000); d = copies('1', 3000000)"
  call lineout f, "address system '(sleep 0.2; kill -INT $PPID) > /dev/null 2>&1 &'"
  call lineout f, 'do 400;' clauses[i]'; end'
  do line over .resources~child
    call lineout f, line
  end
  call lineout f
  address system 'rexx' f with output stem out.
  say kind':' out.1
  call SysFileDelete f
end
::resource child
say 'the loop ended with no HALT'
exit
halt: say condition('c') 'in line' sigl
::END
```

```output
comparison: HALT in line 5
concatenation: HALT in line 5
addition: HALT in line 5
PARSE: HALT in line 5
compound: HALT in line 5
```

> **Note.** Each clause takes some milliseconds, and the signal comes while the
> loop runs one of its 400 passes.

r[conc.halt.signal.trap]
A `SIGNAL` trap takes a HALT that was asked for during [a
call](r:conc.halt.signal.call) or [the work of a
clause](r:conc.halt.signal.work) at the end of that clause, and with no
trap it becomes SYNTAX `4.1` there. Under a `CALL` trap the activity runs its
next clause first: the routine of the trap is called at the end of that one,
and `SIGL` is its line. Where the clause is itself the instruction of
a THEN, an ELSE or a WHEN, the routine is called before the next clause
instead, and `SIGL` is the line of the clause. Whether and when the
routine is called is not specified where the clause is in the text of
an INTERPRET or a label follows it.

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
call on halt name count
call FxAddHandler 'fixture'
taken. = 0
do 50
  x = FxInterrupt(0)
  nop
  x = .native~new~interrupt(0)
  nop
  x = FxClassicInterrupt(0)
  nop
  address fixture 'interrupt 0'
  nop
  if 1 then
    x = FxInterrupt(0)
  nop
end
say 'after the next clause:' taken.6 taken.8 taken.10 taken.12
say 'at the call of a THEN:' taken.14
m = .native~new~start('started')
signal on halt
m~wait
exit
halt: say m~result
exit
count: taken.sigl += 1
return
::requires 'specfixture' LIBRARY
::class native
::method interrupt external 'LIBRARY specfixture FxMethodInterrupt'
::method started
call on halt name took
x = FxInterrupt(300)
say 'the next clause'
say 'the one after it'
return 'ended'
took: say 'HALT in line' sigl
return
::END
```

```output
after the next clause: 50 50 50 50
at the call of a THEN: 50
the next clause
HALT in line 33
the one after it
ended
```

> **Note.** Each call with the argument 0 sends the signal just before it
> returns.

## The end of the program

r[conc.halt.end.alive]
When the main program has ended, the program goes on until every other
activity has ended. It does not end while a started message has not ended,
while the rest of a method that has replied is still running, while a call of
the target of an alarm or a ticker is under way, while an alarm has neither
gone off nor been cancelled, or while a ticker has been neither cancelled nor
stopped. Each of them runs as it did before: the end of the main program is
not a HALT for them, and they may wait for each other and use the objects of
the program. An alarm that has gone off, an alarm or a ticker that was
cancelled, and a ticker that an error in its target's `triggered` stopped
([the timers rule](r:conc.activities.timers)) do not keep the program, so a
cancelled alarm or ticker with a delay of a minute does not make the program
last a minute. An activity that waits for something that nothing can bring
about any more keeps the program for ever. correxxt refuses such a wait
while no native code from outside the interpreter can run ([Deviation
20](r:conc.activities.deviation.20)), also once the main program has ended:
the program ends with exit code 120 and does not wait for the other
activities, where ooRexx hangs. A main program that correxxt ends with a refusal does not
wait for any of them ([the Deviation 21 rule](r:conc.halt.deviation.21)). The
status of the command is the main program's ([the next
rule](r:conc.halt.end.status)).

```rexx
g = .gate~new
m1 = g~start('started')
m2 = g~start('continued')
a = .alarm~new(0.01, g, 'alarm')
t = .ticker~new(0.01, g, 'ticker')
say 'the main program ends'
g~open
exit 3
::class gate inherit AlarmNotification
::method init
  expose turn ticks
  turn = 0
  ticks = 0
::method open unguarded
  expose turn
  turn = 1
::method started unguarded
  expose turn
  guard on when turn = 1
  say 'a started message ran'
  turn = 2
::method continued unguarded
  expose turn
  reply 'replied'
  guard on when turn = 2
  say 'the rest of a method after REPLY ran'
  turn = 3
::method triggered unguarded
  expose turn ticks
  use arg src
  if src~attachment = 'alarm' then do
    guard on when turn = 3
    say 'an alarm went off'
    turn = 4
  end
  else do
    guard on when turn >= 4
    ticks += 1
    say 'a ticker went off' ticks
    if ticks = 3 then src~cancel
  end
::method cancel unguarded
  nop
```

```output rc=3
the main program ends
a started message ran
the rest of a method after REPLY ran
an alarm went off
a ticker went off 1
a ticker went off 2
a ticker went off 3
```

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
call time 'R'
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
say 'the program did not last long:' (time('E') < 30)
call SysFileDelete f
::resource child
n = .note~new
a = .alarm~new(60, n, 'long alarm')
a~cancel
t = .ticker~new(60, n, 'long ticker')
t~cancel
s = .alarm~new(0.01, n, 'short alarm')
n~await(1)
f = .ticker~new(0.01, n, 'failing ticker')
n~await(2)
say 'the main program ends'
::class note inherit AlarmNotification
::method init
  expose count
  count = 0
::method await unguarded
  expose count
  use arg k
  guard on when count >= k
::method triggered unguarded
  expose count
  use arg src
  say src~attachment 'went off'
  count += 1
  if src~attachment = 'failing ticker' then x = 1 / 0
::method cancel unguarded
  use arg src
  say src~attachment 'was cancelled'
::END
```

```output
long alarm was cancelled
long ticker was cancelled
short alarm went off
failing ticker went off
the main program ends
the program did not last long: 1
```

> **Note.** In the first example each activity waits for the gate, which the
> program opens as its last clause but one, and then for the one before it, so
> that the lines can only come in the order shown: the program prints, opens
> the gate and ends with the status 3, and the four activities run after it
> has ended. The ticker is cancelled by its own target at the third call,
> which ends it. The second example is the text of a `::RESOURCE` that a
> second interpreter runs, and the first one prints whether that took less
> than 30 seconds. Nothing is left to wait for when its program ends: the
> alarm and the ticker that were made with a delay of a minute were cancelled,
> the short alarm went off, and the ticker that fails has stopped; so the
> program ends long before a minute is up, and the example allows it 30
> seconds.

r[conc.halt.end.status]
The status of the command is the main program's own ([the status
rule](r:env.invocation.status)), whatever the other activities do, whether the
main program ended by its last clause, by `EXIT` or by an error that nothing
traps. An `EXIT` and an error that nothing traps in the method of a started
message end that message ([the unasked rule](r:conc.activities.unasked)), not
the program, and change no status. The program does not end before the other
activities have, also when the main program ended with an error, except as
[the Deviation 21 rule](r:conc.halt.deviation.21) says. In the first
example the main program ends with its last clause, and in the second with an
error; in both the two messages run to their ends, one by `EXIT 7` and one by
an error, and the status is the main program's, 0 and 214.

```rexx
g = .gate~new
m1 = g~start('leaves')
m2 = g~start('fails')
say 'main: the last clause'
g~open
::class gate
::method init
  expose turn
  turn = 0
::method open unguarded
  expose turn
  turn = 1
::method leaves unguarded
  expose turn
  guard on when turn = 1
  say 'a message ran EXIT 7'
  turn = 2
  exit 7
::method fails unguarded
  expose turn
  guard on when turn = 2
  say 'a message ran a division by zero'
  return 1 / 0
```

```output
main: the last clause
a message ran EXIT 7
a message ran a division by zero
```

```rexx
g = .gate~new
m1 = g~start('leaves')
m2 = g~start('fails')
say 'main: before the error'
g~open
say 1 / 0
::class gate
::method init
  expose turn
  turn = 0
::method open unguarded
  expose turn
  turn = 1
::method leaves unguarded
  expose turn
  guard on when turn = 1
  say 'a message ran EXIT 7'
  turn = 2
  exit 7
::method fails unguarded
  expose turn
  guard on when turn = 2
  say 'a message ran a division by zero'
  return 1 / 0
```

```output rc=214
main: before the error
a message ran EXIT 7
a message ran a division by zero
```

> **Note.** The status 214 is `256` minus the major number 42 of the division
> ([the status rule](r:env.invocation.status)). What the program writes of the
> errors that the messages ended with is not specified ([the unasked
> rule](r:conc.activities.unasked)).

## UNINIT and activities

r[conc.halt.uninit.reach]
An object is reachable by the program when any activity can reach it, and
[the invocation rule](r:env.invocation.uninit) holds for all of them: an
object that a variable, an argument or a receiver of a call that another
activity is running still holds is not sent `UNINIT`, whichever activity
dropped its own references and however often storage is reclaimed. When that
activity has let go, the object is sent it at most once.

```rexx
.environment~count = 0
.environment~held = .false
w = .worker~new
x = .counted~new
m = w~start('hold', x)
do until .environment~held
  call syssleep 0.01
end
drop x
do 20
  call gc 'force'
end
say 'while the other activity holds it:' .environment~count
w~release
say m~result
do 20
  call gc 'force'
end
say 'after that activity let go:' (.environment~count <= 1)
::class worker
::method init
  expose go
  go = .false
::method release unguarded
  expose go
  go = .true
::method hold unguarded
  expose go
  use arg obj
  .environment~held = .true
  guard on when go
  return 'the other activity ended'
::class counted
::method uninit
  .environment~count += 1
```

```output
while the other activity holds it: 0
the other activity ended
after that activity let go: 1
```

r[conc.halt.uninit.runs]
The `UNINIT` method that a call of [`GC('FORCE')`](r:bif.gc.force) sends to an
object is run by the activity that made the call, and the call returns only
after the method has ended. No other activity is held up by it: while the
method waits, the others go on. Whether a call sends `UNINIT` to a particular
object is the matter of [the invocation rule](r:env.invocation.uninit), and
which activity runs the method when no call of `GC` asks for the collection,
and at the end of the program, is not specified. The first example has one
activity call `GC('FORCE')` until the method has begun, which waits for the
program to set a flag that only an activity that is not held in the call can
set. The second has a guarded method call `GC('FORCE')` while it holds the
lock of its object, and `UNINIT` sends a guarded method to the same object.
The lock is free for that message only when the forcing activity runs the
method, since an activity that holds a lock can enter it again ([the nesting
rule](r:conc.locks.nested)). Each example checks what was logged or counted if
the method began, and prints the same line if it never did.

```rexx
.environment~log = .array~new
.environment~go = .false
.environment~started = 0
x = .blocker~new
drop x
m = .worker~new~start('forcer')
do 600 until .environment~started > 0
  call syssleep 0.01
end
.environment~log~append('main goes on')
.environment~go = .true
say m~result
want = .array~of('uninit starts', 'main goes on', 'uninit ends', 'GC returns')
say 'the forcing activity waited for the method:',
  (.environment~started = 0 | .environment~log~makeString('l', '|') == want~makeString('l', '|'))
::class worker
::method forcer unguarded
  do 600 until .environment~started > 0
    call gc 'force'
  end
  .environment~log~append('GC returns')
  return 'worker done'
::class blocker
::method uninit
  .environment~log~append('uninit starts')
  .environment~started += 1
  do 300 until .environment~go
    call syssleep 0.01
  end
  .environment~log~append('uninit ends')
```

```output
worker done
the forcing activity waited for the method: 1
```

```rexx
.environment~started = 0
.environment~touched = 0
.environment~lk = .lk~new
x = .blocker~new
drop x
say .environment~lk~force
say 'the method used the lock that the forcing activity held:',
  (.environment~started = 0 | .environment~touched = 1)
::class lk
::method force
  do 300 until .environment~started > 0
    call gc 'force'
  end
  return 'GC returned'
::method touch
  .environment~touched += 1
::class blocker
::method uninit
  .environment~started += 1
  .environment~lk~touch
```

```output
GC returned
the method used the lock that the forcing activity held: 1
```

r[conc.halt.uninit.started]
An activity that an `UNINIT` method starts while the program runs, with
`start` or `REPLY`, is an ordinary one: the program does not end before it
has, as [the rule on the end](r:conc.halt.end.alive) says. In the example the
program collects until the method has begun, ends, and the message that the
method started, which waits for a gate that the program opens as its last
clause, writes its line after the main program has ended. When no collection
has sent `UNINIT` by then, the program starts the same message itself and
stops the method from starting a second one, so that the output does not
depend on [the invocation rule](r:env.invocation.uninit).

```rexx
.environment~started = 0
.environment~gate = .gate~new
x = .starter~new
drop x
do 600 until .environment~started > 0
  call gc 'force'
end
if .environment~started = 0 then do
  .environment~started = -1
  .message~new(.environment~gate, 'later')~start
end
say 'the main program ends'
.environment~gate~open
::class gate
::method init
  expose up
  up = .false
::method open unguarded
  expose up
  up = .true
::method later unguarded
  expose up
  guard on when up
  say 'the message that UNINIT started ran'
::class starter
::method uninit
  if .environment~started < 0 then return
  .environment~started += 1
  m = .message~new(.environment~gate, 'later')
  m~start
```

```output
the main program ends
the message that UNINIT started ran
```

r[conc.halt.uninit.once]
[The at-most-once rule](r:env.invocation.uninit) holds when several activities
call `GC('FORCE')` at the same time: an object is not sent `UNINIT` twice
because two of them find it. The method of the example waits a moment, so
that a second collection can find the object while the first has not ended
the method.

```rexx
.environment~count = 0
x = .counted~new
drop x
w = .forcer~new
a = w~start('run')
b = w~start('run')
c = w~start('run')
say a~result b~result c~result
say 'sent at most once:' (.environment~count <= 1)
::class forcer
::method run unguarded
  do 40
    call gc 'force'
  end
  return 'done'
::class counted
::method uninit
  .environment~count += 1
  call syssleep 0.01
```

```output
done done done
sent at most once: 1
```

## Deviations

r[conc.halt.deviation.10]
A HALT that a signal asks for ends the wait of an activity that waits for a
`GUARD ... WHEN` condition, for the post of an `EventSemaphore`, for a
`MutexSemaphore`, in `SysWaitEventSem` or `SysRequestMutexSem`, or in
`SysSleep`. The clause that waited finishes, with `wait` and `acquire`
answering 0, `SysWaitEventSem` and `SysRequestMutexSem` answering `0` with no
limit and `121` with one ([the event rule](r:util.syseventsem.wait), [the
mutex rule](r:util.sysmutexsem.request)), and `SysSleep` answering `4` ([the
rule](r:util.syssleep.answer)), and the activity takes the HALT at once
(Deviation 10). It ends a wait in `SysWait`, in `SysGetKey` and in a
`SysFileCopy` from or to a named pipe or a device such as a terminal too, which
then answer `-1`, the null string and `4` ([SysWait](r:util.syswait.deviation.10),
[SysGetKey](r:util.sysgetkey.halt), [SysFileCopy](r:util.sysfilecopy.deviation.10)).
It ends the wait of LINEIN for a line of a named pipe or
another transient stream too: LINEIN fails as an interrupted read and keeps
the part of the line that had come for the next read ([the
rule](r:bif.linein.transient)). The first such
wait that the activity begins after the HALT was asked for and before it takes
it, in the call it was running then, ends at once in the same way. The HALT
ends the wait for a command too, and RC is then `-4`. The command itself runs
on unless the signal reached it too, as Ctrl-C at a terminal does, and so it
does in ooRexx; a HALT that `halt` sends to a message ends the command ([the
rule](r:conc.halt.pending.deviation.10)). For a command that a
handler written in Rexx forwards, `-4` is also what the method `command` of
`NativeCommandHandler` answers the handler, and the code that issued the
command takes the HALT ([the rule](r:class.nativecommandhandler.command.halt)).
ooRexx's RC for a forwarded command changes from run to run. SIGINT and
SIGTERM halt the program with `4.1` even when SIGHUP is ignored, as under
`nohup`; ooRexx installs no handler then and the signal ends it, and no
example tests that. A wait for the result or the end of a message, or for the lock of an object, is
not ended. A `halt` sent to a message ends the same waits of the
activity that runs it ([the rule](r:conc.halt.pending.deviation.10)). ooRexx ends some of these waits for a
signal, and only on the activity that the `rexx` command began the program on:
there the wait in `SysSleep`, in `SysWait`, in `SysGetKey` and in such a
`SysFileCopy`, the wait with no limit in `SysWaitEventSem` or
`SysRequestMutexSem`, and the wait for a command end at once; its LINEIN on a
named pipe goes on waiting until a line end or the end of the input comes. It
ends no wait
of an activity that a message started, no wait of that activity for a
`GUARD ... WHEN` condition, a post or a `MutexSemaphore`, and no wait that
begins after the signal came. Such an activity goes on waiting until its
condition holds, the post or the release comes, or the time is up, and then
takes the HALT, so that in the example, where nothing posts, releases or opens,
it waits for ever. ooRexx's RC after a command that a signal interrupted is
unpredictable.

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
box = .box~new
box~mx~acquire
a = box~start('byGuard')
b = box~start('byEvent')
c = box~start('byMutex')
d = box~start('byResult')
e = box~start('bySleep')
box~allWaiting
signal on halt
address system 'kill -INT $PPID'
do forever
  nop
end
halt:
say 'main took' condition('c')
box~finish
say a~result
say b~result
say c~result
say d~result
say e~result
::class box
::method init
  expose up fin ev mx marks helper
  up = .false
  fin = .false
  ev = .EventSemaphore~new
  mx = .MutexSemaphore~new
  marks = .array~new
  helper = .message~new(self, 'slow')
  helper~start
::method arm unguarded
  expose marks
  use arg name
  return 60 + 0 * marks~append(name)
::method idle unguarded
  expose marks
  return marks~append('guard') = 0
::method allWaiting unguarded
  expose marks
  do until marks~items = 5
    call syssleep 0.01
  end
::method finish unguarded
  expose fin
  fin = .true
::method ev unguarded
  expose ev
  return ev
::method mx unguarded
  expose mx
  return mx
::method slow unguarded
  expose fin
  signal on halt
  guard on when fin
  return 'the message ended'
halt:
  guard on when fin
  return 'the message ended after the HALT'
::method byGuard unguarded
  expose up
  signal on halt
  guard on when up | self~idle
  return 'not reached'
halt:
  return 'the guard wait ended with' condition('c')
::method byEvent unguarded
  expose ev
  signal on halt
  got = ev~wait(self~arm('event'))
  return 'not reached'
halt:
  return 'the event wait answered' got 'and ended with' condition('c')
::method byMutex unguarded
  expose mx
  signal on halt
  got = mx~acquire(self~arm('mutex'))
  return 'not reached'
halt:
  return 'the mutex wait answered' got 'and ended with' condition('c')
::method byResult unguarded
  expose helper
  signal on halt
  got = .array~of(helper, self~arm('result'))~at(1)~result
  return 'not reached'
halt:
  return 'the result wait answered' got 'and ended with' condition('c')
::method bySleep unguarded
  signal on halt
  call syssleep self~arm('sleep')
  return 'not reached'
halt:
  return 'the sleep ended with' condition('c')
::END
```

```output
main took HALT
the guard wait ended with HALT
the event wait answered 0 and ended with HALT
the mutex wait answered 0 and ended with HALT
the result wait answered the message ended after the HALT and ended with HALT
the sleep ended with HALT
```

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
stem = SysTempFileName('conc-halt-????')
go = stem'.go'; late = stem'.late'
signal on halt
address system 'kill -INT $PPID; while [ ! -e' go ']; do sleep 0.01; done; touch' late
say 'not reached'
exit
halt:
say 'rc' rc', then' condition('c')
call lineout go, 'now'
call lineout go
do 1000 until SysFileExists(late)
  call syssleep 0.01
end
say 'the command went on:' SysFileExists(late)
call SysFileDelete go
call SysFileDelete late
::END
```

```output
rc -4, then HALT
the command went on: 1
```

> **Note.** As in the examples of [the signal rule](r:conc.halt.signal), a
> second interpreter runs the program that sends the signal; its text is the
> `::RESOURCE`. The handler of the main program does not post, release or open
> anything. It only lets the message end that the fourth activity waits for,
> which traps HALT as well, since the signal reaches it too, and waits on for
> its flag: the wait for its result is not one that the signal ended. In
> ooRexx that program writes its first line and then waits for ever for the
> result of the first message. The second example's command sends the signal
> to the interpreter alone, and creates a file after the program has taken the
> HALT.

r[conc.halt.deviation.237]
Some methods of the interpreter's own classes are written in Rexx in correxxt,
such as `lineOut` of the stream that a [`CommandContext`](r:class.commandcontext.output)
gives a handler for a command's output, and `register` of `CommandHandler`.
A HALT that a signal asks for while one of them runs is taken at one of its
clause boundaries, as in any method written in Rexx, and since the method does
not trap it, it becomes `SYNTAX 4.1` in the code that sent the message
(Deviation 237). With Ctrl-C while a handler writes its command's output a line
at a time, ooRexx's handler takes the HALT in its own code in some runs and as
`SYNTAX 4.1` in others; correxxt's takes `SYNTAX 4.1` in nearly every run,
since nearly all of the time is spent inside `lineOut`. The same holds for such
a method that a builtin function runs, as the `INIT` of `Stream` that LINEOUT
runs for a name it has not opened before: the HALT becomes `SYNTAX 4.1` in the
clause that called the function. ooRexx r14451 does so too in some runs, and so
does correxxt; with SIGINT while a loop wrote and closed new streams, it was 1
run of 8 for ooRexx and 3 of 8 for correxxt. A HALT during the wait
of a forwarded command, or while the interpreter makes the `CommandContext` of
a command, is the HALT of the code that issued the command in both ([the
rule](r:class.nativecommandhandler.command.halt)). No example tests this rule,
since where the signal comes depends on timing.

r[conc.halt.deviation.294]
A HALT asked for while the interpreter writes a trace line to the standard error
or the standard output, or reads the line typed at an interactive trace pause,
belongs to the traced clause: it is taken at the end of that clause, as one
asked for while the clause runs, so that `SIGNAL ON HALT` or `CALL ON HALT`
traps it, and one that nothing traps ends the program with `4.1` reported at
that clause. Both the writing and the reading run code of the interpreter's
own, written in Rexx, which traps nothing (Deviation 294). ooRexx takes the
HALT in that code: with Ctrl-C after 0.4 seconds of a loop run under `TRACE ?R`
with the standard input at its end, ooRexx r14327 ran the program's HALT trap in
1 run of 10 and ended the other 9 with `4.1` reported at a line of its built-in
code, and under `TRACE R` in none of 5. No example tests this rule, since where
the signal comes depends on timing.

r[conc.halt.deviation.12]
A HALT that a signal asks for while the program waits for a command whose
output or error is redirected ends that wait as it ends the wait for any
command ([the rule above](r:conc.halt.deviation.10)): `RC` is `-4`, each
target, output or error, keeps the lines the command wrote to it before, and
the clause takes the HALT, as `4.1` where nothing traps it. A condition that
the target raised while taking a line is dropped, and the HALT is the one
taken. A redirected command that a method of the target runs is ended alone,
and the HALT is taken at the clause that waits for the outer command once that
command has ended. ooRexx raises `98.923` for the interrupted read of the
command's output instead (Deviation
12).

r[conc.halt.deviation.21]
The program does not wait for an activity that an `UNINIT` method starts when
the interpreter sends it at the end of the main program: a message that the
method starts, and the rest of a method that replies after `UNINIT` called it,
are not waited for, and the lines of the example that they would write are not
written. The first example relies on correxxt sending `UNINIT` at that end,
which the invocation rule does not promise. ooRexx does not cut them off, and
often runs them, in an order that varies, so the first example is not run on it
(Deviation 21). The case is that of the
interpreter's own end of the program, for which `UNINIT` is not specified
([the invocation rule](r:env.invocation.end)); [the rule
above](r:conc.halt.uninit.started) holds for an `UNINIT` sent during the run.
Nor does correxxt wait for the other activities when the main program ends
with a refusal of one of the Deviations, exit code 120: they are cut off. In
the second example a started message waits for a gate that the program opens
just before the refusal (Deviation 36), and
never writes its line. A native call that an activity is in when a refusal ends the
program is not ended with it: correxxt cannot end the call, which runs on. A
host's `RexxStart` returns meanwhile, unless the call is the main program's own,
which runs on the host's thread. The program's interpreter, with a thread that
waits for the call, stays in memory until the call returns; a call that never
returns keeps them, and its own thread, for as long as the process runs.

```rexx
x = .keeper~new
say 'the main program ends'
::class keeper
::method uninit
  say 'UNINIT ran'
  m = .message~new(self, 'later')
  m~start
  self~earlyReply
::method later unguarded
  say 'the message that UNINIT started ran'
::method earlyReply unguarded
  reply 'early'
  say 'the rest of the method after REPLY ran'
```

```output no-oracle
the main program ends
UNINIT ran
```

```rexx
g = .gate~new
m = g~start('later')
say 'main: before the refusal'
g~open
say 'a'~send('OBJECTNAME=', 'b')
::class gate
::method init
  expose up
  up = .false
::method open unguarded
  expose up
  up = .true
::method later unguarded
  expose up
  guard on when up
  say 'the started message ran'
```

```output rc=120
main: before the refusal
```

r[conc.halt.deviation.162]
An `init` that is sent to an `Alarm` or a `Ticker` after the one that `new`
sent ([`Alarm`'s `init`](r:class.alarm.init), [`Ticker`'s
`init`](r:class.ticker.init)), with a number of arguments that `init` accepts,
whatever their values, raises `SYNTAX 93.963`, the error for a method that is
not supported, and leaves the object as it was: an alarm or ticker that is set
stays set, and one that was cancelled stays cancelled, with its first time,
interval, target and attachment
(Deviation 162). A
wrong number of arguments raises the argument-count error first, as it does
for the `init` that `new` sends.
ooRexx sets the object up again without stopping the first setting, and
crashes when a ticker that is running is set up again, so the examples are not
run on ooRexx. The
first example sends a second `init` to an alarm that is set, cancels it and
sends a third; the second does the same with a ticker. They print which target
hears the `cancel`, and what the object still answers. The target of the
ticker cancels it when it is called, so that the example ends even if a
second `init` were not refused.

```rexx
n1 = .note~new('first target')
n2 = .note~new('second target')
dt = .datetime~new~addSeconds(2)
a = .alarm~new(dt, n1, 'first alarm')
call try 'a~init(0.01, n2, "second alarm")'
say a~attachment (a~scheduledTime == dt) a~canceled
a~cancel
call try 'a~init(0.01, n2, "third alarm")'
say a~attachment (a~scheduledTime == dt) a~canceled
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class note inherit AlarmNotification
::method init
  expose name
  use arg name
::method triggered
  nop
::method cancel
  expose name
  use arg src
  say name 'was sent cancel for' src~attachment
```

```output
a~init(0.01, n2, "second alarm") => 93.963
first alarm 1 0
first target was sent cancel for first alarm
a~init(0.01, n2, "third alarm") => 93.963
first alarm 1 1
```

```rexx
n1 = .note~new('first target')
n2 = .note~new('second target')
t = .ticker~new(7200, n1, 'first ticker')
call try 't~init(30, n2, "second ticker")'
say t~attachment t~interval t~canceled
t~cancel
call try 't~init(30, n2, "third ticker")'
say t~attachment t~interval t~canceled
exit
try:
  signal on syntax name bad
  interpret arg(1)
  say arg(1) '=> no error'
  return
bad: say arg(1) '=>' condition('o')~code
  return
::class note inherit AlarmNotification
::method init
  expose name
  use arg name
::method triggered
  use arg src
  src~cancel
::method cancel
  expose name
  use arg src
  say name 'was sent cancel for' src~attachment
```

```output
t~init(30, n2, "second ticker") => 93.963
first ticker 02:00:00.000000 0
first target was sent cancel for first ticker
t~init(30, n2, "third ticker") => 93.963
first ticker 02:00:00.000000 1
```

r[conc.halt.deviation.245]
A HALT that the host asks for while a clause runs, and that is still to be
taken when a CATCH clause starts that takes a condition the clause raised, or
when a FINALLY clause starts that the clause left its block through, is taken
at that clause boundary, the start of the CATCH or FINALLY clause ([the
boundary rule](r:cond.halt.raise.handlers)). A SIGNAL trap for HALT sees the
line of the CATCH or FINALLY clause in `SIGL`, and none of the clause's
instructions runs. A CALL trap for HALT lets the first instruction of the
clause finish ([the CALL trap rule](r:cond.halt.call)) and calls its routine
with that instruction's line in `SIGL`. ooRexx takes such a HALT one clause
later: a SIGNAL trap sees the line of the clause's first instruction, after it
ran, and a CALL trap calls its routine after the second
(Deviation
245).
In the example each program sends the signal with a command that then fails,
so that the clause that issued it raises ERROR, which the block takes.

```rexx
do name over 'catchCall', 'catchSignal', 'finallyCall', 'finallySignal'
  f = SysTempFileName('conc-halt-????.rex')
  do line over .resources[name~upper]
    call lineout f, line
  end
  call lineout f
  address system 'rexx' f with output stem out.
  do i = 1 to out.0
    say name':' out.i
  end
  call SysFileDelete f
end
::resource catchCall
call on halt
n = 0
do
  address system 'kill -INT $PPID; exit 1'
catch error
  n = 1
  n = 2
end
say 'end' n
exit
halt:
  say 'halt' sigl n
  return
::END
::resource catchSignal
signal on halt
n = 0
do
  address system 'kill -INT $PPID; exit 1'
catch error
  n = 1
end
say 'not reached'
exit
halt:
  say 'halt' sigl n
::END
::resource finallyCall
call on halt
n = 0
do
  do
    address system 'kill -INT $PPID; exit 1'
  finally
    n = 1
    n = 2
  end
catch error
end
say 'end' n
exit
halt:
  say 'halt' sigl n
  return
::END
::resource finallySignal
signal on halt
n = 0
do
  do
    address system 'kill -INT $PPID; exit 1'
  finally
    n = 1
  end
catch error
end
say 'not reached'
exit
halt:
  say 'halt' sigl n
::END
```

```output
catchCall: halt 6 1
catchCall: end 2
catchSignal: halt 5 0
finallyCall: halt 7 1
finallyCall: end 2
finallySignal: halt 6 0
```

> **Note.** As in the examples of [the signal rule](r:conc.halt.signal), a
> second interpreter runs each program that sends the signal; its text is a
> `::RESOURCE`. ooRexx prints `halt 7 2`, `halt 6 1`, `halt 8 2` and `halt 7
> 1` on the lines that start with `halt`.

r[conc.halt.deviation.246]
A HALT that the host asks for while the last clause of the text of an
INTERPRET runs, where that clause raises a condition that a CATCH clause
takes, is taken at the start of the CATCH clause, as [the rule
above](r:conc.halt.deviation.245) says: a CALL trap for HALT lets the first
instruction of the clause finish and calls its routine with that
instruction's line in `SIGL`, a SAY included. ooRexx, where that first
instruction is a SAY, raises the HALT while the SAY writes its line, where no
trap for HALT is on, and what follows depends on timing: in some runs the
program ends with Error 4.1 before the line is written, in others the HALT is
lost (Deviation
246).
In the example the text of the INTERPRET sends the signal with a command that
then fails, so that the clause raises ERROR, which the block takes.

```rexx
f = SysTempFileName('conc-halt-????.rex')
do line over .resources~child
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource child
call on halt
do
  interpret "address system 'kill -INT $PPID; exit 1'"
catch error
  say 'caught'
  say 'next'
end
say 'end'
exit
halt:
  say 'halt' sigl
  return
::END
```

```output
caught
halt 5
next
end
```

> **Note.** As in the examples of [the signal rule](r:conc.halt.signal), a
> second interpreter runs the program that sends the signal; its text is the
> `::RESOURCE`. What ooRexx does depends on timing. In some runs the second
> interpreter reports Error 4.1 on its standard error, at the SAY on line 5,
> and ends before writing the line; in others it loses the HALT and prints only
> `end`. In neither does it print `caught` or `halt`.
