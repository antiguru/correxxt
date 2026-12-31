---
element: "Threads and halting"
kind: concept
deviations: [10, 19, 23, 24, 166, 176, 177, 178, 235, 298]
---

# Threads and halting

Native code may start threads of its own, and may ask the interpreter to halt
activities. This page states what a program sees of both. The examples use
[the fixture library `specfixture`](index.md#the-fixture-libraries). The ones
that start a thread run their program as a separate `rexx` command, so that
the outcome is that program's output and return code.

## Attached threads

r[native.threads.start]
`RexxStart` runs the program's main activity on the thread that called it. The
handlers of the system exits, the registered functions, the command handlers
and the native routines and methods that the main activity calls run on that
thread, so a host may keep what they need in the thread's own storage. This
holds also while activities that `REPLY` or `start` began run; what those call
runs on other threads. A method that the interpreter itself calls, such as the
compare method of a sort, nests on that thread's stack, so where a recursion
through it ends in `SYNTAX 11.1` depends on the stack that the host gave the
thread (Deviation 23). A thread with less than about half a mebibyte of stack
left has no room for a program: `RexxStart` then runs it on a thread of its
own. Only a host calls `RexxStart`, so this rule has no example,
and its tests run a host instead.

r[native.threads.attach]
A thread that native code starts may attach to the interpreter. It is then an
[activity](../concurrency/activities.md) of its own, which runs the Rexx code
of the messages it sends while the program's other activities run as well,
except the one each message interrupts, which [Deviation
178](r:native.threads.attach.deviation.178) stops, and it leaves the
interpreter when it detaches. The fixture's thread posts an
EventSemaphore that the main program waits on. Another activity joins the
native thread, and the main program waits for its result before ending.

```rexx
src = .array~of( -
  "sem = .eventsemaphore~new", -
  "worker = .message~new(.n3zqattachjob~new, 'RUN', 'I', sem)", -
  "worker~start", -
  "sem~wait", -
  "say worker~result", -
  "say 'posted'", -
  "::requires 'specfixture' LIBRARY", -
  "::class n3zqattachjob", -
  "::method run", -
  "  use strict arg sem", -
  "  return fxonthreadjoin(sem, 'POST')")
call sysfiledelete 'n3zqattach.rex'
do line over src
  call lineout 'n3zqattach.rex', line
end
call lineout 'n3zqattach.rex'
address system 'rexx n3zqattach.rex 2>/dev/null' with output stem out.
say 'rc' rc
do i = 1 to out.0
  say out.i
end
call sysfiledelete 'n3zqattach.rex'
```

```output
rc 0
1
posted
```

r[native.threads.blocking]
While a routine or method of a native library that is not built in runs, the
program's other activities run, at the latest once it has run for a scheduling
slice ([the rule of Deviation 235](r:native.threads.blocking.deviation.235)),
also where the call is made inside a nested construct, such as a method that
`run` runs or a program that a `CALL` runs. They run as well while the interpreter waits for an
answer from the API service: to an operation on an external data queue, a
registration, a macrospace routine, or the search for and the call of a macro.
This holds too for a call made while no other activity is alive, once a callback
of it starts one, and for a call whose callbacks ran for longer than the slice
before it blocked. A trace line's delivery that holds a guard is the exception:
its calls and its waits for the service need not give the other activities a
turn ([the rule of Deviation 14](r:conc.locks.trace.deviation.14)). It holds as
well for a call made by a callback, and the activity that was running as the
callback began goes on beside it, so that the callback can wait for that
activity. Where no thread is left for that, as [the rule of Deviation
235](r:native.threads.blocking.deviation.235) counts them, that activity stays
stopped until the callback returns, and a wait of the callback that only that
activity can end is refused, exit code 120. Where the system refuses a thread to
run the others on, a callback that another thread makes while the call blocks
runs on that thread, and a callback of the blocked call itself, made while that
callback waits in a native call of its own, runs then too. A further known limit
holds there: a callback sent again for a guard lock that another activity holds
runs only once a thread can be had to run that activity, or once the call has
returned (#1752). Once the call has returned, its activity goes on as a ready
activity does, also while an activity that ran meanwhile is inside a nested
construct. The tests of this rule need a call that blocks until another activity
acts, or an API service that does not answer, so they run outside this page.

r[native.threads.blocking.deviation.235]
A call or a wait for the service that has blocked for longer than a scheduling
slice has the other activities run on another thread meanwhile; one that returns
within the slice runs none (Deviation 235). ooRexx runs them throughout the
call. Once the blocked call has returned, its activity goes on as a ready
activity does, also where the activity running on that thread is inside a nested
construct, such as INTERPRET, a method that `run` runs or an `UNINIT` method
that a collection runs. At most 128 callbacks of calls are under way at a time,
2 on a 32-bit platform, and no more than one for each 1.5 GiB of address space
that the process may use. One more begins once another has returned, or after a
second in which none has; one that a callback under way waits for, or that
belongs to a call it made, begins at once. So does one that asks only for a
value, such as a new string, an item of an array or the string value of an
object, also where the object's own `MAKESTRING` method runs for it; such a
callback, like the end of a call, does not start the second again. A call made
by a callback is the exception once more than 256 are under way even so, 4 on a
32-bit platform and fewer where the address space is limited, or where the
system gives no further thread: the thread that waits for the callback then runs
the others, and the call's activity goes on only once that thread has left each
nested construct it entered meanwhile. A construct there that waits for that
activity waits until its wait ends some other way, or for ever. Each blocked
call, and each thread that runs the others, takes 64 MiB of address space. Under
a limit on it, a call that finds no room for another thread waits as said above,
so that 100 calls that block at once take 7 seconds under a limit of 8 GB, where
ooRexx takes 4. On a 32-bit platform, whose address space holds fewer such
threads, a call may raise SYNTAX 48.1 where many block at once, and a callback's
wait for a guard lock may end the program with exit code 120 or last for ever.
ooRexx begins every callback, and lets each call's activity go on, at once. The
tests of this rule need a call that blocks, so they run outside this page.

r[native.threads.attach.deviation.178]
While a message that an attached thread sends runs, the activity that was
running when it arrived makes no progress in Rexx clauses (Deviation 178). The
message runs at that activity's next clause boundary, or during its wait or its
call into a native library that is not built in, and the activity goes on only
once the message has finished. A message that arrives while another runs is held
until that one returns, waits or calls into such a library, the earliest first,
and so is a call back into the interpreter that a routine of such a library
makes then, among the messages in the order they arrive. So is a call into the
interpreter that the thread which created the instance makes then. A message
that arrives while another waits runs on top of it, and the earlier goes on only
once the later has finished; a routine's call back, or the creating thread's
call, runs beside it. A message the thread sends with `SendMessage` or one of
its variants, whose method needs at its entry a guard lock a stopped activity
holds, waits for it as in ooRexx, is sent again in the place in the lock's queue
that its wait took when it began, and `TRACE` announces the method's entry once.
A guard lock that a stopped activity acquires after a message began to wait for
it counts from then as one it holds. Any other wait counts as one of a message
that has begun, including the wait of a routine the thread calls with
`CallRoutine` or of a method another API call sends to, such as the `MAKESTRING`
that `ObjectToString` sends. Once a message has begun, a wait of it for
something only a stopped activity can give never ends. A wait for a guard lock
such an activity holds and no other message does, or for the completion of a
message whose send it runs, is refused at once, and the program ends with exit
code 120. Any other, such as a `GUARD WHEN`, goes on for ever, with a line on
stderr, which says how long it has waited, once it has waited five seconds and
nothing but a stopped activity is left to end it. In ooRexx the thread's
messages run alongside the other activities. The tests of this rule need an
extension of their own that sends messages by name, so they run outside this
page.

r[native.threads.attach.deviation.177]
`DetachThread`, `HaltThread` and `SetThreadTrace` called through an attached
thread's context from any other thread return at once and do nothing, and so
does a second `DetachThread` from the thread that attached it (Deviation
177).
The attachment stays as it was, and its next message runs, neither halted nor
traced by the call. The call does not wait for a message the attached thread
runs, so it returns even where that message waits for the calling thread.
Native code on another thread halts or traces the interpreter through the
instance's `Halt` and `SetTrace` instead, as [the halt
rule](r:native.threads.halt) and [the trace rule](r:native.threads.trace) say.
A message sent after the thread did detach is not covered here but by
[Deviation 19](r:native.threads.context.deviation.19), which
refuses it. ooRexx aborts the process or hangs on each of these misuses, so
there is no example.

r[native.threads.end]
The end of a program waits for an attached thread only while that thread's
activity runs a message, as it waits for [any other
activity](r:conc.halt.end.alive), and the program's return code is that of its
main program. A thread that is attached but sends nothing does not keep the
program running: the program ends without it, and the thread does not get to
detach. In the first example the attached thread's message has started
before the main program ends, and finishes after it; in the second the thread
has finished its message and stays attached, idle, for three seconds, and the
program ends at once.

```rexx
src = .array~of( -
  "k = .n3zqk~new", -
  "call fxonthread k, 'RUN'", -
  "k~started~wait", -
  "::requires 'specfixture' LIBRARY", -
  "::class n3zqk", -
  "::attribute started", -
  "::method init", -
  "  expose started", -
  "  started = .eventsemaphore~new", -
  "::method run", -
  "  expose started", -
  "  started~post", -
  "  call syssleep 0.5", -
  "  say 'thread ran'")
call sysfiledelete 'n3zqend.rex'
do line over src
  call lineout 'n3zqend.rex', line
end
call lineout 'n3zqend.rex'
address system 'rexx n3zqend.rex 2>/dev/null' with output stem out.
say 'rc' rc
do i = 1 to out.0
  say out.i
end
call sysfiledelete 'n3zqend.rex'
```

```output
rc 0
thread ran
```

```rexx
src = .array~of( -
  "sem = .eventsemaphore~new", -
  "call fxonthreadidle sem, 'POST', 3", -
  "sem~wait", -
  "say 'main ends'", -
  "::requires 'specfixture' LIBRARY")
call sysfiledelete 'n3zqidle.rex'
do line over src
  call lineout 'n3zqidle.rex', line
end
call lineout 'n3zqidle.rex'
call time 'R'
address system 'rexx n3zqidle.rex 2>/dev/null' with output stem out.
say 'rc' rc 'waited' (time('E') >= 2)
do i = 1 to out.0
  say out.i
end
call sysfiledelete 'n3zqidle.rex'
```

```output
rc 0 waited 0
main ends
```

r[native.threads.end.root]
A call that the thread which created the instance makes through the
instance's own thread context, such as a `CallRoutine` that runs Rexx code,
and that is running when another thread calls `Terminate`, runs to its end:
`Terminate` answers once that call has answered, on each thread that calls
it, and the call answers what its routine returned. ooRexx's `Terminate`
returns at once, and the call goes on to its end (Deviation 176). The example needs an embedding that calls `Terminate`,
which the `rexx` command does not, so the tests of this rule run one instead.

r[native.threads.end.deviation.176]
A thread that is still attached when the embedding calls `Terminate` can send
no message afterwards: each send through its context is refused, answers the
failure value of the member and runs nothing, and `DetachThread` from that
thread returns (Deviation
176). The same holds for the thread context that created the instance: once
`Terminate` has been called, a call through it is refused in the same way,
also while a call it made earlier is still running.
ooRexx runs the message and answers its result. Through the creating thread's
context it runs the call while an earlier one is still running, and ends the
process otherwise. The example needs an
embedding that calls `Terminate`, which the `rexx` command does not, so the
tests of this rule run one instead.

> **Note.** This holds for good, also for a thread that is not attached any
> more: about 64 bytes of each ended instance stay, so that a call through its
> address or the address of its thread context is refused.

r[native.threads.instance]
Every activity of one interpreter is given the same interpreter instance by
the native API: the main program's, one that [`REPLY`](../instructions/reply.md)
or [`start`](r:conc.activities.creation) makes, and an attached thread's. So
native code that keeps something for an interpreter finds it again from any
of its activities, and what native code asks of the instance, such as halting
every activity ([the halt rule](r:native.threads.halt)) or attaching a thread,
acts on the whole interpreter, not on the activity that asked. The fixture's
`FxInstance` writes the instance it is given as an address, which the example
compares.

```rexx
main = fxinstance()
o = .n3zqi~new
o~replied
o~done~wait
say 'main' (fxinstance() == main)
say 'reply' (o~seen == main)
say 'start' (o~start('plain')~result == main)
::requires 'specfixture' LIBRARY
::class n3zqi
::attribute done
::attribute seen
::method init
  expose done
  done = .eventsemaphore~new
::method replied
  expose done seen
  reply
  seen = fxinstance()
  done~post
::method plain
  return fxinstance()
```

```output
main 1
reply 1
start 1
```

> **Note.** A thread may use only the contexts it was given: the one that its attachment
> gave it, and, while a native call runs on it, that call's. A callback made
> through a call's context from another thread is [Deviation
> 19](r:native.threads.context.deviation.19), and a context kept from one call and used in another is
> [Deviation 24](r:native.threads.context.deviation.24); neither has an example, because ooRexx ends
> the process or hangs on both. Ending the interpreter belongs to the program
> that created it, which for a program run by `rexx` is `rexx` itself, so what
> native code that asks for the end achieves is not specified.

r[native.threads.context.deviation.19]
A callback through the context of a native call, made from a thread that runs
no native call of the interpreter, runs nothing: it answers the failure value
of the member, and the call whose context it used raises error 98.983 once it
returns. It first waits for the interpreter while another thread holds it. A
call into a native library that is not built into the interpreter leaves it
free while it runs, so such a call may wait for that thread, but a handler of
a system exit holds it, and if the handler waits for the thread, the program
hangs. A call of a library built into the interpreter that does not wait for
time, a semaphore or a socket, such as `SysFileTree` or `SysStemSort`, holds it
too for its whole run, and the callback waits until that call returns, while
`SysSleep`, a semaphore's wait and an RxSock wait for a socket leave it free
as they wait. ooRexx aborts the process.
A callback through the context of an attached thread, made after that thread
detached from it, does not wait: it is refused at once and answers the failure
value of the member, without running anything. ooRexx aborts the process in
that case too.

r[native.threads.context.deviation.24]
The call context of a native call that runs on one activity, used by the native
call of another, answers `GetContextDigits`, `GetContextFuzz`, `GetContextForm` and
`GetRoutine` as it does in its own call. Every other query of the calling code,
such as `GetContextVariable`, `SetContextVariable`, `GetArguments` or
`GetCallerContext`, does nothing and answers the failure value of the member, and
the call that used it raises error 98.983 once it returns (Deviation 24). In
ooRexx some of these queries crash and others hang.

r[native.threads.members]
The members of the thread interface that store into or fetch from an array, a
stem, a supplier, a directory or a string table, that ask an object whether it
is an instance of a class or has a method, or that ask a package, a routine or
a method for what it holds, use the interpreter's own implementation of the
operation. When the interpreter looks up the method for that operation, the
search starts in the receiver's class order at the last class of its library
ahead of the first class a program made. A method a program's class defines
under the matching name, such as `PUT`, `ISINSTANCEOF` or `HASMETHOD`, does
not run, nor does a method the object was given with `setMethod` under that
name. A subclass the interpreter's own library defines, such as that of the
supplier a stream answers, keeps its own methods. A message such a method
sends uses ordinary method lookup and can run a program's override, such as the
`lineIn` of a program's subclass of `Stream` the supplier reads, or the
`defaultName` of a program's subclass of that supplier class whose `init` never
ran. ooRexx ends the process with a segmentation fault when these members are
given the supplier a stream answers (`corpus/oracle-crashes.txt` entry 77). A
computed directory entry still runs when `DirectoryAt` reads it. A message the entry sends to the
directory uses ordinary method lookup and can run a subclass override. The
members act the same on every thread, attached or not. Their tests need an
extension that calls them by name, so they run outside this page.

## Halting

r[native.threads.halt]
Native code may ask the interpreter to halt every activity, or only the activity
whose call is running it. Each activity that is asked takes the [HALT
condition](../conditions/halt.md) at its next clause, which for the activity of
the call is the first clause after the call returns, and an activity that was
not asked runs on. An [attached thread](r:native.threads.attach) whose activity
runs no message when the interpreter is asked to halt every activity is not
asked: the next message it sends runs unhalted. Nor is the host of an instance
that runs no program: the next program it runs is halted only by a later
request. A message that has arrived but is held under [Deviation
178](r:native.threads.attach.deviation.178) has not begun, so its activity runs
no message and is not asked either: the message runs to its end once it is let
go. A call to the instance's `Halt` after its interpreter has ended does
nothing. In the examples a second activity loops with a short sleep and records
whether it was halted.

```rexx
w = .n3zqw~new
w~start('spin')
w~ready~wait
signal on halt name h
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
::method spin unguarded
  expose ready done how
  signal on halt name h
  ready~post
  do 200
    call syssleep 0.01
  end
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker halted
```

```rexx
w = .n3zqw~new
w~start('spin')
w~ready~wait
signal on halt name h
call fxhaltthis
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
::method spin unguarded
  expose ready done how
  signal on halt name h
  ready~post
  do 200
    call syssleep 0.01
  end
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker not halted
```

r[native.threads.halt.deviation.10]
When native code asks the interpreter to halt every activity, or with
`RexxSetHalt` [the one on a thread](r:native.threads.named), an activity that is
asked and waits in `SysSleep`, for a `GUARD ... WHEN` condition, for the post of an
`EventSemaphore`, for a `MutexSemaphore`, in `SysWaitEventSem` or
`SysRequestMutexSem`, or for a command stops waiting and takes the HALT at once, as for [a HALT
that a signal asks for](r:conc.halt.deviation.10) (Deviation
10). The command is ended too, as by [a `halt` sent to a
message](r:conc.halt.pending.deviation.10). A LINEIN, CHARIN, CHARS or LINES that waits for input of a named pipe,
and a LINEIN or CHARIN that waits for the standard input, end as they end for
a HALT that a signal asks for ([the LINEIN rule](r:bif.linein.transient), [the
CHARIN rule](r:bif.charin.transient)).
So does the first such wait
that the activity begins after the halt was asked for and before it takes the
HALT, in the call it was running then. A `SysWaitEventSem` or
`SysRequestMutexSem` that the halt ends answers `0` with no limit and `121`
with one ([the event rule](r:util.syseventsem.wait), [the mutex
rule](r:util.sysmutexsem.request)). ooRexx ends none of these
waits for such a halt: the sleep runs its full time, the wait for a post or a
release goes on until it comes or the time is up, the guard waits until its
condition holds, and a read of a named pipe waits for its data, and only then
does the activity take the HALT. In the examples
the worker sleeps for three seconds, or waits up to three seconds for a post
that never comes, waits for a guard condition that never holds, or waits up to
three seconds for a mutex that the main activity holds, and the last word is 1
when the halt ended the wait before two seconds had passed. Two more wait
in `SysWaitEventSem` and `SysRequestMutexSem`, and show their answer too. The
last waits for a command, which would create a file if it went on.

```rexx
w = .n3zqw~new
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
::method nap unguarded
  expose ready done how
  signal on halt name h
  ready~post
  call syssleep 3
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker halted 1
```

```rexx
w = .n3zqw~new
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
::method nap unguarded
  expose ready done how
  signal on halt name h
  never = .eventsemaphore~new
  ready~post
  never~wait(3)
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker halted 1
```

```rexx
w = .n3zqw~new
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how go
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
  go = .false
::method nap
  expose ready done how go
  signal on halt name h
  ready~post
  guard on when go
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker halted 1
```

```rexx
w = .n3zqw~new
w~lock~acquire
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::attribute lock
::method init
  expose ready done how lock
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  lock = .mutexsemaphore~new
  how = 'running'
::method nap unguarded
  expose ready done how lock
  signal on halt name h
  ready~post
  lock~acquire(3)
  how = 'not halted'
  done~post
  return
h: how = 'halted'
  done~post
```

```output
main HALT / worker halted 1
```

```rexx
w = .n3zqw~new
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::method init
  expose ready done how
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  how = 'running'
::method nap unguarded
  expose ready done how
  signal on halt name h
  never = SysCreateEventSem()
  ready~post
  r = SysWaitEventSem(never, 3000)
  how = 'not halted' r
  done~post
  return
h: how = 'halted' r
  done~post
```

```output
main HALT / worker halted 121 1
```

```rexx
w = .n3zqw~new
call SysRequestMutexSem w~lock
w~start('nap')
w~ready~wait
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute ready
::attribute done
::attribute how
::attribute lock
::method init
  expose ready done how lock
  ready = .eventsemaphore~new
  done = .eventsemaphore~new
  lock = SysCreateMutexSem()
  how = 'running'
::method nap unguarded
  expose ready done how lock
  signal on halt name h
  ready~post
  r = SysRequestMutexSem(lock, 3000)
  how = 'not halted' r
  done~post
  return
h: how = 'halted' r
  done~post
```

```output
main HALT / worker halted 121 1
```

```rexx
stem = SysTempFileName('native-halt-????')
up = stem'.up'; go = stem'.go'; late = stem'.late'
w = .n3zqw~new
w~start('nap', up, go, late)
do until SysFileExists(up)
  call syssleep 0.01
end
signal on halt name h
call time 'r'
call fxhaltall
do i = 1 to 1000000; nop; end
say 'main not halted'
h: w~done~wait
say 'main' condition('c') '/ worker' w~how (time('e') < 2)
call lineout go, 'now'
call lineout go
call syssleep 0.3
say 'the command went on:' SysFileExists(late)
do file over .array~of(up, go, late)
  call SysFileDelete file
end
::requires 'specfixture' LIBRARY
::class n3zqw
::attribute done
::attribute how
::method init
  expose done how
  done = .eventsemaphore~new
  how = 'running'
::method nap unguarded
  expose done how
  use arg up, go, late
  signal on halt name h
  address system 'touch' up '; n=0; while [ ! -e' go '] && [ $n -lt 300 ];',
    'do n=$((n+1)); sleep 0.01; done; touch' late
  how = 'not halted' rc
  done~post
  return
h: how = 'halted' rc
  done~post
```

```output
main HALT / worker halted -4 1
the command went on: 0
```

## Signals of the host

r[native.threads.signals]
On a Unix-like system, while a program that native code runs with `RexxStart`
or an instance that it created lives, a SIGINT, SIGTERM or SIGHUP sent to the
process is [a request to halt](r:conc.halt.signal) every program that runs, and
SIGPIPE is ignored. SIGHUP makes no such request where the process ignored it.
Rexx code can't be the host of an instance, so the tests that witness this rule
and the next do so outside this page.

r[native.threads.signals.deviation.298]
Once the last such program and the last such instance have ended, each of the
four signals has the action again that it had before the first of them began,
unless native code has changed it meanwhile (Deviation 298). A signal that has a
handler of the host's own keeps it all along. While an instance lives but runs
no program, a SIGINT, SIGTERM or SIGHUP does what the action before did: by
default it ends the process. So does one that no program takes as a HALT,
because it comes before a program's first clause or because the program ends
first, as by an error in the clause that runs. A child that native code forks
has the actions from before too, also while the program or the instance lives.
SIGPIPE stays ignored until the instance ends. On Windows, Ctrl-C and Ctrl-Break
go to the host's own handlers, or end the process, once the last program and the
last instance have ended. ooRexx gives the four signals actions of its own with
the first program or instance, in place of a handler of the host's too, and
leaves them for good: a signal that comes while no program runs does nothing.

## Tracing

r[native.threads.trace]
Native code may turn the external trace of the interpreter on or off from any
thread, whether or not that thread runs a call of the interpreter. Turned on,
every activity of the interpreter that runs Rexx code, the main one and the
ones that [`start`](r:conc.activities.creation) made, idle or not, traces from
its next clause as under `TRACE ?R`, with the pause of interactive trace, except
for the lines that [Deviation 166](r:native.threads.trace.deviation.166) leaves
out of code that was already running. The setting is that of the code each
activity is running: a method or a `::ROUTINE` it calls afterwards starts with
its own, as [the scope of the setting](r:bif.trace.scope) says. A `::ROUTINE`
reached by a request to turn tracing on at its first clause announces its
entry, even if that clause returns. It announces its exit if the setting
still traces labels when it leaves. Turned off, every activity runs on
untraced from its next clause. A request that native code makes through the
thread context of the call it runs in, `SetThreadTrace`, takes effect from
the clause after the one that made the call, which ends under the setting it
started with. An [attached
thread](r:native.threads.attach) whose activity runs no message when the trace
is turned on or off is not reached: the next message it sends runs with its
method's own setting. A request made after the interpreter has ended does
nothing. The trace lines name the program's path, so the tests that witness
this rule compare them outside this page.

r[native.threads.trace.deviation.166]
Code that was already running when native code first turned the external trace
of the interpreter, or of one activity, on or off (Deviation
166)
may leave out some of the lines the trace asks for, up to the end of its run.
That code is each run of a program, method, `::ROUTINE` or internal routine
that an activity had begun, a caller that waits for a call to return included.
The lines it may leave out are the `>K>` lines of a `DO` or `LOOP` header for
`TO`, `BY`, `FOR`, `OVER` and `WITH`, and the `>L>`, `>V>`, `>E>`, `>O>`, `>P>`
and `>A>` lines that `TRACE I`, set at an interactive pause, asks for. Code
entered after that first request prints every line, as ooRexx does. ooRexx
prints every line in code that was already running too. The trace lines name
the program's path, so the tests that witness this rule compare them outside
this page.

## Requests that name a thread

r[native.threads.named]
`RexxSetHalt`, `RexxSetTrace` and `RexxResetTrace` name a thread, and ask the
activity on that thread, and no other, to halt at its next clause, as [the halt
rule](r:native.threads.halt) says, or to turn its external trace on or off, as
[the trace rule](r:native.threads.trace) says. The thread that called
`RexxStart` names the main activity of the program that call runs. Where native
code that this activity called has called `RexxStart` in turn, the thread names
the main activity of the innermost such program. The thread that runs a native
call, a command handler or an exit names the activity whose code called it, also
when that native code names its own thread. The functions answer 0 where they
reach a thread, and `RXARI_NOT_FOUND`, which is 1, where the thread runs no such
code. A request that names the thread that called `RexxStart` after the program
has ended answers 1 and does nothing. Rexx code can't call these functions, so
the tests that witness this rule and the next do so outside this page.

r[native.threads.named.deviation.23]
Once a native call has returned, its thread names every activity whose native
code has run on it (Deviation 23), since one thread may run the native code of
several activities, one after the other. A request that names it reaches each of
them that still runs. ooRexx runs each activity on a thread of its own, so that
the thread goes on naming that activity alone. Once the program has ended, a
request that names a thread on which an activity it started ran native code
answers 1. ooRexx answers 0 to `RexxSetHalt` there, and halts nothing either.
