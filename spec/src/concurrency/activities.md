---
element: "Activities"
kind: concept
rexxref: "Concurrency; Concurrency > Early Reply; Concurrency > Message Objects"
deviations: [16, 20, 22, 67]
---

# Activities

A program is run by an activity: a thread of control that runs the clauses of
the program one after another, keeps the calls it has made, each with the
variables that the rules of its call give it. A program starts with one
activity. It gets more by asking for them: it starts a message, replies early
from a method, or sets an alarm or a ticker. The activities that exist at one
time run side by side. They share every object they can reach, and each keeps
its own calls, its own variables and its own traps. This page specifies what
an activity is, where each kind of new activity comes from and which code it
runs, how the answer or the error of a message that another activity ran
reaches the program, and what a program may count on about the order in which
activities do things.

The lock that an object has, the methods that are guarded or unguarded and the
`GUARD` instruction are specified on [the locks page](r:conc.locks.scope) of
this chapter, and `HALT` and the end of a program that still has activities on
[the halt page](r:conc.halt.sent); this page uses `GUARD ... WHEN` only as the
way a program makes one activity wait for another. The methods of `Message`,
`Alarm` and `Ticker` and the instruction `REPLY` are specified on their own
pages, which this page links: it states what they do to activities, and not
what they check or answer.

The examples force the order of everything they print. An activity that has to
wait for the program does so on a `GUARD ... WHEN` that the program opens when
it is ready, and a program that needs a result asks for it with `result` or
`wait`. A method that another activity waits for, or that waits for the
program, is `UNGUARDED`, so that the program can still use the object
meanwhile ([the exclusion rule](r:instr.guard.exclusion)).

## What an activity is

r[conc.activities.model]
An activity runs one clause at a time, in the order the program gives. Two
activities share the objects they can both reach: an object that one of them
changes is changed for the other, and so are the entries of `.local` and
`.environment`. They do not share the variables of a call. The variables of a
method or routine call belong to the activity that made the call, so a method
that another activity runs starts with its own variables, even when the same
name is set in the code that started it. A condition trap belongs to the code
that set it ([the scope rule](r:cond.traps.scope)), and a condition raised in
one activity reaches only the calls of that activity: no trap of another
activity sees it.

```rexx
shared = .directory~new
.local~put('orig', 'SHARED')
.environment~put('orig', 'ENVSHARED')
loc = 'main variable'
m = .worker~new~start('work', shared)
m~wait
say shared~at('seen') '|' shared~at('own')
say .local~at('SHARED') '|' .environment~at('ENVSHARED') '|' loc
::class worker
::method work unguarded
  use arg dir
  dir~put('written by the other activity', 'seen')
  dir~put(symbol('loc'), 'own')
  say 'the other activity read:' .local~at('SHARED')
  .local~put('changed', 'SHARED')
  .environment~put('changed', 'ENVSHARED')
  loc = 'worker variable'
```

```output
the other activity read: orig
written by the other activity | LIT
changed | changed | main variable
```

```rexx
signal on syntax name caught
m = .worker~new~start('fail')
m~wait
say 'no trap taken here; the error is the message''s:' m~errorCondition~code
exit
caught: say 'trapped in the main activity:' condition('o')~code
::class worker
::method fail unguarded
  return 1/0
```

```output
no trap taken here; the error is the message's: 42.3
```

## Where activities come from

r[conc.activities.creation]
A program makes a new activity by each of the following, and by nothing else
(the `UNINIT` methods of objects are run as [the halt
page](r:conc.halt.uninit.runs) says):
[`start`](r:class.object.start) and `startWith` of `Object`, and
[`start`](r:class.message.start) and `startWith` of a `Message`, which run the
message on a new activity; [`reply`](r:class.message.reply) and `replyWith` of
a `Message`, which run a copy of the message on a new activity; the
[`REPLY`](r:instr.reply.early) instruction, which runs the rest of a method on
a new activity; an [`Alarm`](r:class.alarmnotification.triggered) or a
[`Ticker`](r:class.ticker.triggered), which sends its target `triggered` on an
activity of the library; and a message object that receives `messageComplete`
or `triggered`, which runs itself on a new activity ([the
rule](r:class.message.messagecomplete)). The call that makes the activity does
not wait for the code the activity runs: it returns, and that code runs next
to the program. `send` and `sendWith` of a `Message` and an ordinary message
to an object are not among the list. The method they run is run by the
activity that sent the message, which goes on when the method has ended or has
replied.

```rexx
log = .array~new
g = .gate~new(log)
g~start('viaStart', 'start')
log~append('returned start')
call proceed 1
.message~new(g, 'viaStart', 'I', 'message start')~start
log~append('returned message start')
call proceed 2
g~startWith('viaStart', .array~of('startWith'))
log~append('returned startWith')
call proceed 3
.message~new(g, 'viaStart', 'I', 'message reply')~reply
log~append('returned message reply')
call proceed 4
g~viaReply
log~append('returned REPLY')
call proceed 5
a = .alarm~new(0.01, g, 'alarm')
log~append('returned alarm')
call proceed 6
t = .ticker~new(0.01, g, 'ticker')
log~append('returned ticker')
call proceed 7
g~open
.message~new(g, 'viaStart', 'I', 'send')~send
log~append('returned send')
do line over log
  say line
end
exit
proceed:
  g~open
  g~wait(arg(1))
  g~close
  return
::class gate inherit AlarmNotification
::method init
  expose log up done
  use arg log
  up = .false
  done = 0
::method open unguarded
  expose up
  up = .true
::method close unguarded
  expose up
  up = .false
::method wait unguarded
  expose done
  use arg k
  guard on when done >= k
::method viaStart unguarded
  expose log up done
  guard on when up
  log~append('ran' arg(1))
  done = done + 1
::method viaReply unguarded
  expose log up done
  reply 'early'
  guard on when up
  log~append('ran REPLY')
  done = done + 1
::method triggered unguarded
  expose log up done
  use arg src
  guard on when up
  log~append('ran' src~attachment)
  done = done + 1
  if src~attachment == 'ticker' then src~cancel
::method cancel unguarded
  nop
```

```output
returned start
ran start
returned message start
ran message start
returned startWith
ran startWith
returned message reply
ran message reply
returned REPLY
ran REPLY
returned alarm
ran alarm
returned ticker
ran ticker
ran send
returned send
```

> **Note.** The example parks the code of each new activity on a gate that the
> program opens only after the call that made the activity has returned, so
> each line that starts with `ran` follows the line that starts with
> `returned` for the same call. The last line shows that a sent message has
> run when `send` returns.

r[conc.activities.timers]
An alarm and a ticker run their target's `triggered` on an activity of the
library, and never on the activity that made them, which can be waiting for
the target meanwhile. The activities of different alarms and tickers are
different: a `triggered` that is still running for one alarm does not delay
that of another. The calls that one ticker makes are one after the other and
in order: the ticker sends `triggered` again only after the call before it has
returned, so a target that stays inside `triggered` delays the next one, and
how many are sent after it returns is not specified. When a program cancels an
alarm that has not gone off or a ticker, either not cancelled before, the
target is sent `cancel` on the activity that sent `cancel` to the alarm or
ticker, and the sender of `cancel` goes on when the target's method has
returned ([the cancel rule](r:class.alarmnotification.cancel)). An error that
nothing traps in the target's `triggered` ends the activity that made the
call, as [the unasked rule](r:conc.activities.unasked) says, and so ends a
ticker: it sends no more `triggered`, `canceled` still answers 0, and a later
`cancel` still sends the target `cancel`. Other alarms and tickers go on. An
error in the target's `cancel` is raised in the activity that sent `cancel`,
which finds the alarm or ticker cancelled.

```rexx
n = .note~new
a = .alarm~new(0.01, n, 'first')
n~awaitFirst
b = .alarm~new(0.01, n, 'second')
n~awaitBoth
say 'the first alarm''s call waited for the second''s,',
  'so they ran side by side'
::class note inherit AlarmNotification
::method init
  expose first second
  first = .false
  second = .false
::method triggered unguarded
  expose first second
  use arg al
  if al~attachment == 'first' then do
    first = .true
    guard on when second
  end
  else second = .true
::method cancel unguarded
  nop
::method awaitFirst unguarded
  expose first
  guard on when first
::method awaitBoth unguarded
  expose second
  guard on when second
```

```output
the first alarm's call waited for the second's, so they ran side by side
```

```rexx
n = .slow~new
t = .ticker~new(0.01, n)
n~awaitFirst
call syssleep 0.3
say 'while the first call has not returned:' n~count
n~release
n~awaitSecond
t~cancel
say 'after it returned:' (n~count >= 2)
::class slow inherit AlarmNotification
::method init
  expose count go
  count = 0
  go = .false
::method count unguarded
  expose count
  return count
::method triggered unguarded
  expose count go
  count = count + 1
  if count = 1 then guard on when go
::method cancel unguarded
  nop
::method release unguarded
  expose go
  go = .true
::method awaitFirst unguarded
  expose count
  guard on when count >= 1
::method awaitSecond unguarded
  expose count
  guard on when count >= 2
```

```output
while the first call has not returned: 1
after it returned: 1
```

```rexx
n = .note~new
a = .alarm~new(60, n, 'alarm')
a~cancel
say 'after the alarm''s cancel returned:' n~seen~strip
t = .ticker~new(60, n, 'ticker')
t~cancel
say 'after the ticker''s cancel returned:' n~seen~strip
::class note inherit AlarmNotification
::method init
  expose seen
  seen = ''
::method seen
  expose seen
  return seen
::method triggered
  nop
::method cancel
  expose seen
  use arg src
  seen = seen src~attachment
```

```output
after the alarm's cancel returned: alarm
after the ticker's cancel returned: alarm ticker
```

```rexx
n = .note~new
t = .ticker~new(0.01, n, 'tk')
n~awaitFail
call syssleep 0.3
say 'calls:' n~count 'canceled:' t~canceled
t~cancel
say 'cancel sent to target:' n~cancels 'canceled:' t~canceled
a = .alarm~new(0.01, n, 'al')
n~awaitN(2)
say 'alarm still runs after:' n~count
::class note inherit AlarmNotification
::method init
  expose count failed cancels
  count = 0; failed = .false; cancels = 0
::method count unguarded
  expose count
  return count
::method cancels unguarded
  expose cancels
  return cancels
::method awaitFail unguarded
  expose failed
  guard on when failed
::method awaitN unguarded
  expose count
  use arg k
  guard on when count >= k
::method triggered unguarded
  expose count failed
  count = count + 1
  if count = 1 then do
    failed = .true
    x = 1/0
  end
::method cancel unguarded
  expose cancels
  cancels = cancels + 1
```

```output
calls: 1 canceled: 0
cancel sent to target: 1 canceled: 1
alarm still runs after: 2
```

```rexx
n = .note~new
a = .alarm~new(60, n)
signal on syntax name c
a~cancel
say 'no error at cancel'
exit
c: say 'canceller trapped:' condition('o')~code a~canceled
::class note inherit AlarmNotification
::method triggered
  nop
::method cancel
  x = 1/0
```

```output
canceller trapped: 42.3 1
```

> **Note.** The first example makes the second alarm only once the target's
> call for the first is waiting for it: that call ends only because the second
> alarm's call runs on another activity. The second has a ticker's target stay
> in its first call; the program waits a while, and the ticker has not made a
> second call. The third shows that the target has been sent `cancel` when
> `cancel` returns, for an alarm and for a ticker.
> The fourth has the target's `triggered` fail in a ticker: the ticker stops,
> but `cancel` still reaches the target and a new alarm still runs; the 0.3
> second wait is a window in which a further call would show, and the output
> does not depend on its length. The fifth has the target's `cancel` fail and
> the error reach the activity that cancelled.

## Messages and their results

r[conc.activities.result]
A message object is how the program keeps hold of what another activity does.
The activity that runs a started message holds nothing for its starter: the
object records what the message answered, and the program asks for it when it
wants it. [`result`](r:class.message.result) waits until the message has ended
and then answers; [`wait`](r:class.message.wait) waits and answers nothing;
`completed`, `hasResult`, `hasError` and `errorCondition` do not wait and
answer what is known when they are asked. Any number of activities may ask for
the same result, and each gets it, as the third example of [the order
rule](r:conc.activities.order) shows. A method that ends with `REPLY` ends the
message at the `REPLY`: the value of the `REPLY` is the result of the message,
`completed` answers 1 from then on, and the rest of the method runs on as an
activity that no message object waits for. The page of
[`Message`](r:class.message.start) specifies the methods; the examples show
what is common to them.

```rexx
o = .t~new
m = o~start('work')
say m~result
say m~completed m~hasResult m~hasError
o~release
o~await
say m~completed m~result
q = .t~new~start('replyOnly')
say q~result q~completed
::class t
::method init
  expose go done
  go = .false
  done = .false
::method release unguarded
  expose go
  go = .true
::method await unguarded
  expose done
  guard on when done
::method work unguarded
  expose go done
  reply 'early'
  guard on when go
  done = .true
::method replyOnly unguarded
  reply 'only'
```

```output
early
1 1 0
1 early
only 1
```

```rexx
log = .array~new
t = .team~new(log)
m1 = t~start('run', 1)
m2 = t~start('run', 2)
m3 = t~start('run', 3)
say m1~result m2~result m3~result
say 'finished in the order' log~makeString('l', ' ')
::class team
::method init
  expose log turn
  use arg log
  turn = 1
::method run unguarded
  expose log turn
  use arg k
  guard on when turn = 4 - k
  log~append(k)
  turn = turn + 1
  return 'result' k
```

```output
result 1 result 2 result 3
finished in the order 3 2 1
```

> **Note.** The first example asks for a message that replied early while its
> continuation is still waiting, and for one whose method does nothing after
> its `REPLY`. The second starts three messages that finish in the opposite
> order and asks for the results in the order of the starts.

r[conc.activities.error]
An error in the code of a started message does not reach the activity that
started it when it happens: nothing is raised at the call to `start`, a trap
in the starter is not taken, and the starter goes on. The error ends the
message, which keeps it: `hasError` answers 1 and `errorCondition` the
condition. It reaches the program when an activity asks for
[`result`](r:class.message.result), which raises it in that activity, so a
trap there handles it and a trap in any other activity does not see it; each
activity that asks gets its own raise. [`wait`](r:class.message.wait) does not
raise it. The errors that end a message are those of
[`hasError`](r:class.message.haserror).

```rexx
m = .t~new~start('boom')
a = .asker~new~start('ask', m)
b = .asker~new~start('ask', m)
say a~result '|' b~result
m~wait
say 'wait raised nothing:' m~hasError m~errorCondition~code
signal on syntax name c
x = m~result
say 'not reached'
c: say 'main:' condition('o')~code
::class t
::method boom unguarded
  return 1/0
::class asker
::method ask unguarded
  use arg msg
  signal on syntax name c
  x = msg~result
  return 'no error'
c: return 'raised' condition('o')~code
```

```output
raised 42.3 | raised 42.3
wait raised nothing: 1 42.3
main: 42.3
```

> **Note.** The example has two activities ask for the result of a message
> that fails, each with a trap of its own, and then the program asks.

r[conc.activities.unasked]
An error of a started message that nothing asks about ends that message's
activity and nothing else: the program, and every other activity, goes on, and
the program's exit status is the one the program itself gives. The activity
that ran the message reports the error on the error stream, whether or not an
activity asks for the result, before the error or after it. The text of the
report is not specified (the line it names is the case of Deviation
67), and neither
is when it is written compared with what other activities do: it may still be
written after `wait` or `result` has returned for the message (Deviation
22). An error in the
continuation of a method that has replied ends the continuation in the same
way and is never an error of the message, which has ended with the `REPLY`. A
condition that is not an error, such as a `USER` condition that nothing traps,
ends the message without an error and writes no report ([the
rule](r:class.message.haserror)).

```rexx
o = .t~new
m = o~start('boom')
m~wait
say 'after the error:' m~completed m~hasError
u = o~start('usr')
u~wait
say 'user condition:' u~completed u~hasError u~hasResult
r = o~start('late')
say r~result
o~release
o~await
say 'continuation error:' r~completed r~hasError
say 'the program goes on'
exit 3
::class t
::method init
  expose go done
  go = .false
  done = .false
::method release unguarded
  expose go
  go = .true
::method await
  expose done
  guard on when done
::method boom unguarded
  return 1/0
::method usr unguarded
  raise user myproblem
::method late
  expose go done
  reply 'replied'
  guard on when go
  done = .true
  x = 1/0
```

```output rc=3
after the error: 1 1
user condition: 1 0 0
replied
continuation error: 1 0
the program goes on
```

> **Note.** The example ends with the exit status 3 that it gives itself,
> after a message failed, one raised a `USER` condition, and a continuation
> failed. The methods `late` and `await` are guarded: the continuation has the
> guard ([the REPLY guard rule](r:instr.reply.guard)), gives it up only while
> it waits for `go`, and holds it from then until its error ends it, so
> `await`, which needs the guard to see `done`, returns only after the error.

## Order

r[conc.activities.order]
Two things done by different activities happen in a known order only when the
second activity can learn that the first has done its part. The ways it learns
are these, and nothing else orders two activities. One is the order of the
clauses of one activity: what an activity did before it started a message, or
made an alarm or a ticker, is done before the first clause of that message, or
of the target's `triggered`, runs, and what a message did is done when
`result` or `wait` returns for it, except the report of its error ([the
unasked rule](r:conc.activities.unasked)), and before the targets of its
notifications are sent. Another is a `GUARD ... WHEN` whose condition is
false, which does not go on until another activity has made the condition
true, and what that activity did before is done when the first goes on. The
third is a wait on an `EventSemaphore`, which ends when another activity posts
it, and a `MutexSemaphore`, which is acquired only after its owner has
released it: what the other activity did before the post or the release is
done. The fourth is the guard of an object: an activity that takes it, by
calling a guarded method or by `GUARD ON`, does so only after the activity
that held it has given it up, and what that activity did before is done ([the
scope rule](r:conc.locks.scope); [the exclusion
rule](r:instr.guard.exclusion)). Anything else is not ordered. A clause that
does not wait (none of the waits of [the waiting
rule](r:conc.activities.waiting)) and that calls no method, routine or
function of the program, and no library method that runs code of the program,
is one step: no clause of another activity runs while it is half done. The
library's own methods are part of the step however they are built. The clauses
of activities that nothing orders may run in any interleaving that keeps the
order of each activity's own clauses, and which one runs may differ between
runs and between implementations (Deviation
22, and Deviation
7 for trace lines). That
one message was started before another does not make it run first.

```rexx
log = .array~new
p = .pair~new(log)
a = p~start('play', 'ping', 'pong')
b = p~start('play', 'pong', 'ping')
a~wait; b~wait
say log~makeString('l', ' ')
::class pair
::method init
  expose log turn
  use arg log
  turn = 'ping'
::method play unguarded
  expose log turn
  use arg me, other
  do i = 1 to 3
    guard on when turn = me
    log~append(me || i)
    turn = other
    guard off
  end
```

```output
ping1 pong1 ping2 pong2 ping3 pong3
```

```rexx
log = .array~new
t = .writer~new(log)
a = t~start('put', 'a')
b = t~start('put', 'b')
a~wait; b~wait
say log~items
say (log~index('a2') > log~index('a1')) (log~index('a3') > log~index('a2')),
  (log~index('b2') > log~index('b1')) (log~index('b3') > log~index('b2'))
::class writer
::method init
  expose log
  use arg log
::method put unguarded
  expose log
  use arg tag
  do i = 1 to 3
    log~append(tag || i)
  end
```

```output
6
1 1 1 1
```

```rexx
box = .box~new
m = box~start('reader')
box~store('written before the post')
box~ready~post
say m~result
box~lock~acquire
w = box~start('taker')
box~store('written before the release')
box~lock~release
say w~result
a = .asker~new~start('ask', m)
b = .asker~new~start('ask', m)
say a~result
say b~result
::class box
::method init
  expose ready value lock
  ready = .EventSemaphore~new
  lock = .MutexSemaphore~new
  value = 'nothing yet'
::method ready unguarded
  expose ready
  return ready
::method lock unguarded
  expose lock
  return lock
::method store unguarded
  expose value
  use arg value
::method reader unguarded
  expose ready value
  ready~wait
  return 'the reader saw:' value
::method taker unguarded
  expose lock value
  lock~acquire
  r = 'the taker saw:' value
  lock~release
  return r
::class asker
::method ask unguarded
  use arg msg
  return msg~result
```

```output
the reader saw: written before the post
the taker saw: written before the release
the reader saw: written before the post
the reader saw: written before the post
```

> **Note.** The first example orders two activities that each take three
> turns: each waits for its turn on a `GUARD ... WHEN` and then gives the turn
> to the other, so the log alternates, whichever activity runs first. The
> second has two activities that nothing orders write three entries each: the
> log always has six entries, and the entries of each activity are in order.
> The third has the program store a value and then post a semaphore that a
> message waits for, store another and then release a mutex that another
> message acquires, and has two activities ask for the same result.

r[conc.activities.waiting]
An activity that waits does not hold up another. The waits are: `result` and
`wait` of a message, a `GUARD ... WHEN` whose condition is false, the lock of
an object that another activity holds, an `EventSemaphore`'s `wait`, a
`MutexSemaphore`'s `acquire` that has to wait, `lineIn` of a `RexxQueue` that
holds no line, a command that runs without redirection, and the waits of the
semaphore functions and `SysSleep` of the RexxUtil library, and a load of a
package whose prologue another activity runs ([rule](r:env.search.required));
an activity in one
of them goes on to its next clause only when what it waits for has happened (a
`GUARD ... WHEN` evaluates its expression again meanwhile, as [the rule on
WHEN](r:conc.locks.when) says), and every other activity that is not itself
waiting makes progress meanwhile. How fast each progresses, and whether the
activities that are not waiting share the time fairly, is not specified, and
so is how soon an activity whose wait has ended runs again. When several
activities wait for the same thing, which of them gets it first, such as a
line of a queue or a mutex, is not specified. Some blocking operations of the
library hold every activity; they are the case of Deviation
16. An activity that waits
inside a nested construct, such as a method that `run` runs, the prologue of a
package or the installation of a `::REQUIRES`, lets the others go on too, and goes on itself
once its wait has ended, whatever they do then. Where more of them wait so than
the interpreter has threads for, a wait that only an activity suspended beneath
it can end is refused, as [Deviation 14](r:conc.locks.deviation.14) says.
A `lineIn` of a queue that the API service holds, a named queue or the session
queue once a command has started, waits for other processes too, any of which
may add the line: it is never refused as a wait that nothing can end, and
inside a nested construct it goes on, as [Deviation
14](r:conc.locks.deviation.14) says. So does a wait for a command's end, which
another process may bring about, and a socket routine's wait without a timeout,
whose sockets another process may make ready.

```rexx
g = .gate~new
w = g~start('waiter')
say 'the program goes on while the waiter waits'
o = g~start('opener')
say w~result o~result
::class gate
::method init
  expose up
  up = .false
::method waiter unguarded
  expose up
  guard on when up
  return 'waited and passed'
::method opener unguarded
  expose up
  up = .true
  return 'opened'
```

```output
the program goes on while the waiter waits
waited and passed opened
```

```rexx
say 'start'
f = .flag~new
a = f~start('waitForFlag')
s = f~start('setAndWait', a)
say s~result
::class flag
::attribute done unguarded
::method init
  expose done
  done = 0
::method waitForFlag unguarded
  interpret "do while \self~done; end"
  return 'A ended'
::method setAndWait unguarded
  use arg a
  self~done = 1
  interpret "r = a~result"
  return 'S saw' r
```

```output
start
S saw A ended
```

```rexx
say 'start'
.local~inside = .false; .local~flag = .false
o = .k~new
h = o~start('holder')
do until .local~inside; end
s = o~start('asker')
say s~result
say h~result
::class k
::method holder unguarded
  self~run(.method~new('h', .array~of('.local~inside = .true',,
    'do until .local~flag; end', 'return "held"')))
  return 'H ended'
::method asker unguarded
  .local~flag = .true
  return self~run(.method~new('p', 'return "S ran"'))
```

```output
start
S ran
H ended
```

> **Note.** The first example prints a line and starts a second message while the
> first waits on a guard; the first can end only because the program and the
> second message ran while it waited. In the second, one message waits in an
> INTERPRET until a flag is set, and the other sets the flag and then waits,
> in an INTERPRET, for the first one's result. In the third a method that `run`
> runs keeps the lock of the object and waits for a flag; the method that sets
> the flag then asks, in a method that `run` runs, for the same lock.

r[conc.activities.stdin]
While an activity waits to read from the default input stream, as a PARSE PULL
does when the queue is empty, or a LINEIN, CHARIN or `linein` of standard input
does, and a debug pause does for its line, the other activities run. A HALT
that a signal asks for ends the wait, as [the LINEIN
rule](r:bif.linein.stdin.halt) says. The examples of this book have no input
to wait for, so a test shows this.

## Deviations

r[conc.activities.deviation.16]
While a stream builtin waits, other than those named below, or SysFileSearch,
SysDumpVariables, SysAddRexxMacro or SysLoadRexxMacroSpace waits for a named pipe, or
SysFileMove for one that it moves to another file system, no other activity runs a
clause either; they go on once it returns. In ooRexx the other activities run during the wait (Deviation
16). An `OPEN` for reading of a FIFO that waits for a writer lets the others
run, as [its rule](r:bif.stream.open.fifo) says, and so do LINEIN, CHARIN,
CHARS, LINES and ARRAYIN waiting for input of a named pipe, also one opened as
a stream of records ([the LINEIN
rule](r:bif.linein.transient), [the CHARIN rule](r:bif.charin.transient)). So
do CHAROUT and LINEOUT of a megabyte or more, and a write to a pipe or FIFO that
has no room ([the CHAROUT rule](r:bif.charout.apart)), and SysFileCopy and
SysFileMove of a file of a megabyte or more ([the SysFileCopy
rule](r:util.sysfilecopy.apart)). So do [SysWait](r:util.syswait.waiting),
[SysGetKey waiting for a key](r:util.sysgetkey.terminal) and [SysFileCopy from or to a
named pipe](r:util.sysfilecopy.waiting), and SAY, CHAROUT, LINEOUT and the methods of
`.OUTPUT` and `.ERROR` that wait for room in the program's own standard output
or standard error once they have waited for a short time ([the SAY
rule](r:instr.say.halt), [the CHAROUT rule](r:bif.charout.std.halt)), and so do a
trace line and an error report. A test shows this,
since the wait needs a writer or a reader outside the program.

r[conc.activities.deviation.20]
A wait that no other activity, alarm, ticker or call can end is refused, and
the program ends with exit code 120. It is, for instance, the wait for the
result of a message that has never been sent and that no activity can still
send, or the original of a `reply`, whose copy ran; the same holds for `wait`.
ooRexx waits for ever (Deviation
20). The case of a `GUARD ...
WHEN` that nothing can make true is [the locks page's
rule](r:conc.locks.deviation.20). The refusal holds after the main program has
ended too, when every activity that remains waits for something nothing can
bring about ([the end rule](r:conc.halt.end.alive)); the second example is
such a program.
The refusal applies only while no native code from outside the interpreter
can run, since a thread such code starts may [attach](r:native.threads.attach)
later and end the wait. That code is an external library, loaded through
`::REQUIRES ... LIBRARY`, an `EXTERNAL` directive, `RxFuncAdd`,
`~loadLibrary` or a call by name of a function another process registered
with the API service, or behind a registered subcommand environment or a
registered exit, and it is the host of an embedding, which runs the program
through `RexxStart` or `RexxCreateInterpreter`, together with any library it
registers. Once such code is present, every such wait goes on, as in ooRexx,
for the rest of the run, also after a library has been dropped. Neither SIGINT
nor SIGTERM ends such a wait for the result of a message never sent, as [the
signal rule](r:conc.halt.deviation.10) says of a wait for a message. The libraries
that come with correxxt, such as RexxUtil, do not count, and the `rexx`
command runs a program with no host. This holds for each interpreter on its
own: a host's instance does not turn the refusal off for another interpreter
in the same process.
A wait for the result or the completion of a message whose method the waiting
activity itself runs, and has not yet replied from, is refused whatever was
loaded, since the message completes only when that method returns. The other
activities run on while it waits, and the refusal comes once nothing else can
run, during the main program or at its end, so their output and their errors
come first. Inside a message that an attached thread sends, or a routine that
an embedding host calls, it comes there too, where another wait goes on for a
later message. In a program the `rexx` command or `RexxStart` runs, the
refusal ends the run, even where native code could still end another
activity's wait. A call that a host makes on an instance it created with
`RexxCreateInterpreter`, from any thread, answers no result and leaves a
condition pending, and the instance takes further calls until `Terminate`.
The refusal's text is written when the host terminates the instance, or at the
end of the run, whether or not the host cleared the condition. The refusal
claims only that the wait can never be satisfied.
After a `reply` the result is settled, and the method's own `result` and
`wait` answer at once.
A wait that would close a ring of waits between activities raises `SYNTAX
98.905` whatever was loaded ([the deadlock rule](r:conc.locks.deadlock)).
In the third example the program loads [the fixture library
`specfixture`](../native/index.md#the-fixture-libraries), whose thread may
attach only after the main program has begun to wait on the semaphore it
posts. In the fourth the program loads the same library, and a method waits
for the result of the message that runs it. Each program runs as a separate
`rexx` command, so that the outcome is that program's output and return code.

```rexx
m = .message~new(.object~new, 'string')
c = m~reply
say 'a message that was never sent, and the original of a reply'
say 'waiting for the copy:' c~result
say 'waiting for the original:'
say m~wait
say 'not reached'
```

```output rc=120
a message that was never sent, and the original of a reply
waiting for the copy: an Object
waiting for the original:
```

```rexx
o = .o~new
m = o~start('stuck')
say 'main ends'
::class o
::method stuck unguarded
  say 'stuck: waiting'
  r = .message~new(.object~new, 'string')~result
  say 'never'
```

```output rc=120
main ends
stuck: waiting
```

```rexx
src = .array~of( -
  "sem = .eventsemaphore~new", -
  "call fxonthread sem, 'POST'", -
  "sem~wait", -
  "say 'posted'", -
  "::requires 'specfixture' LIBRARY")
call sysfiledelete 'a7zqlater.rex'
do line over src
  call lineout 'a7zqlater.rex', line
end
call lineout 'a7zqlater.rex'
address system 'rexx a7zqlater.rex 2>/dev/null' with output stem out.
say 'rc' rc
do i = 1 to out.0
  say out.i
end
call sysfiledelete 'a7zqlater.rex'
```

```output alike
rc 0
posted
```

```rexx
src = .array~of( -
  "m = .message~new(.a7zqself~new, 'run')", -
  ".environment~a7zqm = m", -
  "m~send", -
  "say 'not reached'", -
  "::requires 'specfixture' LIBRARY", -
  "::class a7zqself", -
  "::method run", -
  "  say 'running'", -
  "  say .environment~a7zqm~result")
call sysfiledelete 'a7zqself.rex'
do line over src
  call lineout 'a7zqself.rex', line
end
call lineout 'a7zqself.rex'
address system 'rexx a7zqself.rex 2>/dev/null' with output stem out.
say 'rc' rc
do i = 1 to out.0
  say out.i
end
call sysfiledelete 'a7zqself.rex'
```

```output
rc 120
running
```

r[conc.activities.deviation.22]
An activity goes on until it waits, ends or has run for some time while another
is ready, and the ones that are ready then run in the order in which they became
ready (Deviation 22). So activities that run for a short time each run one after
the other, in the order in which the program started them, and the code after a
`reply` runs once the sender waits or has run for some time. How long that time is
is not specified, so a program still has to order its activities as [the order
rule](r:conc.activities.order) says. On ooRexx their order differs from run to
run, and their clauses mix.

r[conc.activities.deviation.67]
An error that ends a started message and that nothing traps is reported by the
message's activity with the line that raised it, and again by the activity
that asks for the [`result`](r:class.message.result), at its own clause that
asks, with the traceback of where it was raised. ooRexx's first report races
with that second raise, and often names the line of the clause that asks
(Deviation 67).
