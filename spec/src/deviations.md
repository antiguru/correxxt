---
element: "Deviations"
kind: chapter
---

# Deviations

A Deviation is a declared difference between correxxt and ooRexx. Every
example on which the two answer differently belongs to one; any other
difference is a defect. Each entry says what correxxt does and how ooRexx
differs. A number is never reused: a withdrawn Deviation keeps its number and
says what replaced it. This chapter is informative; where a Deviation touches
a page of this book, that page states it as a rule whose identifier ends
`deviation.N`. Every active Deviation is checked by such a rule, by a model
test it licenses or by a witness that runs both interpreters, so that a change
on either side is caught. One that none of these can check, because neither
interpreter can show it in a test run, says so in its entry. An entry the
owner ruled on says so, with the date and, in parentheses, the issue that
records the ruling, or the pull request where no issue does; the date stands
alone where neither records it. An entry the owner accepted only by merging
the pull request that added it says so, with that pull request and the date it
merged. An entry withdrawn or narrowed because ooRexx changed names the ooRexx
revision and its upstream bugs in the parentheses instead.

A Deviation named in this book links to its entry here, unless it links the
rule that states it. Each entry ends with the rules that state it and the
pages and other entries that cite it, as the book's build finds them.

## 0. Trace indentation

correxxt indents trace lines, and the indentation a program reads back
through `~traceLine` or a condition's traceback, by block structure alone.
ooRexx keeps the indent in a counter that drops a level too far when a loop
ends on a failing control test, so its later lines sit one level short until
an enclosing construct restores it.

## 1. DO OVER order on a stem

DO OVER on a stem, the `Stem` methods that list or search its tails
(`allIndexes`, `allItems`, `makeArray`, `supplier`, `index`, `removeItem` and
`hasItem`), the variable pool's `RXSHV_NEXTV` walk and `SysDumpVariables` visit
the tails in the order they were first assigned, a tail that was dropped and
assigned again counting from its new assignment. A dropped tail is not listed.
`index` and `removeItem` choose the first match in that order. ooRexx visits
them in an order fixed by its internal storage, which is neither insertion nor
sorted order.

## 2. Withdrawn

correxxt evaluates an expression of any number of terms at one level.

## 3. Withdrawn

POS past the end of the haystack: current ooRexx agrees with correxxt.

## 4. Identity of equal values

Whether two equal strings or numbers produced separately are one object, and
whether an operation that leaves a value unchanged answers the same object, is
not specified; it shows only through `identityHash` and the identity
collection `IdentityTable`. ooRexx's answers follow how each value was built.
An empty stem's name in `USE ARG` is compared by its characters, where ooRexx
compares identity.

## 5. Withdrawn

correxxt now runs a class object's UNINIT at the collection that reclaims
it, as ooRexx does.

## 6. Finalizer timing after a forced collection

A forced collection can reclaim an object dropped just after it was made, so
its UNINIT may run earlier relative to the program's other output. ooRexx
keeps its most recent allocations alive through a forced collection.
Only the position of the finalizer's output differs, and the same holds for
a `~subclasses` count and a `WeakReference`.

## 7. Order of concurrent trace lines

When two activities trace at once, the order in which their lines reach
standard error is not specified. ooRexx's order varies from run to run;
correxxt gives one of the orders ooRexx can give.

## 8. Withdrawn

The order in which output lists a hash collection is Deviation
33.

## 9. MutableBuffer storage held by a native call

A native routine that holds the address of a MutableBuffer's data keeps
reading valid storage after the buffer grows, even across a collection. In
ooRexx a collection reclaims the old storage and the routine reads garbage.

## 10. Signals halt and wake

SIGINT and SIGTERM halt the program with `4.1` even when SIGHUP is ignored, as
under `nohup`; ooRexx installs no handler then and the signal kills it. A halt
that a signal asks for wakes an activity that waits in SysSleep, for a GUARD
WHEN condition or for a semaphore, and ends a LINEIN's wait for a line of a
named pipe, keeping the part of the line that had come for the next read, as
does a LINEIN that it ends waiting for the standard input, where ooRexx loses
the rest of that line too, since its next LINEIN fails; a CHARIN that it ends
keeps the characters it had taken for the next read too, where ooRexx loses
them; a wait for the result or the end of a message, or for a lock, is not
woken. ooRexx ends only the SysSleep, the SysGetKey, the SysWait, the SysFileCopy
of a named pipe, the SysWaitEventSem or SysRequestMutexSem with no time limit and
the wait for a command of the activity that the program began on, and can leave
the other waits waiting for ever; its
LINEIN on a named pipe goes on waiting until a line end or the end of the input
comes. A halted wait for a command sets RC to -4, where ooRexx's RC is
unpredictable. When native code asks for a halt of every activity, or with
`RexxSetHalt` of the one on a thread, that halt wakes the same waits, and ends a
LINEIN, CHARIN, CHARS or LINES waiting for input of a named pipe and a LINEIN or
CHARIN waiting for the standard input, and ooRexx ends none of them. A `halt`
sent to the message an activity runs ends that activity's LINEIN, CHARIN, CHARS
or LINES waiting for input of a named pipe, and its LINEIN or CHARIN waiting for
the standard input, in the same way, with the state `ERROR:4` for LINEIN and
CHARIN, each keeping
what it had taken for the next read, as on a signal; ooRexx goes on waiting.
A halt, by a signal, by a message's `halt` or by native code, ends a CHAROUT or
LINEOUT that waits for room in a pipe or FIFO whose reader reads nothing as a
write that fails, with the state `ERROR:4`, where ooRexx goes on waiting
([the CHAROUT rule](r:bif.charout.apart)); a write to a file is not ended. After
the halt the write goes on while the pipe has room again within half a second
of the last time it had room for `PIPE_BUF` bytes: what is measured is the time
without room, not the reader's pause, so a reader that reads, even 1 KiB every
50 ms, is given all of it, and one that stops is given what it took before. The
writing clause takes the HALT ahead of its NOTREADY. A write broken off there
fails as one whose reader reads nothing: CHAROUT answers the count of all its
characters and LINEOUT 1, whatever part of them reached the pipe, so the answer
does not say how much was written, and that part stays in the pipe for the
reader. This
was ruled by the owner on 2026-12-30. Such
a `halt` ends the activity's wait in SysSleep, for a GUARD WHEN condition, for a
semaphore or for a command too, as a signal's halt does, and ooRexx takes it
only once the wait has ended. A `halt` sent to a message, or one that native
code asks for, ends the command too: its process and all that descend from it
are interrupted with SIGINT, so that one that ignores SIGINT, or that a shell
started with `&`, runs on. On Windows they are terminated, those started with
`start /b` too, except for those not on the interpreter's console. A signal's
halt leaves the command alone, as ooRexx does, since Ctrl-C reaches it by
itself. A halt, by a signal, by a message's `halt` or by native code, ends a wait
in SysWait, SysGetKey and a SysFileCopy from or to a named pipe or a device such
as a terminal too, in every activity: they then answer `-1`, the null string and
`4`. In ooRexx only a signal does, and only in the activity that the program
began on; the others wait on to the end. The child stays, so that a later SysWait
still gets it, and the target of the copy can be left partly written. This was
ruled by the owner on 2026-12-30. The LINEIN wait was added by the owner on
2026-12-21 (#1960), and the `halt` of a waiting read, by a message's `halt` or
by native code, was ruled by the owner on 2026-12-25; that a halted CHARIN keeps
what it had taken, and that a message's `halt` ends the other waits, on
2026-12-26 (#2305); that a `halt` ends the command, and that it ends a wait for
the standard input (#2358), on 2026-12-27.
A halting signal ends a write to the standard error that waits for room, as it
ends one to the standard output, where ooRexx r14451 goes on waiting: CHAROUT
and LINEOUT to `STDERR`, the methods of `.ERROR`, trace lines and error reports
([the rule](r:bif.charout.std.halt)). What the program still writes there
before it has taken the HALT, or as a HALT that no trap takes ends it, breaks off
where the standard error takes nothing for half a second, so a program whose
standard error nobody reads ends on Ctrl-C. A `halt` sent to the
message an activity runs, or one that native code asks for, ends that
activity's SAY, CHAROUT, LINEOUT, method of `.OUTPUT` or `.ERROR` or trace line
that waits for room in the standard output or standard error, as a halting
signal does, where ooRexx goes on waiting; it does not end an error report that
waits, since the activity's code has ended by then. This was ruled by the owner on 2026-12-30.

## 11. SIGPIPE in a command's child

A command started by ADDRESS starts with SIGPIPE at its default action. Under
ooRexx the child inherits SIGPIPE ignored, so a pipeline such as
`yes | head -1` reports a broken pipe there and nothing here.

## 12. Reads a halt does not end

A halt ends the wait for a command and for a read of the default input
stream, but not a read of another stream; the halt is taken when that read
returns. For a redirected command interrupted by a signal, ooRexx raises
`98.923`, while correxxt keeps what the command wrote to its output and
error targets so far and raises `4.1` ([rule](r:conc.halt.deviation.12)).

## 13. Withdrawn

While one activity read the default input stream, every other activity waited.
The others now run during the read, as in ooRexx
([rule](r:conc.activities.stdin)). Withdrawn by the owner on 2026-12-27
(#2358).

## 14. A nested wait once no thread is left for the others

Where an activity waits inside a nested construct, such as the comparator of a
sort, a method that `run` runs, a package's prologue or the installation of a
`::REQUIRES`, the other activities go on, as in ooRexx, on a thread that the
interpreter gives them. At most 256 such waits get one at a time, 4 on a 32-bit
platform and fewer where the process may use little address space. At a wait
beyond these, where the system gives no further thread, and at a wait in a
callback ([Deviation 178](r:native.threads.attach.deviation.178)), the
activities suspended beneath the wait go on only once it has ended. A wait for
something, such as a lock, a result, the change of a variable, a line of a
queue or the end of a package's prologue, that only such an activity can
provide is then refused, exit code 120. ooRexx runs each activity on its own
thread and completes. The refusal comes once nothing else can run, and only
where the wait provably never ends: while no native code from outside the
interpreter can run, as [the rule of Deviation
20](r:conc.activities.deviation.20) defines such code. Once such code is
present, a thread it started may still end the wait, so the wait goes on. One
wait is refused at once even then: where no thread is left, a wait in a
callback of a library's call that only the activity which the callback stopped
can end ([rule](r:native.threads.blocking)). A wait another process may end
always goes on: for a line of a queue the API service holds, for a command's
end, or for sockets without a timeout. Once it has waited five seconds with
nothing else left to run, a line on stderr says so, and the program otherwise
runs as it would without the line. A HALT the host asks for ends such a wait
where it ends the same wait elsewhere. Under a `SIGNAL ON HALT` trap that HALT
runs the trap's handler, while in ooRexx a wait for a result ends first in the
error the activity beneath ends in, and the program ends with exit code 252. A
HALT sent to an activity that is suspended so is taken only once the wait above
it has ended, where ooRexx takes it at the activity's next clause, and two
activities that then busy-wait on each other never end. A trace line's delivery
that holds a guard and spins inside a nested construct until another activity
acts ([the locks page's rule](r:conc.locks.trace.deviation.14)) keeps the
others from running whether or not a thread is left, and follows the same
switch: it is refused only while no such code is present.

On a 32-bit platform the stack of each thread that such a wait gets takes the
address space of about 255 activities. There about 3,770 activities can be
alive at once while no wait has a thread, about 3,000 beside three that do and
about 2,740 beside four, and a start beyond that raises `SYNTAX 48.1`, as one
does that ooRexx cannot create a thread for
([rule](r:class.message.start.memory)). Ruled by the owner on 2026-12-23
(#2062).

## 15. Withdrawn

A REPLY inside a labelled DO group runs as it does in ooRexx.

## 16. Blocking operations hold every activity

While a stream builtin, SAY to a redirected `.OUTPUT`, trace output, ADDRESS
WITH redirection, condition handling, package loading or a library routine
call is blocked, every other activity waits. In ooRexx the others run
([rule](r:conc.activities.deviation.16)). An `OPEN` for reading of a FIFO that
waits for a writer is not among them: the others run during it, as in ooRexx
([rule](r:bif.stream.open.fifo)), and neither are LINEIN, CHARIN, CHARS, LINES
and ARRAYIN waiting for input of a named pipe, also one opened as a stream of
records ([rule](r:bif.linein.transient)), nor CHAROUT and LINEOUT of a
megabyte or more or to a pipe or FIFO that has no room
([rule](r:bif.charout.apart)), nor SysFileCopy and SysFileMove of a file that
holds a megabyte or more ([rule](r:util.sysfilecopy.apart)), nor SysWait,
SysGetKey waiting for a key, and SysFileCopy from or to a named pipe or a device
such as a terminal ([SysWait](r:util.syswait.waiting),
[SysGetKey](r:util.sysgetkey.terminal), [SysFileCopy](r:util.sysfilecopy.waiting)),
nor SAY, CHAROUT, LINEOUT and the methods of `.OUTPUT` and `.ERROR` that wait for
room in the program's own standard output or standard error, once they have waited
10 to 20 ms ([rule](r:instr.say.halt), [rule](r:bif.charout.std.halt)), nor a trace
line or an error report that waits there as long.
SysFileSearch, SysDumpVariables, SysAddRexxMacro and SysLoadRexxMacroSpace on a
named pipe, and SysFileMove of one to another file system, still hold the others
up. Narrowed by the
owner on 2026-12-25, for `OPEN` and for LINEIN and CHARIN, and on 2026-12-26 for
streams of records; narrowed on 2026-12-28 for long writes and copies, and on
2026-12-30 for SysWait, SysGetKey and the copy of a named pipe, and for writes to
the standard streams.

## 17. Withdrawn

A HALT sent to an activity while others run during its nested wait is taken at
the activity's next clause, as in ooRexx, except as
[Deviation 14](r:conc.locks.deviation.14) says. Withdrawn on 2026-12-23.

## 18. Withdrawn

Two activities that busy-wait on each other inside nested constructs complete,
as in ooRexx, except as [Deviation 14](r:conc.locks.deviation.14) says.
Withdrawn on 2026-12-23.

## 19. Callback from a foreign thread

correxxt refuses callbacks through a call context from a thread that is
running no native call of the interpreter. It also refuses callbacks through
an attached context after its thread detaches. [The foreign-thread callback
rule](r:native.threads.context.deviation.19) specifies the result and when
the thread must wait. ooRexx aborts the process in these cases.

## 20. A wait nothing can end

A wait that no other activity, timer or call can end, such as the result of
a message never sent or a GUARD WHEN nothing can make true, is refused, exit
code 120, while no native code from outside the interpreter can run. ooRexx
blocks for ever. Such code is an external library a program loads, through
`::REQUIRES ... LIBRARY`, an `EXTERNAL` directive, `RxFuncAdd`,
`~loadLibrary` or a call by name of a function another process registered with
the API service, or behind a registered subcommand environment or a registered
exit, and it is the host of an embedding, which runs the program through
`RexxStart` or `RexxCreateInterpreter`, together with the libraries it
registers. Each may start a thread that attaches later and ends the wait, so
once one is present, correxxt waits as ooRexx does, for the rest of the run,
also after a library is dropped. Neither SIGINT nor SIGTERM ends such a wait
for the result of a message never sent, as Deviation 10 says of a wait for a
message. The libraries that come with correxxt, such
as RexxUtil, start no such thread and do not count, and the `rexx` command
runs a program with no host. A wait for the result or the completion of a
message whose method the waiting activity itself runs, and has not yet
replied from, is refused whatever was loaded: the message completes only when
that method returns, and the method is what waits. The refusal comes once
nothing else can run, after the other activities' output and errors, also
inside a message an attached thread sends or a routine an embedding host
calls. ooRexx blocks for ever there too.

## 21. Activities at program end

Program end does not wait for activities that termination-time UNINIT
methods start, REPLY continuations included, nor for any activity once the
main program ends with a refusal. ooRexx's such activities race its exit and
often print. A native call that any activity is in when a refusal ends the
program runs on, and holds the program's interpreter in memory until it
returns.

## 22. One schedule for racing activities

Activities switch only at slice ends, waits and ends, chosen by one
scheduler, so a short program whose ooRexx output depends on thread timing
gets one order here ([rule](r:conc.activities.deviation.22)), which ooRexx may
give rarely or not at all. This covers how a REPLY's sender and continuation
interleave and the clause at which a HALT from another activity lands.

## 23. Threads of native calls

Successive native calls of an activity that `REPLY` or `start` began may run on
different threads, and so may those of the main activity of a program that the
`rexx` command runs. A thread-affine extension then sees more than one thread,
and one thread may run the native calls of several activities. `RexxSetHalt`,
`RexxSetTrace` and `RexxResetTrace` naming the thread of a native call that has
returned therefore reach every activity whose native code has run on that
thread. ooRexx keeps each activity on one thread, so that the thread names that
activity alone. Once the program has ended, `RexxSetHalt` naming such a thread
answers 1, where ooRexx answers 0 and halts nothing.

The main activity of a program that `RexxStart` runs, and code that a host calls
through a thread context, stay on the thread that called, as in ooRexx.
`RexxStart` runs the program on another thread only where the calling one has
less than about half a mebibyte of stack left. Such an activity nests on the
stack of the host's thread. Calls, messages and `INTERPRET` take none of it. A
method that the interpreter itself calls does, and more of it than in ooRexx: the
compare method of a sort, `makeString`, `makeArray`, `hashCode` and an operator.
With 8 MiB of stack, a recursion through one of them ends with `11.1` after about
850 to 1,700 levels, and in ooRexx after about 4,200 to 9,500. The depth at which
recursion through native callbacks raises `11.1` differs too. The lower depth was
accepted by the owner on 2026-12-31.

## 24. A call context used by another activity

A native call context kept and used from another activity's call answers its
digits, fuzz, form and routine, and raises `98.983` for every other query
([rule](r:native.threads.context.deviation.24)).
In ooRexx some of those queries crash and others hang.

## 25. DO loop tests on a user comparison

When a DO loop's TO test or BY direction test calls a comparison method of an
object, the answer is read as a logical value, as WHILE reads one: `1` ends
the loop, `0` goes on, and anything else raises `34.901`. ooRexx ends the
loop only when the answer is the `.true` object itself, and goes on for any
other answer, a computed `1` included.

## 26. `=` at the debug pause after an empty DO

Entering `=` at the debug pause after a DO with no passes runs the DO again
and continues. ooRexx damages its record of open blocks and later raises
`10.1` at a valid END.

## 27. Withdrawn

A `.DebugInput` answer that is not a string is read alike by correxxt and
ooRexx r13878: an Array, a `MutableBuffer`, a stem, a directory, a class and
an object with only a `string` method each give the same result on both.
Withdrawn by the owner on 2026-12-13 (#1618).

## 28. A written entry or answer of the wrong class

A `.ROUTINES` entry written to a package that is not a routine is refused when
it is called, exit code 120. ooRexx does not check the object and crashes.
Not covered: a metaclass `NEW` that answers something other than a class
raises `SYNTAX 99.927` ([its rule](r:class.class.metaclass-new)), and a
native method run on a receiver of the wrong kind raises a trappable
`SYNTAX 98.901`, as [the rule](r:class.object.borrowed-native) says.

## 29. Withdrawn

An entry assignment with no value, such as `d~"A="()` on a Directory, a
StringTable or a Properties, removes the entry, as in ooRexx r14385
([rule](r:class.directory.unknown.no-value)). Withdrawn on 2026-12-26.

## 30. Withdrawn

A `STRING` method that answers an object with no string value: correxxt
reads the object as its default string value, as ooRexx does since r13624
([the answer rule](r:conv.string.answer)). Withdrawn by the owner on
2026-11-24 (ooRexx r13624, upstream #1743).

## 31. Withdrawn

Replaced by Deviation 36.

## 32. A NEW that answers another object

When a class-side NEW reached through `enhanced` answers an object it did
not build, that object comes back unchanged; ooRexx marks it enhanced, which
changes every object of its class, every String for example. A metaclass NEW
that answers a class that `subclass`, `mixinclass` or a `::CLASS` directive has
already completed, or a class of the library such as `Array`, while a class
with that metaclass is made, by `subclass`, by `mixinclass` or by a `::CLASS`
directive with METACLASS, is refused, exit code 120, where ooRexx rewires that
class in place.

## 33. Hash iteration order

A hash collection, a `Directory`, `StringTable`, `Properties`, `Table`,
`IdentityTable`, `Set`, `Bag` or `Relation`, yields its entries in the order
they were first put, and so does everything that lists or walks one. A `put`
that replaces the item of an index already there keeps the entry in its place,
and an entry that is removed and put again comes last. A `Directory` lists its
entries first and then the names that `setMethod` gave it, each in the order
they were put. Where several entries share an index or hold equal items, `at`,
`[]`, `remove`, `index` and `removeItem` act on the oldest of them, a method
that answers several of them lists them oldest first, and `uniqueIndexes`
answers the oldest index of each group. ooRexx yields the entries in an order
that its storage fixes, which is neither the order of insertion nor a sorted
order, acts on the newest of several entries at one index, and searches the
items in the order of its storage.

Which entries are yielded, and how often, is specified. Which stored indexes or
items a search compares, by `==` or `hashCode`, beyond those it must compare,
and how often, is not specified. When a method that a search sends, `==` or
`hashCode`, changes the collection being searched, which entry the search
finds, answers or removes is not specified either, and it may act on none of
them: a `removeAll` can answer an empty array while the entries under its index
stay. The order is not specified for the methods that `methods` and
`instanceMethods` list, for the variables that `.context~variables` and
`SysDumpVariables` list, and for the entries that the interpreter itself puts
in `.environment` and `.local`; the entries that a program puts there follow
the order above.

## 34. Withdrawn

`..` in a file name: in every name correxxt qualifies, each `..` removes
exactly the one component before it, as ooRexx does since r13878 (upstream bug
#2209).

## 35. Withdrawn

HANDLE: streams: a `HANDLE:n` stream reads and writes descriptor `n` for every
`n`, as ooRexx does since upstream bug #2166, ruled by the owner on 2026-11-21
(#857).

## 36. Strings and numbers are value-based

A String with no subclass and no enhancement, every number included, is
value-based: whether equal values are one object, whether `~copy` answers a
new object, and when a WeakReference to one clears are not specified, and
`objectName=` on one is refused, exit code 120. ooRexx keeps per-object state
on strings, so a name set on one value can appear on another.

## 37. SysStemSort writes back by tail

SysStemSort assigns the sorted values to the stem by tail. If a STRING
method run during the sort empties the stem, ooRexx writes into variables the
stem no longer holds and leaves it empty.

## 38. TO or BY after the FOR of DO OVER or DO WITH

`TO` or `BY` after the FOR count of a DO OVER or DO WITH raises `25.927`,
naming FOR and the keyword found. ooRexx raises the internal error `49.2`
with an internal code in its message.

## 39. A label spelled THEN

A label spelled `THEN` where IF or WHEN expects THEN raises `18.1` or `18.2`.
ooRexx raises `35.1` at the colon.

## 40. Buffered standard output

A standard output that is a pipe or a file is buffered and handed over
before a read, before the program idles, before an ADDRESS command, at 64 KiB
and at exit. For an instance that an embedding creates, exit is the
embedding's call to `Terminate`.
While it is buffered, the order of its text against what native
code writes to the same descriptor itself, an external routine, a handler, an
exit or the program that embeds the interpreter, is unspecified, except that
what native code wrote through C's standard streams before the program's text
lands before it. ooRexx writes each line at once, so here output still
buffered at a kill or crash is lost, and standard output and standard error
sharing one pipe interleave differently. The environment variable
`REXX_UNBUFFERED`, set to anything but the empty string, or `rexx -u`, makes
both streams unbuffered, which is ooRexx's order, and `.output~flush` hands the
buffer over from a program, ruled by the owner on 2026-11-15 (#721). A write
error on a buffered standard output is reported by the writes after the
hand-over that met it. Output that is still buffered when the program ends is
written then, so that write can wait for room, and need a halting signal of its
own, where ooRexx's program has already ended, or has taken that signal at a
write that waits. A halting signal that breaks that write off ends the run with
Error 4.1 and the code of an untrapped HALT, but the rest of the program has run
by then, so the program's later output, such as a line to standard error,
appears here and not in ooRexx. Where ooRexx's write that waits is a SAY, or the
HALT is not trapped, ooRexx stops there with the same code; where it is a
CHAROUT or LINEOUT under `CALL ON HALT` or `SIGNAL ON HALT`, ooRexx's trap takes
that signal and the program goes on to the exit code it reaches. These three
sentences were ruled by the owner on 2026-12-30.

## 41. A damaged compiled image

An encoded program image whose decoded bytes lack the image tag raises
`3.903`. ooRexx runs the partly decoded buffer as source, with unpredictable
results.

## 42. SysFork keeps the main activity alone

SysFork raises `SYNTAX 48.1` in a program that a host runs through the API, in
an activity other than the main one, in a method or routine that native code
calls, and in the main activity while another one waits beneath it for want of a
thread ([rule](r:util.sysfork.deviation.42)). ooRexx makes the child. In a child,
the other activities are gone, and an object whose lock one of them held gets no
`UNINIT` ([rule](r:util.sysfork.child.deviation.42)). In ooRexx a child with
other activities never ends. Ruled by the owner on 2026-12-30.

## 43. Named RexxUtil semaphores are refused

SysCreateEventSem and SysCreateMutexSem with a name, and SysOpenEventSem and
SysOpenMutexSem with a name other than the null string, are refused; unnamed
semaphores work. ooRexx shares named
semaphores between processes.

## 44. MAX and MIN round whole numbers

`n~min` and `n~max` with no arguments, and MAX and MIN with a whole-number
argument wider than NUMERIC DIGITS, round to the digits in force in both the
function and the method form, and decide LOSTDIGITS by the value. ooRexx
answers some integers unrounded, depending on how the number is held.

## 45. Bag hasItem with an unequal index

`Bag~hasItem` with an index unequal to the item answers 0. ooRexx answers
`.nil`.

## 46. Withdrawn

LINEOUT on a binary record stream: a LINEOUT that closes or only positions
completes the record the write position is inside of, as ooRexx does since
upstream bugs #1742 and #2170, ruled by the owner on 2026-11-21 (#857).

## 47. A DO count wider than NUMERIC DIGITS

A DO repetitor or FOR count wider than NUMERIC DIGITS raises `26.2` or
`26.3`, or LOSTDIGITS first when that is trapped. ooRexx refuses such a count
too while NUMERIC DIGITS is below 9. At 9 or more it runs the loop when the
count is an unquoted integer literal of at most 18 digits, written without a
sign, a leading zero, a decimal point or an exponent, or that literal's own
value carried unchanged through variables, arguments, returns and
collections.

## 48. Withdrawn

A write to a transient stream never seeks, and on a FIFO a write that follows a
still-buffered write, and a close after one, succeed, as in ooRexx since
upstream bug #2290.

## 49. Read and write positions

A persistent stream keeps separate read and write positions as the reference
manual describes, buffered or not: a relative SEEK moves from the position it
names. On an unbuffered stream, as the program's own standard output is, the
relative and from-the-end seeks of ooRexx land elsewhere. A relative SEEK that
names neither position, on a stream open for reading and writing, counts from
the read position. ooRexx counts it from the position that the last read, write
or SEEK used, and from the write position when there has been none since the
stream was opened. After a buffered stream for reading is closed and opened
again, ooRexx counts from where its last buffer ended, though its read position
is 1 then ([rule](r:bif.stream.deviation.49)). Ruled for a stream that is opened
again by the owner on 2026-12-25.

## 50. Withdrawn

A trace line that cannot be delivered stops `ADDRESS VALUE` and `PARSE` where
ooRexx stops them ([rule](r:instr.trace.result.address-value.refused),
[rule](r:instr.trace.result.parse.refused); #1617).

## 51. `.context~rs` inside INTERPRET

Inside an INTERPRET, `.context~rs` answers the same value as `.rs`. In ooRexx
it answers the caller's earlier value until the INTERPRET ends.

## 52. An ADDRESS target that fails

When a write to an output or error redirection target raises a condition,
that condition is raised whatever return code the command answered. ooRexx
raises it only when the command answered 0, and otherwise ends the clause
with the return code as if every write had succeeded.

## 53. Numeric rules from the reference manual

A comparison under NUMERIC FUZZ checks LOSTDIGITS whatever the signs, MAX and
MIN apply FUZZ to whole numbers, and a divisor is checked for LOSTDIGITS when
the dividend is zero. A LOSTDIGITS description renders its
operand the same way however it was produced. ooRexx departs from each of
these.

## 54. Withdrawn

CHARS and LINES on a transient stream answer alike on correxxt and ooRexx
r14152: `0` with `/dev/null` as standard input, and on a named pipe both wait
for a character, which the next read returns. See the [rule for
CHARS](r:bif.chars.transient) and the [rule for LINES](r:bif.lines.transient).
Withdrawn by the owner on 2026-12-19.

## 55. A stream opened WRITE

A stream opened WRITE reads nothing: reads fail with ERROR, CHARS and LINES
answer 0, and line positioning on a text stream is NOTREADY. ooRexx opens it
for reading and writing.

## 56. Line positions

A relative SEEK by line, and a LINEIN that gives a line, count line ends from
the start of the data, whatever an earlier character operation left. ooRexx
counts from a line number it tracks, which a character operation resets: after
one, a relative SEEK by line counts from the start of the data, and a LINEIN of
the line that `QUERY POSITION READ LINE` has just answered reads from the read
position and not from the start of that line. A LINEOUT that gives a line writes
at the start of that line in the same way, also on a standard output that is a
file opened for reading and writing, where ooRexx can write on another line after
a CHAROUT over the end of a line ([rule](r:bif.stream.deviation.56)). Ruled for
standard output by the owner on 2026-12-25.

## 57. QUERY POSITION by line

`QUERY POSITION ... LINE` answers the line the position is in, and 0 for a
READ stream's write position. ooRexx answers its tracked line number, which
counts the part line at the end of a first `charOut` as a whole line and leaves out
the line ends of later ones. On a standard output or error that the system appends
to a file, that number leaves out the lines that the file already had, which ooRexx
counts for a file that the program opens itself. Ruled for appended output by the owner on 2026-12-25.

## 58. LINES Count

`lines(name, 'C')` answers the lines that remain after the read position.
ooRexx's count can be wrong after a character read or a line positioning,
negative included.

## 59. An invalid SEEK

A SEEK below position 1, or of a READ stream's write position, answers 0,
raises NOTREADY and moves nothing, on standard output too. ooRexx answers a
position it did not check, or moves there: after a SEEK below position 1 on
standard output, what the program writes next can go over what is in the file.

## 60. Ctrl-Z is data

A `'1a'x` in a stream is data, at its end too. ooRexx treats a trailing one
as end of file when it places writes, and overwrites it.

## 61. LINEOUT on an APPEND record stream

On a record stream opened APPEND, LINEOUT completes the record at the end of
the stream. ooRexx can raise a bare `93` there.

## 62. Withdrawn

A CHARIN that reads nothing at the end, and a record-stream LINEIN that reads
nothing, leave the stream `NOTREADY` with the description `NOTREADY:EOF` on
correxxt and ooRexx r14152 alike. See the [rule for
CHARIN](r:bif.charin.end.state) and the [rule for
STREAM](r:bif.stream.description.end). Withdrawn by the owner on 2026-12-19.

## 63. COPY of a class, a RexxContext or `.RexxInfo`

Copying a class object, a RexxContext or `.RexxInfo` raises `93.970` on every
route. ooRexx copies them when the copy is reached through a scope override.

## 64. A failed trap handler call under SIGNAL ON SYNTAX

When the CALL a CALL ON trap makes fails under SIGNAL ON SYNTAX, the signal
happens at once and SIGL names the raising clause. ooRexx runs the next
clause first.

## 65. Withdrawn

RAISE RETURN and EXIT values, as in ooRexx r14327
([rule](r:instr.raise.result.condition)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 66. Frame name for a 16.1 inside INTERPRET

When a condition occurs in INTERPRET text and the SIGNAL ON trap for it names
a label that does not exist, the one PROGRAM frame of the 16.1 condition keeps
the program's name. ooRexx reports that frame's name as the null string.

## 67. The line a started message's error names

The error report of a started message names the line that raised the
condition. ooRexx's report races with the waiter's re-raise and often names
the waiter's line ([rule](r:conc.activities.deviation.67)).

## 68. UNKNOWN of a Stem subclass

A Stem subclass's own UNKNOWN method runs. ooRexx forwards the message to the
stem's value and raises `97.1`.

## 69. The method of a ::CONSTANT expression

The method that evaluates a ::CONSTANT expression is that directive's own,
with its own source. ooRexx joins every expression constant of a class into
one method, so its source and a run of it differ.

## 70. Variable lists run left to right

DROP, EXPOSE and PROCEDURE EXPOSE process their names and parenthesised
lists from left to right. ooRexx processes the parenthesised lists first, in
reverse order, then the plain names.

## 71. A USE ARG alias in `.context~variables`

`.context~variables` lists a USE ARG alias under the name it is reachable by.
ooRexx lists it under the name of the variable it aliases.

## 72. The string value of a variable reference

In every position that requires a string, a variable reference's string
value is the referenced value's, and NOSTRING is raised only when that value
has none. ooRexx uses the object name of the referenced value, its default
name unless one was set, and raises NOSTRING for it in most positions.

## 73. A standard descriptor closed at start

A standard output or standard error closed when the interpreter starts is
open on `/dev/null`, so writes to it succeed. In ooRexx they fail with `ERROR:9`
([rule](r:bif.lineout.deviation.73)).

## 74. Withdrawn

A stream opened WRITE on a file it can only write keeps APPEND and REPLACE, as
in ooRexx since upstream bug #2287 ([rule](r:bif.stream.open.write-only)).

## 75. A condition raised while its CALL trap is delayed

An correxxt CALL ON trap [holds and delivers conditions](r:cond.traps.delay)
as the reference manual describes. ooRexx can deliver a re-raised USER
condition after the next clause, and a SIGNAL ON in the handler can leave the
held condition undelivered. ooRexx can also deliver an explicit ERROR raised
again by its own handler, where correxxt ignores it. ooRexx drops a
USER or HALT condition that a `::routine` the handler calls raises again with
RAISE, or an internal routine with RAISE ... RETURN, where correxxt calls the
handler again when it returns; ruled by the owner on 2026-12-04 (#1310).

## 76. Package of an INTERPRET translation failure

The condition object of an INTERPRET that fails to translate names the
running package. ooRexx names another package object.

## 77. Withdrawn

A stem offers NOSTRING wherever a string is required, as ooRexx does
([rule](r:cond.nostring.stem)). Withdrawn by the owner on 2026-12-24 (#2124).

## 78. Withdrawn

A collection finds the very object it stores without sending it `==`, as ooRexx
does.

## 79. APPEND write positions

On a stream opened APPEND, every write goes after the last character, and
the write position cannot be moved into the file as it was when opened: such
a SEEK answers 0, and a CHAROUT or LINEOUT naming a position there writes
nothing, all NOTREADY. ooRexx moves the position there, and the write goes
after the last character as any other does. After a write, the write position
reported is just after the last character. ooRexx reports the position that
a CHAROUT start named, or that a SEEK set, moved past the characters written.

## 80. First SEEK of an unopened transient stream

The first SEEK of a transient stream that nothing has opened raises
`93.958`, as any positioning of a transient stream does. ooRexx answers 1.

## 81. A stem's STRING method

A stem's [`STRING`](r:class.stem.deviation.81) sends `STRING` to its default
value. ooRexx answers the default's name. SAY of the stem shows the default's
name on both interpreters, and SAY on an unset compound variable converts the
default object itself on both. A trace value line shows the default's name.
Narrowed on 2026-12-24, when Deviation 77 was withdrawn (#2124).

## 82. Withdrawn

A LINEOUT that closes a FIFO consumes no input and answers 0, as in ooRexx
r14327 ([rule](r:bif.lineout.close.fifo)).

## 83. Withdrawn

RAISE keeps its DESCRIPTION as ooRexx does: the string value of the
expression, taken at the clause, since ooRexx r13762
([the DESCRIPTION rule](r:instr.raise.description), #1241).

## 84. Emptying a Table during REMOVE

When an index's equality method empties its Table, Relation, Set or Bag during
REMOVE, or the argument's empties a Table, Relation, StringTable, Set or Bag
during REMOVEITEM, or a Relation's or Bag's REMOVEALL or a Bag's ALLAT, the
search ends and ITEMS stays 0. ooRexx answers -1 for REMOVE and REMOVEITEM, and
its REMOVEALL and ALLAT go on comparing with an object that is no stored index.

## 85. `.environment` per interpreter

Each interpreter instance has its own `.environment`, and an object passed
between instances through the native API is refused. ooRexx shares one
`.environment` between every instance in a process.

Each instance also has its own objects. A reference that native code got from
one instance names no object in another: passed as an argument there it is
omitted, a message sent to it answers `NULLOBJECT`, and any other call given
it answers as for `NULLOBJECT`. A reference that carries its value, an
integer, a string of at most 7 bytes or `.nil` (Deviation 95), is that same
value in every instance.
ooRexx keeps the objects of every instance in a process in one space, so an
extension that holds an object it got from one instance, as BSF4ooRexx does
for the objects it hands to Java, can use it from any other
([rule](r:env.objects.deviation.85)).

## 86. The API daemon

The rxapi daemon starts only when a program first needs it, and prints its
own messages. ooRexx starts it with every interpreter. Ruled by the owner on
2026-12-15 (#864). The daemon runs detached, in a session of its own, and is
no child of the program that started it, as ooRexx's is; narrowed to the start
and the messages (ooRexx r14252, upstream bug #2277).

Its directory (`REXX_API_DIR`) has to belong to the user and give no access
to anyone else. A directory the group or others can use is refused, and the
first attempt to reach the service, for a queue, a registration or the
macrospace, writes a line to standard error that says so
([the rule](r:util.macrospace.deviation.86)). ooRexx accepts such a directory.
A directory too long to hold the service's socket is refused the same way,
never exchanged for another, ruled by the owner on 2026-12-18 (#1829).

## 87. rxregexp refuses a pattern too large to compile

A pattern whose counts are too large for its automaton to be built, such as
`a{99999999999}`, is compile error 5 in correxxt. ooRexx uses memory until
it is killed. Narrowed by the owner on 2026-11-24 (ooRexx r13624, upstream
#2183 and #2184).

## 88. Extension calls that crash ooRexx

RegularExpression `match` or `pos` with no pattern, and `match`, `pos` or
`parse` after `uninit`, and SysWordexp of a word list it rejects raise a
condition. ooRexx crashes. The RegularExpression cases raise `SYNTAX 98.901`,
ruled by the owner on 2026-12-07 (#1396).
Narrowed for a missing group of SysGetgrnam and SysGetgrgid and for a
SockSelect entry that is no socket, which answer as ooRexx does (ooRexx
r14327, upstream bugs #2301 and #2302), and for a RegularExpression pattern
that nests groups too deep or has many alternatives (ooRexx r14345, upstream
bug #2321).

## 89. Line numbers of rewritten extension packages

`rxregexp.cls`, `socket.cls`, `streamsocket.cls`, `mime.cls`, `smtp.cls` and
the packages of the [Packages chapter](packages/index.md) are written for
correxxt, so a traceback through them names correxxt's
lines of them, their numbers and text, and an error the package raises may be
reported from another clause of it or from the caller. Codes and results match
ooRexx.

## 90. SysWordexp supports quoted word lists

SysWordexp separates words at unquoted spaces and tabs, removes single
and double quotes and backslash escapes, and keeps empty quoted words.
Inside double quotes it expands simple variable names, with or without
braces, from the interpreter's environment. An undefined name contributes
an empty string. A value inserted there stays part of the same word.

Command substitution, unquoted parameter expansion, parameter operators,
arithmetic, unquoted tildes, pathname patterns, comments and line
continuations raise `40.1`, as do malformed lists and embedded null
characters. The whole call fails if any word uses unsupported syntax.
Like ooRexx, the routine raises `40.1` for an empty argument and answers
an empty array for text that contains only spaces or tabs.
ooRexx also performs shell expansions, including command substitution.

## 91. Withdrawn

A command whose process was reaped before the wait answers RC -1 as an ERROR
on correxxt and on ooRexx r14327 (upstream bug #2284). See the
[rule](r:env.commands.rc.reaped).

## 92. The interpreter's own descriptors

The interpreter's own descriptors are numbered 1000 or above, and rxsock and
SysClose calls answer EBADF for them. In ooRexx a program can close them
([rule](r:rxunixsys.sysclose.deviation.92)).

## 93. rxqueue with no session

rxqueue run outside a Rexx program, with the session queue as its queue,
prints an error and exits 9. ooRexx exits 0 and the lines go to a queue no
later process reaches.

## 94. Withdrawn

A `tablei` given as the null string is an empty table on correxxt and on
ooRexx r14230, however the null string was produced. See the [rule for
TRANSLATE](r:bif.translate.tablei.empty.produced). Withdrawn on 2026-12-21.

## 95. A native handle used after its object is collected

An extension may keep a local object reference past the native call that
received it and use it in a later call: the reference names the same object
for as long as the object exists, as on ooRexx. A reference to an integer,
a string of at most 7 bytes or `.nil` that the reference itself carries
always names it. A reference whose object has since been collected ends
the program with exit code 120 and a message that the handle names no live
object. The API does not define such a use; ooRexx may reach the object that
replaced it. An address that is no reference at all may read as such a carried
value rather than be refused; ooRexx does not define that use either
([rule](r:native.calls.deviation.95)).

## 96. Version and library banners

The version banner (`rexx -v`, `rexxc`, and what `RexxGetVersionInformation`
returns) names correxxt, its version, the ooRexx version it follows and its
licence. The `MathLoadFuncs` banner names the library and correxxt's version.
Neither prints ooRexx's product line, copyright or licence lines.
`PARSE VERSION` and `RexxInfo` are unchanged.

## 97. ABS under a changed NUMERIC FORM

ABS writes its answer in the current NUMERIC FORM, whatever form was in force
when the same string was converted to a number before. ooRexx may answer such
a string as it was written: under NUMERIC DIGITS 3, `abs('0.0000001')`
answers `1E-7`, and after a change to NUMERIC FORM ENGINEERING it answers
`0.0000001` where correxxt answers `100E-9`.

## 98. Closing a standard stream

A close of the standard input is a logical close, as for a file, whether it is
a `CLOSE` command of STREAM or a call of CHAROUT or LINEOUT that gives no
string. The state is then `UNKNOWN`, and the next stream builtin that reads
from it, counts what is left in it (CHARS or LINES) or opens it opens it again
on the same input, so that later reads carry on. In ooRexx, a `CLOSE` has the same
outcome until the program first reads from the standard input; after a read,
ooRexx can lose the input not yet read. A CHAROUT or LINEOUT that gives no
string on the standard input leaves it in the `ERROR` state in ooRexx and
raises NOTREADY there, and LINEOUT answers 1.

## 99. Reading the standard output or error

A read of the standard output or the standard error, by CHARIN or LINEIN with
a count that is not 0, reads nothing and raises NOTREADY, whatever the stream
is connected to. ooRexx reads from such a stream when it is open for reading
as well, as a file opened for reading and writing is, and then answers the
characters there.

## 100. QUERY POSITION of a standard stream

`QUERY POSITION` of a transient standard stream answers the null string,
because a transient stream has no position. ooRexx answers 1.

## 101. Withdrawn

Which of the argument count and another fault of a native builtin or a
RexxUtil function is reported is unspecified ([the precedence
rule](r:conv.error.precedence)).

## 102. Withdrawn

Which of LOSTDIGITS and the error of the same operator is raised first is
unspecified ([the precedence rule](r:conv.error.precedence)).

## 103. TRACE() under ::OPTIONS TRACE ?

Under `::OPTIONS TRACE ?`, the TRACE builtin answers `?N` when the code
starts, as after the instruction `trace ?` at the start of a program: the
question mark turns interactive tracing on and the letter stays `N`, the
default. ooRexx answers the null string.

## 104. A pending CALL trap at an EXIT in an internal routine or INTERPRET text

When an EXIT inside an internal routine ends the program while a CALL trap is
pending, the routine of the trap is called before the program ends, as for an
EXIT in the main program, and it sees the variables of the routine that holds
the EXIT, with `SIGL` the line of the EXIT. The same holds for an EXIT in the
text of an INTERPRET in the main program, in an internal routine or in a
`::ROUTINE`, whose EXIT ends the routine with its own trap pending. ooRexx ends
the program, or the routine, without calling it
([rule](r:cond.traps.deviation.104)). Ruled by the owner on 2026-12-11, with
the INTERPRET case (#1353).

## 105. Access checks of started messages

A message sent with START is checked for PRIVATE and PACKAGE access as the
same message sent directly by the code that starts it. A method of a class may
start a private method of its own class, code of a package may start a PACKAGE
method of that package, and a PACKAGE method started from another package
raises `SYNTAX 97.3`. ooRexx raises `97.2` for every started private message
and `97.1` for every started PACKAGE message, whichever code starts it.

## 106. CONDITION('S') after a CALL trap's routine renames the condition

In the routine of a CALL trap, the option `S` of CONDITION answers the state
of the trap that caught the condition, also after the routine has changed the
`CONDITION` entry of its argument. ooRexx answers the state of the trap for
the condition that the entry names at that moment, and `OFF` when no trap has
that name as the entry spells it.

## 107. Number literals are ordinary strings

A string that names a number is the same string to every message, however it
was written or computed. `request('ARRAY')` sent to a number literal such as
`12` answers the array that `makeArray` answers. ooRexx answers `.nil` when the
number is stored as a whole number, as a whole-number literal or the result of
arithmetic is. Equal literals of a program share one stored value, so a quoted
`'12'` behaves the same way when the literal `12` was used before it. An item
of an `Array` whose `objectName` answers such a number is written as its digits
on both ([rule](r:class.array.makestring.objectname)). Narrowed on 2026-12-26,
when ooRexx r14327 wrote such an item as its digits too (#2244).

## 108. Withdrawn

A supplier that is not a Supplier: correxxt raises `SYNTAX 98.994` as ooRexx
does since upstream bug #2152, ruled by the owner on 2026-11-20 (#855).

## 109. String subclass instances are their characters

An instance of a subclass of `String` is read by its own characters wherever a
string, a number, a logical value or a whole number is needed, as receiver and
as argument, and as the operand of SAY; `REQUEST`, `MAKESTRING` and `STRING`
are not sent to it for that. ooRexx sends such an instance `request` with
`STRING` or `MAKESTRING` in many of these places, as an argument of a method,
an operator or a builtin function, as the receiver of the numeric and logical
methods and operators, `dataType` and `?`, as the operand of SAY, and in
`new`, so an override of either method can change what is read; elsewhere it
reads the instance's own characters, so one instance can answer differently to
`=` and to `==`. As the
message name of `send`, `sendWith`, `start`, `startWith` or `Message~new`,
ooRexx sends it `request('ARRAY')` instead and raises `SYNTAX 93.946`.

## 110. Instances follow every change to their class

An object sees every change made, at any time, to the methods of
its class, of that class's superclasses and of their mixin classes, by
`define`, `defineMethods`, `delete`, `inherit` and `uninherit`, also when the
object has methods of its own from `setMethod` or `enhanced` and when the
class has been changed before. ooRexx copies the method table into existing
instances. A `define`, `defineMethods` or `delete` sent to a class, even one
that changes nothing, does not reach the instances that exist already, and no
later change reaches them after it: not to the class, not to its superclasses
or their mixin classes, and not `inherit` or `uninherit`. An object given a
method by `setMethod` sees no later change to its class or to the classes
behind it. A class object sees no change to its metaclass or to the classes
behind it that is made after the class itself.

## 111. A REQUIRES name replaced at the first offer chooses the file

A security manager is sent `requires` for a `::REQUIRES` name or a
`loadPackage` name first with the name as it was written, and then, when
nothing was replaced, with the full name of the file found for it. A NAME
replaced in the information of the first message chooses the file: that file
is loaded, and the manager is not sent a second `requires` message for it, so
it is never asked to approve its own replacement. A NAME replaced in the
second message chooses the file as well. When the replacement names no file
that can be found, the error names the name as it was written, not the
replacement, so the mapping the manager made is not revealed. ooRexx uses a replacement made at the
first message only to look for a package that is already loaded under that
name and for a macro of that name; otherwise it sends the second message
with the full name of the file the program asked for, and loads that file.

## 112. Withdrawn

Array items of a loadPackage source are read through request, as in ooRexx
r14327 ([rule](r:class.package.loadpackage.items)). Withdrawn on 2026-12-26,
when the oracle answered every example of the Deviation as correxxt does
(#2244).

## 113. A message keeps a copy of its argument array

`Message~new` with the option `A` keeps a copy of the argument array, so later
changes to the caller's array do not reach the message, and the number of
arguments is the position of the last item present, as for `Object~sendWith`;
the array of arguments that `Message~sendWith`, `startWith` and `replyWith`
take is copied and counted the same way. ooRexx keeps the caller's array
itself and passes its size as the number of arguments, trailing empty
positions included, in all four.

## 114. Withdrawn

A metaclass NEW that answers an object that is not a class: correxxt raises
`SYNTAX 99.927` as ooRexx does since upstream bug #2164, ruled by the owner on
2026-11-20 (#855).

## 115. Withdrawn

A request('ARRAY') answer that is neither an array nor .nil: correxxt raises
`SYNTAX 93.961` as ooRexx does since upstream bug #2150, ruled by the owner on
2026-11-20 (#855).

## 116. A failing notification target is sent messageComplete once

When a `messageComplete` sent to a notification target of a started message
raises an error, that target is not sent `messageComplete` again. When the
message itself ended without an error, ooRexx sends it to that target a second
time; when the message ended with an error, ooRexx too sends it once.

## 117. delete ends a hiding at once

`define` with `.nil` puts a mark in the class's method table that hides the
name, and `delete` of that name removes the mark: from then on the name is
looked up in the classes behind. ooRexx keeps the name hidden after the
`delete` until the class's table changes again.

## 118. A List subclass is sent makeArray and request

An instance of a subclass of `List` is read as any other collection is
wherever an array is wanted: `DO OVER` and the collection methods that read a
collection through `makeArray` send it `makeArray`, and the methods and
instructions that read an argument array or a source through `request` with
`ARRAY` (`sendWith`, `startWith`, `Message~new` with the option `A`,
`Message~replyWith`, FORWARD with ARGUMENTS, `Method~new`, `Routine~new`,
`Routine~callWith`, `Package~new`, `loadPackage`, `Supplier~new` and `init`,
the `unknown` of a `Stem`, a `VariableReference`, a `Directory`, a
`StringTable` or a `Monitor`, `File~writeLines` and `File~searchPath` with a
path that is no string) send it `request`, so an override is used. ooRexx
sends such an instance neither message and uses the items it holds, unlike the
subclasses of the other collection classes. `DO OVER` treats a `List` that
`enhanced` gave methods of its own the same way, and ooRexx again uses the
items it holds ([rule](r:instr.do.deviation.118)); widened by the owner on
2026-12-11 (#1097).

## 119. A second cancel of an Alarm sends nothing

A notification target of an `Alarm` is sent `cancel` once, when the alarm is
cancelled while it is waiting; a second `cancel` of the same alarm sends it
nothing. ooRexx sends the target `cancel` once or twice for a second `cancel`,
depending on timing. Narrowed on 2026-12-26: ooRexx r14327 sent a `Ticker`'s
target `cancel` once in 600 runs, as correxxt does
([rule](r:class.ticker.cancel.again)).

## 120. previous of an index beyond the array answers the last item

`previous` of an index with a component beyond its dimension, one or all of
the components, answers the index of the last item in the order of `allItems`
whichever index is given, and `next` answers `.nil`. ooRexx answers an index
that depends on the position the beyond index names: in a 2 by 2 array holding
items at 1,1 and 2,2, `previous(4, 4)` answers 1,1 and `previous(5, 5)`
answers 2,2.

## 121. Queue put beyond the last item

`put` of a `Queue` or a `CircularQueue` with an index above the number of
items raises `SYNTAX 93.966` however far above it the index is, and the queue
keeps its items. ooRexx raises `93.966` or `93.918` according to the storage
the queue holds beyond its items, which its earlier history decides.

## 122. A right operand that is not a string is read once

A comparison operator, and the method of the same name, converts a right
operand that is not a string once. ooRexx converts the right operand twice for
the normal comparisons `=`, `\=`, `<>`, `><`, `<`, `>`, `<=`, `>=`, `\<` and
`\>` when the two operands are not both numbers.

## 123. isEmpty of a directory that holds only methods

`isEmpty` of a `Directory` agrees with `items`: it answers 0 for a directory
that holds a method of a name other than `UNKNOWN`, also when that is all it
holds, and 1 when `items` answers 0. ooRexx answers 1 for a directory that
holds only methods.

## 124. Withdrawn

An argument array answered by request is an Array, as in ooRexx r14327
([rule](r:class.object.request.array)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 125. A List operand is read in its own order

A `List` that `allItems` or `makeArray` answers for the argument of `putAll`,
`union`, `intersection`, `xor` or `subset` of a `Set`, or of those and
`difference` of a `Bag`, gives every item of the list, in the order of the
list. ooRexx reads it as it reads an `Array`, by `items` and then `[]` with
each position from 1 up to that number, so the members are what `[]` answers
for those values rather than the items of the list: an item can be missed and
`.nil` can become a member.

## 126. compareTo with an argument of another class

`compareTo` of a `DateTime`, a `TimeSpan` or a `File`, and every ordering
operator that sends it, raises `SYNTAX 88.914` when the argument is not an
instance of `DateTime`, `TimeSpan` or `File` respectively (an instance of a
subclass is one). The error follows the `isA` that is sent to the argument and
precedes every other message. ooRexx answers 1 or -1 for an argument of another
class, whatever the receiver is. The equality operators answer that such an
argument is not equal, as ooRexx does.

## 127. Adding a span to a DateTime keeps the offset of the DateTime

`DateTime + TimeSpan`, `DateTime - TimeSpan` and `TimeSpan + DateTime` answer
an instance that has the offset of the `DateTime` operand. ooRexx gives the
answer of `-` with a span, and of a span plus a `DateTime`, the offset of the
host's zone, so that the same arithmetic on one instant answers another
instant on a host in another zone.

## 128. A DateTime hash code follows the instant

`hashCode` of a `DateTime` is computed from the instant, so two instances that
`=` finds equal have equal hash codes whatever their offsets, and an instance
equal to another is found in a `Set` or `Table` that holds the other. ooRexx
computes it from the fields, so equal instants at different offsets have
different hash codes.

## 129. elapsed lies between two instants

`elapsed` of a `DateTime` answers the span from the instant the receiver
stands for to the current instant, so the offset of the receiver does not
change it: two instances of one instant answer the same span, within the time
between the two calls. ooRexx subtracts the fields of the receiver from the
host's current local time, so the answer moves by the difference between the
offset of the receiver and the host's.

## 130. Whole-number arguments of DateTime and TimeSpan are read as a builtin's are

A method of `DateTime` or `TimeSpan` that reads a whole number (the fields and
the offset of `new`, the offset of `today`, of the `from` methods and of
`toTimezone`, the years of `addYears`, the days of `fromBaseDate`, the seconds
of `fromTicks`, and the count and the parts of `TimeSpan` `new`) reads it as a
whole-number argument of a builtin is read ([the form rule](r:conv.whole.form),
[the digits rule](r:conv.whole.digits)), with the method's own error for a value
those rules refuse: `2017.0`, `2.017E3` and `'2017 '` are 2017,
`2017.0000000001` is refused, and `2017.00000000000000000001` is 2017. ooRexx
reads some of these forms as an error, `2017.0` for a year among them, reads
`2017.0000000001` as year 1, accepts `1.0000000001` for an hour, and rounds the
days of `fromBaseDate` to nine digits.

## 131. An instance whose init never ran is zero

An instance of a subclass of `DateTime` or `TimeSpan` whose `init` did not
forward to the superclass, and so never gave it a value, is the first moment
of the class with the offset 0, or the span of no time, and every method of
the class works on it as it works on that value. ooRexx raises errors from
most of its methods, or answers text that is no value.

## 132. The ISO reader and the span reader are strict

`fromUtcIsoDate` and `fromStringFormat` of `TimeSpan` refuse with `SYNTAX
88.918` every string that is not exactly one the writing methods can produce
(for `fromUtcIsoDate`, the forms that `utcIsoDate` gives, and in addition a
fraction of one to six digits or none and the offsets `+00:00` and `-00:00`). A
blank anywhere, an offset whose minutes are above 59 or whose hour or minutes
have one digit, a fraction of seven digits, a point with no digits after it, and
a `Z` or an offset followed by anything are refused; so are, for a span, an
hour, minute or second that is out of range or written with one digit, days with
a leading zero or the days `0.`, a plus sign, and a minus sign before a span of
0. ooRexx accepts most of these spellings and reads them in its own way,
`+02:60` as `+03:00` and `24:00:00.000000` as one day.

## 133. A negative span under an hour keeps its sign

`fromStringFormat` of `TimeSpan` answers a negative span for the text of a
negative span of any size, `-00:01:30.000000` included. ooRexx answers the
positive span when the span has no days and no hours.

## 134. The lines of a method's source do not change when read

`source` of a `Method` answers an array with the same lines every time it is
sent, however often it was read before: an empty last line of the source, of a
`::METHOD` section or of what `new` or `newFile` is given, is left out once,
when the method is made, and no read drops another. ooRexx drops one more
trailing empty line after each read, until the last line is not empty, so the
answers get shorter; when every line of the source is empty, the number of lines
it answers changes from read to read, up as well as down, and a read can answer
a line that is not in the source. `source` of a `Routine` does the same.

## 135. An object whose init never ran raises an error

A class that a program declares as a subclass of `Alarm`, `Ticker`,
`RexxQueue`, `Supplier`, `StreamSupplier` or `Stream`, whose `init` does not
send `init` to its superclass, makes an object that is not set up, and every
instance method of the class other than `init` that the object is sent raises
`SYNTAX 98.901`, but for `supplier` of a `Supplier` or `StreamSupplier`, which
answers the receiver. ooRexx differs as follows.

* `Alarm`: `attachment`, `canceled`, `cancelled` and `scheduledTime` answer
  without an error, `triggered` answers the string `TRIGGERED`, and `cancel`
  raises `SYNTAX 34.902`.
* `Ticker`: `attachment`, `canceled`, `cancelled` and `interval` answer
  without an error, and `cancel` raises `SYNTAX 88.914`.
* `RexxQueue`: `delete` answers `9`, and `get` and `set` answer `NAMED_QUEUE`,
  without an error. The other methods raise `SYNTAX 98.901` as correxxt does.
* `Supplier`: the first `allItems` or `allIndexes` raises `SYNTAX 98.901`, as
  in correxxt, and a later one of either answers an empty array. The other
  methods raise `SYNTAX 98.901` as correxxt does.
* `StreamSupplier`: `available` answers without an error, `allIndexes` and
  `allItems` raise `SYNTAX 34.3`, and `index`, `item` and `next` raise `SYNTAX
  34.901`.
* `Stream`: `string` answers `STREAM_NAME`, `close` answers no value, and the
  other methods raise `SYNTAX 48.1`.

## 136. A copy of a MutexSemaphore is free

`copy` of a `MutexSemaphore` answers a new semaphore that no activity owns,
whether the original is free or owned, and by which activity and how many times.
The two are separate from then on. ooRexx gives the copy the owner and the
count of the original, and a copy that another activity owns stays owned after
that activity ended, so that no activity can acquire it.

## 137. An empty TMPDIR is as an unset one

`temporaryPath` of `File` answers `/tmp` when the environment variable `TMPDIR`
is set to the null string, as it does when it is not set. ooRexx answers a
`File` for the null string.

## 138. allItems after a second init of a Supplier

`init` sent again to a `Supplier`, a `StreamSupplier` included, also drops the arrays that an earlier
`allItems` or `allIndexes` collected, so the next call of either collects the
entries of the new arrays. ooRexx answers the arrays collected before the
`init`.

## 139. The size of a stream that another stream wrote to

A `Stream` answers `query('size')`, `chars` and `lines` for the file as it is
when it is asked, also after data that another stream on the same file wrote
and flushed. ooRexx answers the size that the stream found when it first read
or was first asked, so that its size and `chars` do not count the data written
since, and its `lines` can miss it.

## 140. A supplier of a stream read part of the way into a line

The `supplier` of a `Stream` that was read part of the way into a line is at
that line, with the number of the line as its index and the rest of the line,
as a plain `lineIn` answers it there, as its first item. ooRexx answers the
whole of the line when the read position is in the first line. It sends
`lineIn` with the number of the line, where this book sends it with no
argument.

## 141. The argument string of a program that rexx -e runs

A program that `rexx -e` runs gets its argument string built as a program in a
file gets it: the words after the text, joined by one blank, less the empty
words at the head. ooRexx drops one leading blank of that string when it is
longer than one character, so that the words `' '` and `x` give it `' x'`
where a file gets `'  x'`.

## 142. A copy of a Stream

A copy of a `Stream` is a new stream that has the name of the original and is
not open, as any new stream with that name is; the original is unchanged, and
the copy and the original do not share a read position. ooRexx's copy shares
the original's internal state, and the process ends abnormally when it ends.

## 143. Withdrawn

A REGISTERED routine whose entry is not a classic function, as in ooRexx r14327
([rule](r:dir.routine.registered.entry)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 144. LINES of a standard stream in normal mode

LINES with a name that denotes the standard input, output or error stream, and
no option or an option other than `C`, sends the message `LINES` to that entry
of `.local` and answers 0 when the string value of the answer is a number
equal to zero and 1 otherwise, whatever the answer is: `abc`, `1.5`, `1E10`
and a whole number of more than nine digits answer 1, and so does an object
that is not a string whose string value is one of these, such as an Array.
ooRexx answers each of
these as the object answered it, an object that is not a string included.

## 145. Withdrawn

When `open` with `BINARY` and no `RECLENGTH` raises `SYNTAX 93.0`, the stream
is `UNKNOWN` afterwards, as in ooRexx since upstream bug #2298
([rule](r:bif.stream.open.binary.failed)).

## 146. A command string with a NUL character

A command string that holds a NUL character is not run, in any native
environment: the command raises FAILURE with the return code 127. ooRexx cuts
the string at the NUL and runs the part before it.

## 147. A file without a #! line that a PATH search finds

ADDRESS PATH runs an executable file that its search of `PATH` finds and that
has no `#!` line with `/bin/sh`, which reads it as a script, as a shell does.
ooRexx cannot run such a file and answers FAILURE with the return code 127.

## 148. The descriptors that a command inherits

A command inherits no descriptor that the interpreter opened for its own work;
descriptors 0, 1 and 2, and any that the interpreter was started with, are
passed on. ooRexx also passes two descriptors that the interpreter itself
keeps open, so that a command sees two more open descriptors than the three of
the program.

## 149. Withdrawn

An `export` or a `set` with an empty name, such as `export =3`, is run by the
environment on correxxt as on ooRexx, so that `sh` answers 2 for `export =3`
where it is dash and `PATH` answers 127. See the [rule for an empty
name](r:env.commands.export.empty). Withdrawn by the owner on 2026-12-24.

## 150. An INTERPRET in a line read at an interactive trace stop

The clauses of a string that an INTERPRET in such a line runs are not traced,
like the rest of the line, and no stop follows them. ooRexx traces them and
stops after each of them before the interpreter reads the next line.

## 151. A RAISE in a line read at an interactive trace stop

A RAISE without RETURN that becomes the line's error, whatever its condition,
also one in an INTERPRET in the line or in an internal routine that the line
calls, is reported as any error of the line is, and tracing, the stops and the
program's traps go on as before. In ooRexx the clauses that follow are no
longer shown, and the program may run on without a stop. ooRexx also reports
the error of a later clause as an error of a typed line: no trap takes it, and
the program ends with return code 0. A RAISE with RETURN is not part of this
Deviation ([rule](r:env.debugging.deviation.151)). Widened by the owner on
2026-12-09 to RAISE HALT (#1398), and on 2026-12-10 to a RAISE of any
condition (#1509).

A RAISE HALT typed in a FINALLY-protected block with no local CATCH acts at
the stopped clause. The FINALLY runs before the caller catches error 4.
ooRexx resumes the body and runs the FINALLY at the end of the block.

## 152. An empty line after a line that failed as it was read

An empty line that follows a line that failed as it was read, such as
`trace 1.5`, whose setting does not exist, or an expression that cannot be
parsed, goes on to the next stop. ooRexx ends interactive tracing at that empty
line, and it reports the error of a later clause as one of a line read at a
stop, so that no trap takes it and the program ends with return code 0.
Widened by the owner on 2026-12-18 to the error of a later clause (#1942).

## 153. A damaged compiled image is refused

An image that has bytes after its end and one that has any changed byte of
the decoded image after its `#!` line are refused with `3.903`, rc 253 (the
image carries a SHA-256 digest of everything after its header), and an encoded
image whose base64 text does not decode whole is refused with `3.905`, rc 253.
ooRexx runs an image with bytes after its end and ignores those bytes, ignores
some changed header bytes, crashes on other changed header bytes, and refuses
an encoded image cut inside a group of four with `3.903`.

## 154. An entry that SysFileTree cannot examine

An entry of a directory that the program may read but not search is left out
of the listing, and a symbolic link that points to nothing is listed as a
file with the data of the link itself and the kind `l`. ooRexx lists both
with the date, size and permissions that it left from another entry.

## 155. Withdrawn

SysFileCopy protects the target, as in ooRexx r14327
([rule](r:util.sysfilecopy.target)). Withdrawn on 2026-12-26, when the oracle
answered every example of the Deviation as correxxt does (#2244).

## 156. SysSetPriority changes the priority of the process

SysSetPriority changes the priority of the whole process, whichever activity
calls it, so that every activity, running or started later, and every command
started afterwards has the new niceness. ooRexx changes the priority of the
system thread that runs the calling activity.

## 157. Withdrawn

SysWait answers `-1` when the program has no child process to wait for, on
correxxt and on ooRexx r14327 (ooRexx r14252, upstream bug #2277). See the
[rule](r:util.syswait.no-child).

## 158. A semaphore function with a handle that names no open semaphore

A RexxUtil semaphore function called with a whole number that is not the handle
of an open semaphore, such as the handle of a closed semaphore, a handle that
arithmetic has rounded, a number that no call answered or the handle of an open
semaphore of the other kind, answers `6` and changes no semaphore. A handle
carries the kind of its semaphore and a generation, so that a stale handle
never names a semaphore that reuses its place, and a number whose text is not
exactly a live handle, a handle that is spelled again included, names no
semaphore. ooRexx answers `6` for a closed handle, a rounded one and a number
that no call answered as well. It uses the handle of a semaphore of the other
kind as that semaphore, so that a post, a reset or a close acts on it, and
SysRequestMutexSem with an event semaphore's handle answers `121`. It reads a
handle that is spelled again as the handle, and the handle of a closed
semaphore can name a semaphore created later. Narrowed on 2026-12-26, when
ooRexx r14327 answered `6` for the closed, rounded and unknown handles (#2244).

## 159. A save onto a file that may not be written

A save of the macrospace onto a file that is there and may not be written
answers `5` and leaves the file as it was. ooRexx answers `5` too, and keeps
or removes the file depending on the calls the program made earlier.

## 160. Withdrawn

A GUARD WHEN on a compound variable or a stem: ooRexx r13532 evaluates the
condition again when another activity assigns to or drops a tail it names (SF
#2167), so the wait ends there as it does in correxxt.

## 161. SysSleep and whitespace after the sign

SysSleep reads its delay as a Rexx number, so that whitespace (a blank or a
tab) may follow the sign: `'+ 0.5'` pauses for at least half a second, and `'-
1'` is a negative delay, which raises `SYNTAX 88.907`. ooRexx answers `0` at
once for any delay with whitespace after its sign, without a pause and without
the range check.

## 162. A second init of an Alarm or a Ticker

An `init` sent to an `Alarm` or a `Ticker` after the one that `new` sent,
with a number of arguments that `init` accepts, whatever their values, raises
`SYNTAX 93.963` and leaves the object as it was: still set or still
cancelled, with its first time, interval, target and attachment. ooRexx sets
the object up again, without stopping the first setting, and crashes when a
ticker that runs is set up again. The code was ruled by the owner on
2026-12-07 (#1396).

## 163. A failed init of a DateTime or a TimeSpan

An `init` sent to a `DateTime` or a `TimeSpan` that raises an error leaves the
receiver as it was: every argument is checked before anything is stored.
ooRexx stores part of the arguments first. A `DateTime` keeps the new date
when its offset is out of range, with the offset stored as given, and a
`TimeSpan` keeps an argument that is not a number as its span, so that the
span then raises errors of its own. correxxt's `TimeSpan` does the same
until #47's `TimeSpan` task lands (#441).

## 164. The error number of SysGeterrno and SockSock_Errno

The error number that `SysGeterrno` and `SockSock_Errno` answer belongs to
the activity. A failing call of the library sets the number of its activity, a
call that does not fail leaves it as it is (a lookup of a user, group, service
or host sets it to `0` first), and nothing else changes it: not a later clause
of the activity that is no call of the library, and not any call on another
activity. A program may read it in a later clause after a failed call, and
cannot lose it to another activity between the two. ooRexx answers the C
library's raw error number of the process, which any later clause on any
activity can overwrite, even after a successful call: the number a program
reads in a later clause, or while another activity runs, is whatever call set
it last.

## 165. A 0 byte as the letter of a DATE option or informat

A 0 byte as the first character of the `option` or the `informat` of `DATE`
or `TIME` is a character that is no letter, and is refused like any other: the
`option` of `DATE` with an `osep` raises `SYNTAX 40.44` as `Q` does, and the
`informat` with an `isep` raises `SYNTAX 40.904` as `Q` does. ooRexx tests the
letter against the set of letters as a search of a C string does, which finds
a 0 byte in every set: a 0 byte `option` with an `osep` raises `SYNTAX 40.904`
and a 0 byte `informat` with an `isep` raises `SYNTAX 40.44`.

## 166. Trace lines of code already running when native code first switches the trace

When native code first turns the external trace of the interpreter, or of one
activity, on or off, each run of a program, method, `::ROUTINE` or internal
routine that an activity had begun, a caller that waits for a call to return
included, may print fewer trace lines than the trace asks for until that run
ends. It can leave out the `>K>` lines of a `DO` or `LOOP` header for `TO`,
`BY`, `FOR`, `OVER` and `WITH`, and the `>L>`, `>V>`, `>E>`, `>O>`, `>P>` and
`>A>` lines that `TRACE I` asks for once it is set at an interactive pause. A
line is left out only at a clause where the setting the run began under, as
the run's own TRACE instructions change it, did not print that line. Code
entered after that first request prints every line. ooRexx prints every line
in both.

## 167. The line of a position after a last line with no line end

The line that a position is in is one more than the number of line ends before
it, for the write position as for the read position. For data `ab`, `cd` and
`ef` with no line end after `ef`, `QUERY POSITION WRITE LINE` at the write
position just after `ef` answers 3, and so does a `SEEK` by `LINE` past the
last line. ooRexx answers 4 for the write position, and 3 for the read position
at the same character; its `LINEOUT` at that write position continues line 3.

## 168. A tab between the options of a stream command

A tab is whitespace in every part of a command of `STREAM` and of the
`Stream` methods `command`, `open`, `position`, `seek` and `query`: it separates
the words of the options as a blank does, and a command may begin and end with
one. ooRexx accepts a tab after the word that names a command, and raises
`SYNTAX 93.0` for a tab between or around the options that follow it.

## 169. Withdrawn

The `SYNTAX 98.973` that a clause reading the bytes of such an answer raised:
the answer counts as none, and the clause reads the default string value
([the answer rule](r:conv.string.answer)). Withdrawn by the owner on
2026-11-24 (ooRexx r13624, upstream #1743).

## 170. Withdrawn

A builtin's conversion of its arguments is part of its checks, and a call with
no fault converts them from the left before the checks, as ooRexx does
([the conversion rule](r:bif.index.call.convert)); no difference remains.

## 171. QUERY POSITION SYS of a stream just opened for reading

`QUERY POSITION SYS` of a stream that has just been opened for reading, before
anything is read or positioned, answers 0, the host's offset when nothing has
been consumed. ooRexx answers the size of the file.

## 172. Withdrawn

A list entry that holds nothing: current ooRexx refuses an omitted item to
`put` and `insert`, as correxxt does, so no such entry exists.

## 173. IsString answers true for every String

The native API's `IsString` answers true for every instance of String, a number
that an operator made included, so equal strings get the same answer however
they were made. ooRexx answers false for a number that an operator made and for
some numbers written as literals, such as `12`, `'12'` and `10000000000`, whose
internal form is a number object rather than a string, and true for others,
such as `3.5` and `'0'`. The same test decides whether the native API's
`DecodeConditionInfo` reports the description of a condition object whose
`DESCRIPTION` entry was set to a number, as a program may set it in a condition
directory: correxxt reports it for any instance of String, where ooRexx
reports none for a number such as `2 + 3` or `12`. So does whether `Message~result` takes
the `CODE` of a changed SYNTAX condition object: correxxt takes any instance of String
that names an error number, where ooRexx raises `SYNTAX 93.983` for a number an
operator made, such as `40.1 + 0`. So does whether a condition object that the
native API's `ThrowObject` throws, and that nothing takes, is reported as
`SYNTAX 4.901` with its description: correxxt does so for a description that is
an instance of String and not null, a number an operator made and a number
written as a literal such as `12` included, where ooRexx reports `SYNTAX 4.1`
for such a number, as `ThrowObject` does not convert the description. An
instance of a subclass of String, which `IsString` refuses, is `SYNTAX 4.1` on
both. `THROW` converts its description, and reports `4.901` on both. So does
whether the native API's `Throw` takes
a number as its description: correxxt takes one, where ooRexx raises
`SYNTAX 93.982` for a number such as `1 + 2`. Ruled by the
owner on 2026-11-21 (#891), and for THROW on 2026-11-29, narrowed to `ThrowObject`
on 2026-12-03 (#1241).

## 174. An operand made by an operation takes part with the digits it shows

An operand that an earlier arithmetic operation produced takes part in the next
one with the digits of the number it is written as, trailing zeros included, as
a literal with the same characters does. ooRexx keeps such a result as its
significant digits and an exponent and carries that form into the next
operation, so a product or a sum rounded at NUMERIC DIGITS can differ: under
NUMERIC DIGITS 18, `999999999 * (9999E8 + 0)` is `9.99899999000100000E+20`
here, as `999999999 * 999900000000` is, and `9.998999990001E+20` on ooRexx.
Ruled by the owner on 2026-11-14 (#522).

## 175. LOSTDIGITS counts the digits an operand made by an operation shows

The digits that LOSTDIGITS counts in an operand that an earlier arithmetic
operation produced, in an arithmetic operation or a numeric comparison, are
those of the number it is written as, trailing zeros included. ooRexx counts the
significant digits of the form it keeps, so `'1E3' + 0` made under NUMERIC
DIGITS 20, written `1000`, raises LOSTDIGITS as an operand under NUMERIC DIGITS
3 here, in `v + 0` and in `v > 5` alike, and raises nothing on ooRexx. Ruled by
the owner on 2026-11-14 (#554).

## 176. A callback after the embedding ends the interpreter

A thread that stays attached after the embedding calls `Terminate` can still
make callbacks through its context, and each one is refused: it answers the
failure value of the member, runs nothing, and does not wait. The interpreter
no longer exists once `Terminate` returns. ooRexx runs such a callback and
answers its result.

The thread context that `RexxCreateInterpreter` gave the creating thread is
refused in the same way once `Terminate` has been called, also while a call
that the creating thread made through it earlier is still running. ooRexx runs
a call through that context while the earlier call is still running, and ends
the process with an uncaught exception where no call was running when
`Terminate` returned. A `Terminate` from another thread returns only once
such a call has answered; ooRexx's returns at once, and the call goes on to
its end. This paragraph was ruled by the owner on 2026-12-29 (#2413).

## 177. An attached thread's context used from another thread

`DetachThread`, `HaltThread` and `SetThreadTrace` called through an attached
thread's context from any other thread return at once and do nothing, and so
does a second `DetachThread` from the thread that attached it. The attachment
stays as the first detach left it, or as it was, and the call never waits for
a message the attached thread runs. Halting or tracing the interpreter from
another thread remains the work of the instance's `Halt` and `SetTrace`.
ooRexx aborts the process or hangs in these cases.

## 178. A message from an attached thread stops the activity it interrupts

While a message that a thread attached to the interpreter sends runs, the
activity that was running when it arrived, the main program or another, makes no
progress in Rexx clauses. The message runs at that activity's next clause
boundary, or during a wait of the activity, such as `SysSleep`, a semaphore's
`wait`, a guard or a message's `result`, or during a call it makes into a native
library that is not built into the interpreter. The activity goes on only once
the message has finished, even where its wait or its call ended first. A message
that arrives while another runs is held until that one has returned, waits or
calls into such a library, the earliest held first, and so is a call back into
the interpreter that a routine of such a library makes then, among the messages
in the order they arrive. A message that arrives while another waits runs on top
of it, and the earlier goes on only once the later has finished; a library
routine's call back runs beside it. A message the thread sends with
`SendMessage` or one of its variants, whose method needs at its entry a guard
lock that a stopped activity holds, waits for the lock as in ooRexx: nothing of
the message has run yet, so the interpreter sends it again, in the place in the
lock's queue that its wait took when it began, and `TRACE` announces its
method's entry once. A guard lock that a stopped activity acquires after a
message began to wait for it counts from then as one it holds. Any other wait
for a guard lock counts as one of a message that has begun: a wait in a method
or routine the message's own code reaches, and a wait of a routine the thread
calls with `CallRoutine` or of a method that another of the thread's API calls
sends to, such as the `MAKESTRING` that `ObjectToString` sends. Once a message
has begun, a wait of it for something only a stopped activity can give never
ends. Where it waits for a guard lock that such an activity holds and no other
message does, or for the completion of a message whose send such an activity
runs, directly or through a chain of such waits, the wait is refused at once as
Deviation 14 refuses an inverted wait: the thread's send answers nothing, and
the program, which runs on to its end, ends with exit code 120. Any other such
wait, such as a `GUARD WHEN`, a semaphore's `wait` with no timeout, or a wait
for a guard lock another message holds, goes on for ever. Once it has waited
five seconds, and nothing else is left that could end it, a line on stderr says
so and says how many seconds it has waited: no activity is ready, none is asleep
but one a message stopped, no message is held or to be sent again, and no call
is in flight but those the waiting messages run above. A stopped activity's
sleep does not hold the line back, since the activity cannot go on when it
wakes. A wait that another sleeping activity or a call in flight may still end
is not reported until they are gone. A loop that polls for such a change runs
for ever, and nothing is said. ooRexx runs each attached thread's messages on
that thread, alongside the other activities, and each such program completes.
Issue #681 tracks doing the same. Holding a library routine's call back with the
messages was ruled by the owner on 2026-12-11 (#765).

## 179. Withdrawn

The language level: correxxt implements level 6.07, the level of ooRexx, and
reads 6.07 where ooRexx does, the required level of a compiled image included.
Ruled by the owner on 2026-11-27 (#804).

## 180. Withdrawn

ERRORTEXT's argument: correxxt takes an error code `nn.nnn` as ooRexx does,
ruled by the owner on 2026-11-19 (#796).

## 181. A TRACE in a string that an INTERPRET in a typed line runs

A TRACE instruction or a call of the TRACE function with an argument in a
string that an INTERPRET in a line read at an interactive trace stop runs takes
effect, a number included, and ends the stop, as in the line itself. ooRexx
ignores the instruction there, as the ANSI standard (8.3.26) ignores a TRACE
instruction in program source while interactive tracing is on, so that
`interpret 'trace off'` leaves tracing and the stop as they were. Ruled by the
owner on 2026-11-16 (#758).

## 182. A routine or method called from a line typed at a trace stop runs untraced

A routine or method that a line read at an interactive trace stop calls shows
no clause and takes no stop, and a TRACE instruction in it is ignored. A method
that the line starts runs on an activity of its own and is traced as it would
be in the program. ooRexx traces the routine and stops after its clauses,
reading a line at each. The ANSI standard (8.2.4) has no tracing while the line
runs. A SIGNAL in such a routine stays in the routine, so the label it reaches
and the clauses after it run untraced as well, until the routine returns to the
line (#1531). Ruled by the owner on 2026-11-16 (#758).

## 183. Built-in method arguments are read as strings

The option of `Stream`'s `arrayIn`, `makeArray` and `arrayOut` is read as a
string argument, as the option of `open` is: through its `makeString` method,
so an object whose `makeString` answers `L` or `C` is that option, and an
object with no such method, `.nil` among them, raises `SYNTAX 88.909`. ooRexx
sends the option `caselessStartsWith` and raises `SYNTAX 97.1` for any object
that is no string and for `.nil`, whatever its `makeString` answers.

`DateTime` converts calendar and time fields, numeric offsets and amounts,
and the text for ordinal and week-number dates before using them. ooRexx
sends comparisons, `RIGHT`, `*` or `CONTAINS` to the original arguments,
which can raise `SYNTAX 97.1` even for objects that supply valid text
([example](r:class.datetime.deviation.183)).

`Alarm` and `Ticker` use a time object's string value as the number of
seconds. ooRexx sends the original object a message for this form and can
raise `SYNTAX 97.1` even when the conversion gives a valid number.

`Object~send`, `sendWith`, `start` and `startWith`, and `Message~new`, can
take a message name from an object that supplies a string when its array
conversion gives no array. ooRexx ends with `SYNTAX 93.972` when the array
conversion fails.

`Validate` compares the converted string in its numeric and logical checks.
ooRexx compares the argument object itself. An object that supplies valid
text can therefore raise `SYNTAX 97.1` in a numeric check or `SYNTAX 88.927`
in the logical check, depending on the comparisons the object answers.

`CommandInput~lineIn` reads its count through the required-string protocol
before comparing it with `0` and `1`. ooRexx refuses an object with
`SYNTAX 93.963` even when its conversion gives one of those values.

`TimeSpan` checks and computes with the converted number in multi-part
constructors, conversions from days through seconds and additions from weeks
through seconds. ooRexx sends comparisons and multiplication to the argument
itself, which can raise `SYNTAX 97.1` even when it supplies a valid number
([example](r:class.timespan.deviation.183)).

`RexxQueue~init` and `set` read a supplied name through `REQUEST('STRING')`
before uppercasing it. ooRexx sends `UPPER` to the name object, which raises
`SYNTAX 97.1` for an object with `makeString` alone.

`CommandContext~raise('SYNTAX', code)` sends a non-string code object
`REQUEST('String')` and uses the returned string as the code. ooRexx sends
`DATATYPE('N')` and `POS('.')` directly to the code object. An object that
can supply valid code as text can still raise `SYNTAX 97.1` in the handler
if it lacks a method ooRexx sends, and an object that supplies no text,
which correxxt refuses with `SYNTAX 93.986`, raises `SYNTAX 97.1` there too.
A variable name that `getVar`, `[]`, `setVar`, `[]=`, `hasVar` or `dropVar`
takes, and the condition name of `raise`, are refused with `SYNTAX 93.985`
and `SYNTAX 93.938` when what their `REQUEST('String')` answers is no string.
ooRexx sends that answer `LEFT` for a variable name and `SPACE` for a
condition name, so an answer without that method raises `SYNTAX 97.1` in the
handler, even when it can supply valid text
([example](r:class.commandcontext.deviation.183)).

`Stream~new` refuses a name whose `REQUEST('STRING')` answers no string, and
a name that claims to be a `File` whose `absolutePath` answers no string, with
`SYNTAX 93.938`, `.nil` included, and sends that answer no message. ooRexx
sends the answer `==` and converts it once more, with `REQUEST('STRING')` and
then `makeString`: it takes the name when that gives a string, keeping the
answer object as the name that `string` answers, and raises `SYNTAX 88.909`
when it does not ([example](r:class.stream.deviation.183)).

`CommandHandler~register` and `deregister` refuse a name whose
`REQUEST('String')` answers no string with `SYNTAX 93.911`. ooRexx converts
that answer once more, with `REQUEST('STRING')` and then `makeString`: it takes
the name when that gives a string and raises `SYNTAX 88.909` when it does not
([example](r:class.commandhandler.deviation.183)).

`File~searchPath` can read a directory list through a string request when
an object outside the array class hierarchy supplies no array. ooRexx raises
`SYNTAX 98.913` when the array conversion fails.

`File~writeChars` and `File~writeLines` convert their mode as a string
argument. ooRexx sends `STRIP` to the mode itself, so a mode object without
that method raises `SYNTAX 97.1` even if it can supply valid mode text.

`File` reads what `absolutePath` answers for an argument that claims to be a
`File` as `Stream~new` reads it: the `dir` of `new`, the argument of `renameTo`
and of `compareTo`, and so of the comparison operators, an item of an array
`path` of `searchPath`, and the name of `readChars`, `readLines`, `writeChars`
and `writeLines`, and the receiver's own answer in `compareTo`. An answer that
is no string, `.nil` included, raises `SYNTAX 93.938`, an instance of a
subclass of `String` is read by its own characters, and no message is sent to
the answer. ooRexx sends an argument's answer that is no string
`REQUEST('STRING')`, and raises `SYNTAX 88.909` from `new`, `compareTo`, the
comparison operators and `searchPath`; it sends the receiver's answer
`compareTo`, which raises `SYNTAX 97.1` for an answer without that method; its
`renameTo` sends the argument `qualifiedPath` instead of `absolutePath`, and
raises `SYNTAX 97.1` for an object that is not a `File`
([example](r:class.file.deviation.183)).

`Properties` reads the string value of logical and whole-number arguments.
ooRexx sends datatype or comparison messages to the objects themselves,
and `getWhole` can return the original default object. When loading or
saving, correxxt also accepts a filename through the string request of an
object without the corresponding line method, where ooRexx sends the line
message
([examples](r:class.properties.deviation.183)).

`CircularQueue` converts size, count, order and option arguments before
checking their values. ooRexx sends `<`, `UPPER`, `CASELESSSTARTSWITH` or
`CASELESSMATCHCHAR` to the arguments themselves, which can raise
`SYNTAX 97.1` even for objects that supply valid text
([example](r:class.circularqueue.deviation.183)).

## 184. Instantiating a run-time subclass of TraceObject

The normal subclass and constructor rules apply when `TraceObject~subclass`
creates a class at run time. ooRexx creates the subclass, then raises
`SYNTAX 41.1` when `NEW` first instantiates it. A class declared with
`::CLASS ... SUBCLASS TraceObject` can be instantiated on both interpreters
([example](r:class.traceobject.deviation.184)). Accepted by the owner on
2026-11-25 (#1047).

## 185. A macro's search position

The native API's `RexxAddMacro` and `RexxReorderMacro` take only the two
search positions a macro can have, `RXMACRO_SEARCH_BEFORE` (1) and
`RXMACRO_SEARCH_AFTER` (2). Any other answers `RXMACRO_INVALID_POSITION` (8)
and changes nothing, and a saved macrospace file with a macro of another
position loads as a file cut short at that macro does. So `RexxQueryMacro`
answers only 1 or 2 for a macro it finds. ooRexx stores any position with a
return code of 0, and its `RexxQueryMacro` answers the stored position through
an `unsigned short`, so a macro added at 65537 reads back as 1. A position other
than 1 or 2 names no place in the search for a routine, so such a macro is
reported as present but no call finds it. The RexxUtil functions take `B` and
`A` only, on both interpreters ([rule](r:native.header.deviation.185)).
Accepted by the owner on 2026-11-26 (#1056).

## 186. Experimental language features

On a nightly build, `::OPTIONS EXPERIMENTAL` with the name of an experimental
language feature is accepted, and the package means what the feature's page in
the chapter on experimental features says. ooRexx raises `SYNTAX 25.924` for
the word `EXPERIMENTAL`, and a stable build of correxxt does so too. A name
that is no feature raises `25.924` on both builds. One entry covers every
feature of the chapter, whose examples run on a nightly build and are not
compared with ooRexx ([rule](r:dir.options.deviation.186)). If ooRexx adopts a
feature like one of them, correxxt follows ooRexx's form and the feature
leaves this Deviation. Ruled by the owner on 2026-11-28, with the faults of
a feature using codes ooRexx already defines (25.924, and error 15 for
`UNICODE_LITERALS`).

## 187. Indentation of a RAISE in a block with FINALLY below the trap

A SYNTAX error that a RAISE SYNTAX with no RETURN raises in an internal routine
or an INTERPRET, and the SYNTAX error that an untrapped HALT or NOMETHOD
becomes when a RAISE with no RETURN raises it there, has a traceback with a
line for each level the error leaves, the level of the RAISE first, and its
position is the line of the RAISE. Each clause of that traceback shows at the
indentation of its block, as for any other block. Where the RAISE is inside a
DO, LOOP or SELECT block with a FINALLY clause in those internal routines and
that INTERPRET text, ooRexx shows the RAISE at the indentation of the outermost
such block around it. The levels and the position are the same on both, and so
is the indentation of every other clause
([rule](r:instr.finally.deviation.187)). Ruled by the owner on 2026-11-27, for
the dropped levels on 2026-12-04 (#1248), and for SYNTAX on 2026-12-08 (#1414).
Narrowed on 2026-12-26, when ooRexx r14327 kept the levels that it had dropped
(#2244).

## 188. Withdrawn

The FINALLY clause after a RETURN, EXIT or SIGNAL typed at a pause, as in
ooRexx r14327 ([rule](r:instr.finally.pause.trace)). Withdrawn on 2026-12-26,
when the oracle answered every example of the Deviation as correxxt does
(#2244).

## 189. A failed send's condition object that ooRexx changes once settled, or shares with other messages

The condition object `errorCondition` answers for a failed send is fixed once
the send is settled ([rule](r:class.message.errorcondition.fixed)), where
ooRexx writes into it afterwards: the trap or CATCH clause that takes the
send's condition adds its `INSTRUCTION`. Each message whose send one condition
ends is given an object of its own, where ooRexx shares one among them: it
gives a send that fails untrapped in an activity that `start` began the object
of the `start` message, and a send made by the method that another message's
send runs, whose condition ends that send too, the other message's object
([rule](r:class.message.deviation.189)). Ruled by the owner on 2026-12-01, and
for the sends that share one condition on 2026-12-04 (#1255).

## 190. Withdrawn

r13934 holds the old queue until the original SIGNAL label executes its first clause. The internal handler then exits cleanly with 3. This fixes the earlier 98.953 in this case. See the [rule](r:cond.traps.signal.pending.finally).

## 191. Withdrawn

The r13934 oracle delivers the pending handler in both INTERPRET examples, at the CATCH and at the FINALLY. See the [rule](r:instr.interpret.pending.handlers).

## 192. Withdrawn

All three examples transfer the handler's condition on r13934. The separate RETURN witness in #1359 also reaches the enclosing CATCH. See the [rule](r:instr.catch.handler.error.transfer).

## 193. A host's HALT at a CALL trap's internal routine inside a CATCH HALT block

A request to halt that the host answers at the end of a clause that also
raised a condition whose `CALL ON` trap calls an internal routine is raised as
that routine starts. Where the clause is inside a DO block with a CATCH clause
for HALT, the CATCH clause takes it and the block ends, as for any HALT the
block's clauses raise. ooRexx calls the clear of the host's halt exit, drops
the routine, and goes on with the block's next clause without running the
CATCH clause ([rule](r:cond.halt.deviation.193)). Ruled by the owner on
2026-12-03 (#1285).

## 194. Withdrawn

After FINALLY and the first NOVALUE label clause, both interpreters deliver the queued handler and end with its untrapped 41.1. See the [rule](r:instr.finally.handler.after.novalue).

## 195. Withdrawn

On r13934 the documented EXIT example takes SYNTAX once. The historical delayed-handler example ends earlier with 41.1. See the [rule](r:cond.traps.syntax.once).

## 196. A missing SIGNAL trap label in a block whose CATCH clause takes SYNTAX 16.1

A condition that meets a `SIGNAL ON ... NAME` trap whose label is missing
raises `SYNTAX 16.1` wherever the clause is. On r13934 the enclosing CATCH takes the error: the witness prints `caught`, `fin`, and `after` and exits 0. Correxxt raises the missing-label error outside that CATCH
([rule](r:instr.catch.deviation.196)). Ruled by the owner on 2026-12-04
(#1313).

## 197. The CALL trap handlers after an EXIT typed at a CATCH clause's pause

An EXIT typed at the interactive pause after a CATCH clause, where the clause
the condition came from owes `CALL ON` handlers, ends the program, routine or
method, as an EXIT in a clause does, after the handlers have run, traced and
paused as at any other time. ooRexx runs the handler without pausing and traces
it one level less deep, except where the block is in an internal routine, where
it runs none ([rule](r:instr.catch.deviation.197)). Ruled by the owner on
2026-12-04 (#1295).

## 198. The state of a CALL trap whose handler an error left

When an error leaves a `CALL ON` handler and a `SIGNAL ON` trap or a CATCH
clause of an activation the error reaches takes it, the handler has stopped
running, and the CALL trap is `ON` again, so a condition raised for it later calls the
routine again. ooRexx keeps the trap `DELAY` until a CALL ON or CALL OFF for
the condition ([rule](r:cond.traps.deviation.198)). Ruled by the owner on
2026-12-04 (#1331).

## 199. A condition left waiting when the text of an INTERPRET ends

A condition that a `CALL ON` trap took while the handlers owed by the last
clause of the text of an INTERPRET ran is still waiting when the text ends.
Its handler runs at the INTERPRET clause's boundary, called from the INTERPRET
clause, before a RETURN that ended the text returns or a SIGNAL that ended it
goes to its label, so that no such condition is lost, a HALT that a host asked
for included. The same holds for a HALT that a host asks for while the last
clause of the text runs, as when a signal ends a wait there, though that
clause owes no handler: its `CALL ON HALT` handler runs at the INTERPRET
clause's boundary. ooRexx does the same, for a condition the handlers took and
for such a HALT alike, where the host has a halt exit installed. With no exits, as with its `rexx`
command, it defers that condition, and such a HALT, to the next condition that
a `CALL ON` trap takes in that activation, and runs its handler then, with
that clause's line in `SIGL`; the condition is lost when the activation ends
first. Where the text ends with an EXIT, both drop it
([rule](r:instr.interpret.deviation.199)). Ruled by the owner on 2026-12-04
(#1344), and widened to a HALT asked for while the text's last clause runs on
2026-12-18 (#1883).

## 200. Withdrawn

On handler EXIT both interpreters discard the remaining old queue in every activation and run the FINALLY they owe. The ERROR handler supplies exit 6 in the stacked-handler example. See the [rule](r:instr.finally.handler.exit.queue).

## 201. Where a condition a CALL trap's handler raises is taken

A SYNTAX that a RAISE with EXIT raises in a `CALL ON` handler, or in a routine
it calls, and that no trap of the handler's own takes (one it inherits counts),
reaches the clause that owed the handler, so the unit's `SIGNAL ON SYNTAX` trap
takes it before the unit's next clause runs. ooRexx runs that next clause first
and reports its line in `SIGL` ([rule](r:instr.raise.deviation.201)). The same
holds for any condition that a RAISE with RETURN raises in a `CALL ON` handler
and that a `SIGNAL ON` trap of the unit takes. Ruled by the owner on 2026-12-04,
and widened to the conditions a RAISE with RETURN raises on 2026-12-11 (#1361).

## 202. The clause a close error names after the code ran off its end

Where a stream replacement's close error that the owner does not trap is
reported after the code ran off its end, correxxt names the last clause that
ran, with no indent. ooRexx can name a clause that did not run: the `END` of a
`SELECT` that is the instruction of a `THEN`, `ELSE` or `WHEN` and whose
`WHEN` ran, or whose `WHEN` instruction is an `IF` whose `THEN` did not run;
the `END` of a `DO` that is such an instruction and whose body never ran; the
last clause of a skipped `ELSE` under an `IF` that is such an instruction; or
the program's first directive. Where a loop whose body ran ended on its test
under `IF`, it shows that loop's `END`, or a line it names after the loop, a
level deeper, until a later loop runs. This comes from the indent counter of
Deviation 0, which there leaves lines a level short
([rule](r:env.security.stream.deviation.202)). Ruled by the owner on
2026-12-05 (#1368).

## 203. A LEAVE after a SIGNAL into its block, with a CALL trap waiting

Where a SIGNAL went to a label inside a loop, a labelled DO or a labelled
SELECT, so that the block no longer runs, and a LEAVE inside it that would
select it then fails, correxxt calls a CALL trap that is waiting when the
LEAVE runs before it reports the error. ooRexx reports the error without
calling it, as at any LEAVE that fails ([rule](r:instr.leave.deviation.203)).
Ruled by the owner on 2026-12-05 (#1364).

## 204. A socket wait that a close from another activity ends

A call of the `rxsock` library that waits on a socket lets other activities run,
and a close of that socket from another of them, or from an activity of another
interpreter instance of the process, ends the wait: the call answers
as for a closed socket, a receive as at the end of the stream, without looking
at the socket's number again. ooRexx leaves the call waiting after the close,
but for `SockSelect`, which answers `1` there and reports the closed socket
ready ([rule](r:rxsock.sockets.deviation.204)). Ruled by the owner on 2026-12-04 for
a close from another activity of the same instance, and widened to a close from
another interpreter instance on 2026-12-08 (#1448).

## 205. Withdrawn

The r13934 oracle reports error 4.1 at the prompt and reads the next line with a CATCH around the paused clause. The FINALLY-only block is covered by Deviation 151. See the [rule](r:env.debugging.input.raise.catch).

## 206. A library method that uses its object's state, run in another scope

An instance method of a class that the interpreter's library writes in Rexx
(`File`, `Stream`, `RexxQueue`, `TimeSpan`, `DateTime` and the others), and that
uses its object's state, raises `SYNTAX 98.907` before it does anything else
where `define`, `setMethod`, `enhanced` or `run` gave it to an object that is
not an instance of the class or of a subclass. On an instance of the class or of
a subclass it runs in the class's scope and answers as the class does. A method
uses its object's state where it reads or writes one of the object's variables,
as an attribute and a method that exposes a variable do, or where it is native
code that reads the state the class keeps for its receiver; a method that uses
none runs wherever it is given. ooRexx runs such a method on an object of
another class with the variables of the scope it runs in: it answers the name of
a variable, raises an error of another kind from inside the class, or works on
whatever that scope holds. On an instance of the class or of a subclass, ooRexx
answers as the class does for some of the methods, such as `File`'s `name`,
`isDirectory` and `parent`, and runs others as on an object of another class,
such as `File`'s `path`, `Stream`'s `qualify` and the methods of the classes
that ooRexx itself writes in Rexx, such as `CircularQueue`'s `size` and
`DateTime`'s `year` ([rule](r:class.object.deviation.206)). Ruled by the owner
on 2026-12-08 for `TimeSpan` and `DateTime` (#1401, #1432 and #1433), widened to
every Rexx-written library method that uses its object's state on 2026-12-09
(#1436), and narrowed on 2026-12-10 (#1436) so a method borrowed onto an
instance of its class or a subclass runs in the class's scope.

## 207. Withdrawn

The recorded r13934 examples preserve TRACE and ADDRESS when control leaves interpreted text. See the [rule](r:instr.interpret.settings.transfer).

## 208. CommandHandler~register, deregister and a handler's `==`

`CommandHandler~register` and `deregister` tell a `.nil` handler apart by its
identity and send the handler no `==`. ooRexx sends the handler `==` with `.nil`
first, so an override sees the comparison: `register` refuses a handler whose
`==` answers true with `SYNTAX 93.903`, and `deregister` takes such a handler
off and then raises `SYNTAX 98.956`
([rule](r:class.commandhandler.deviation.208)). Ruled by the owner on
2026-12-09 (#1457), and for `deregister` on 2026-12-11 (#1510).

## 209. SIGNAL timing and SIGL when a separate CALL handler raises a condition

When the handler raises HALT or USER, correxxt takes the enclosing SIGNAL
trap before the next instruction, just as it does for a plain routine call.
For a handler first queued inside FINALLY, ooRexx r13929 and r13934 run one
more FINALLY instruction first and report its line in SIGL
([rule](r:instr.finally.deviation.209)). Ruled by the owner on 2026-12-11
(#1525).

When an already-queued handler runs after the first executable clause at a
SIGNAL label and raises HALT, correxxt reports the completed clause in SIGL.
On r13934 SIGL names the next clause. The control gives 11 on correxxt and
12 on r13934 both with and without an intervening FINALLY.

## 210. A DateTime period boundary outside the range

`DateTime`'s `startOf` and `endOf` raise `SYNTAX 88.917` exactly where the
boundary they answer lies outside the range of a `DateTime`. ooRexx's `endOf`
raises it too for an end inside the range where the period, a week, a decade, a
century or a millennium, starts before year 1. For a shift of quarters, decades,
centuries or millennia that stands for a count of months or years with more than
nine digits, ooRexx raises `SYNTAX 88.903`
([rule](r:class.datetime.deviation.210)).
Ruled by the owner on 2026-12-11 (#1456).

## 211. Withdrawn

`D` names a day for `DateTime`'s `endOf` as for `startOf`, as in ooRexx r14385
([rule](r:class.datetime.period.names)). Withdrawn on 2026-12-26.

## 212. Withdrawn

A negative first weekday given to `DateTime`'s `startOf` or `endOf` raises
`SYNTAX 88.916`, as in ooRexx r14385 ([rule](r:class.datetime.period.weekday)).
Withdrawn on 2026-12-26.

## 213. An array read from a VariableReference

Where an array is read from a `VariableReference`, it is read from the value of
the variable: `DO OVER` a reference iterates the items of the array the variable
holds, and `Method~new`, `Routine~new` and `sendWith` read their source or
arguments from it. ooRexx raises `SYNTAX 98.913` for `DO OVER`, `SYNTAX 93.961`
for `Method~new` and `Routine~new`, and `SYNTAX 88.913` for `sendWith`
([rule](r:class.variablereference.deviation.213)).
Ruled by the owner on 2026-12-11 (#1097).

## 214. Withdrawn

The other names a host lookup of the `rxsock` library reports, and the order of
the host's addresses: the specification leaves both unspecified
([the host rule](r:rxsock.sockets.host)). Withdrawn by the owner on 2026-12-12
(#1551).

## 215. An InetAddress keeps its value after a refused assignment

An assignment to an attribute of an `InetAddress` from the `socket.cls` package
that raises a condition leaves the attribute as it was. ooRexx stores the
refused value before it raises the condition
([rule](r:rxsock.socket.deviation.215)). Found in the review of #1532 and
ruled by the owner on 2026-12-11 (#1557).

## 216. An SMTP session's error number starts as the null string

`smtperrno` of an `smtp` session from the `smtp.cls` package is the null string
until a command has been answered, as the rxsock book says. ooRexx leaves the
attribute unset, so that it answers its own name
([rule](r:rxsock.smtp.deviation.216)). Ruled by the owner on 2026-12-11
(#1550).

## 217. SockGetHostId examines the last interface

`SockGetHostId` of the `rxsock` library examines every entry of the interface
list. ooRexx never examines the last entry, so where the only address outside
the loopback range is there, it does not find it and answers an address that no
interface has ([rule](r:rxsock.sockets.deviation.217)). Ruled by the owner on
2026-12-11 (#1548).

## 218. Withdrawn

A MIME multipart takes its type, as in ooRexx r14327
([rule](r:rxsock.mime.multipart.type)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 219. An SMTP session's local host is its name

`localhost` of an `smtp` session from the `smtp.cls` package answers the local
host's name as `SockGetHostName` answers it and cannot be assigned, as the
rxsock book says. ooRexx answers a `HostInfo` for `127.0.0.1` and takes an
assignment, after which `connect` raises `SYNTAX 97.1`
([rule](r:rxsock.smtp.deviation.219)). Ruled by the owner on 2026-12-13
(#1550).

## 220. An SMTP session's response holds the last reply

`response` of an `smtp` session from the `smtp.cls` package holds the text of
the last reply that `connect` or `send` read, after its code, as the rxsock
book says that it holds the parsed response to the last command. ooRexx leaves
it the null string after `connect` and an empty `Array` after `send`
([rule](r:rxsock.smtp.deviation.220)). Ruled by the owner on 2026-12-13
(#1550).

## 221. Withdrawn

A `::REQUIRES` directive without `LIBRARY`, and `new` and `loadPackage` of
`Package` given only a name, find a macro in the macrospace as ooRexx does
([the required rule](r:env.search.required)). Withdrawn (#1673).

## 222. Withdrawn

Network resolves no null string, as in ooRexx r14327
([rule](r:oosockets.network.resolve.empty)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 223. Withdrawn

ooSockets methods without arguments take none, as in ooRexx r14327
([rule](r:oosockets.tcpsocket.noargs)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 224. Withdrawn

A read or a write of a `TCPSocket` that waits while another activity closes
the socket ends with the description `NOTREADY:closed` on correxxt and on
ooRexx r14230. See the [rule for
TCPSocket](r:oosockets.tcpsocket.close.others.description). Withdrawn on
2026-12-21.

## 225. Withdrawn

bufferOutput takes no .nil, as in ooRexx r14327
([rule](r:oosockets.tcpsocket.bufferoutput.nil)). Withdrawn on 2026-12-26, when
the oracle answered every example of the Deviation as correxxt does (#2244).

## 226. Withdrawn

select takes a collection's items, as in ooRexx r14327
([rule](r:oosockets.network.select.items)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 227. Withdrawn

read takes what has come since, as in ooRexx r14327
([rule](r:oosockets.tcpsocket.read.more)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 228. Withdrawn

A value of `IP_TOS` outside 0 to 255 raises `SYNTAX 88.907` with the bounds on
correxxt and on ooRexx r14230, as do values outside the bounds of
`IPV6_TCLASS`, `IP_TTL` and `IPV6_UNICAST_HOPS`. See the [rule for the
bounds](r:oosockets.options.range). Withdrawn on 2026-12-21.

## 229. Withdrawn

SO_LINGER takes a fraction of a second, as in ooRexx r14327
([rule](r:oosockets.options.linger.fraction)). Withdrawn on 2026-12-26, when
the oracle answered every example of the Deviation as correxxt does (#2244).

## 230. Withdrawn

DNS answer codes 6 to 11 by their names, as in ooRexx r14327
([rule](r:oosockets.dns.rcode.names)). Withdrawn on 2026-12-26, when the oracle
answered every example of the Deviation as correxxt does (#2244).

## 231. Withdrawn

A lookup's timeout is a SOCKET error, as in ooRexx r14327
([rule](r:oosockets.dns.timeout.place)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 232. Withdrawn

An IPv4-mapped AAAA address in mixed form, as in ooRexx r14327
([rule](r:oosockets.dns.aaaa.mapped)). Withdrawn on 2026-12-26, when the oracle
answered every example of the Deviation as correxxt does (#2244).

## 233. Withdrawn

A `UDPSocket` made with `0.0.0.0` or `::` answers a sender from the address
its datagram came to on correxxt and on ooRexx r14230. See the [rule for
UDPSocket](r:oosockets.udpsocket.send.from.every). Withdrawn on 2026-12-21.

## 234. Withdrawn

A `UDPSocket`'s `peek` leaves an error the system reported for the next
`receive` on correxxt and on ooRexx r14230. See the [rule for
UDPSocket](r:oosockets.udpsocket.peek.error). Withdrawn on 2026-12-21.

## 235. A blocked native call runs the others after a slice, and a callback's may return late

While a call into a native library that is not built in, or a wait for an answer
of the API service, keeps an activity off the interpreter, the other activities
run on another thread only once it has done so for longer than a scheduling
slice ([rule](r:native.threads.blocking.deviation.235)); a call that returns
within the slice runs no other activity. ooRexx runs each activity on its own
thread, so the others run throughout the call. Once the call has returned, its
activity goes on as a ready activity does, also where the thread running the
others is inside a nested construct, such as a method that `run` runs or an
`UNINIT` method that a collection runs; ooRexx lets it go on at once. At most
128 callbacks of such calls are under way at a time, 2 on a 32-bit platform, and
no more than one for each 512 MiB of address space that the process may use. One
more begins once another has returned, or after a second in which none has; one
that a callback under way waits for, or that belongs to a call it made, begins
at once. So does one that asks only for a value, such as a new string, an item
of an array or the string value of an object, also where the object's own
`MAKESTRING` method runs for it; such a callback, like the end of a call, does
not start the second again. Once more than 256 are under way even so, 4 on a
32-bit platform and fewer where the address space is limited, or where the
system gives no further thread, a call made by a callback is served by the
thread that waits for the callback. It then goes on only once that thread has
left each nested construct it entered meanwhile; one there that waits for that
activity waits until its wait ends some other way, or for ever. Each blocked
call, and each thread that runs the others, takes 64 MiB of address space. Under
a limit on it, a call that finds no room for another thread waits as said above,
so that 100 calls that block at once take 7 seconds under a limit of 8 GB, where
ooRexx takes 4. On a 32-bit platform, whose address space holds fewer such
threads, a call may raise SYNTAX 48.1 where many block at once, and a callback's
wait for a guard lock may end the program with exit code 120 or last for ever.
ooRexx begins every callback at once. Ruled by the owner on 2026-12-16 (#1701).
It held every call's activity back until such a construct ended, until the
redesign that ruling called for narrowed it, and then every call a callback
made, until the owner ruled on 2026-12-24 that those go on too (#2080).

## 236. Withdrawn

Two loads of one macro that overlap in two activities install one package and
run its prologue once, as in ooRexx r14451 ([rule](r:env.search.required)).
Withdrawn on 2026-12-30.

## 237. A HALT inside a method correxxt writes in Rexx

Some methods of the interpreter's own classes are written in Rexx in correxxt,
such as `lineOut` of a command's output stream and `register` of
`CommandHandler`. A HALT that a signal asks for while one of them runs is taken
in it, as in any method written in Rexx, and becomes `SYNTAX 4.1` in the code
that sent the message ([rule](r:conc.halt.deviation.237)). ooRexx takes such a
HALT in the calling code in some runs and as `SYNTAX 4.1` in others: with
Ctrl-C after one second while a handler writes lines in a loop, ooRexx r14230's
handler took the HALT in 3 runs of 6 and `SYNTAX 4.1` in the other 3, and
correxxt's took `SYNTAX 4.1` in all 6. Such a method that a builtin function
runs, as the `INIT` of `Stream` that LINEOUT runs for a new name, takes the HALT
in the same way, in correxxt as in ooRexx r14451, in some runs of each. A HALT
during the wait of a forwarded command, or while the interpreter makes a
command's `CommandContext`, is the HALT of the code that issued the command in
both
([rule](r:class.nativecommandhandler.command.halt)); this Deviation covered
those too until #2106. Ruled by the owner on 2026-12-17 (#1799), and narrowed
on 2026-12-23 (#2106).

## 238. A package native code loads is answered before another activity's prologue ends

A load of a package by native code through the interface's `LoadPackage` or
`LoadPackageFromData`, while another activity runs that package's prologue,
answers the package at once, before the prologue has ended
([rule](r:env.search.required.deviation.238)). ooRexx waits until the prologue
has ended. A call into the interface is a callback from native code, so such
a wait would be made with native code from outside the interpreter present and
could keep the activity that runs the prologue from running; Deviation
14 does not refuse a wait
while such code is present, so the load could wait for ever. Ruled by the owner
on 2026-12-17 (#1788); #681, which lets a buried activity run on, revisits it.

## 239. An answer used as a truth value is read as an IF reads it

Wherever an instruction or a built-in method uses the answer to a message as a
truth value, correxxt reads it as the value of an IF is read
([rule](r:expr.logical.truth)): an object counts as the string it converts to,
an instance of a subclass of `String` counts as its own characters, and an
answer that is then neither `0` nor `1` raises `SYNTAX 34`. ooRexx reads the
answer otherwise in these places:

* The `==` that a CATCH code that is not a string is sent
  ([rule](r:instr.catch.deviation.239)): ooRexx matches only when it answers
  the `.true` object, and takes every other answer, the string `1` included,
  and no answer as no match without an error, where correxxt raises
  `SYNTAX 34.1`, or `SYNTAX 91.999` for no answer.
* The `isA` with the class `Collection` that the operations of
  `OrderedCollection` send their argument
  ([rule](r:class.orderedcollection.deviation.239)), and those of
  `CircularQueue` ([rule](r:class.circularqueue.deviation.239)), the `hasIndex`
  that `union` of `Collection` sends its copy of the receiver, the `isA` with
  the class `Set` that `subset` of `Collection` sends its argument, and the
  `hasItem` that it sends what the argument supplies
  ([rule](r:class.collection.deviation.239)), and the `hasIndex` that `union` of
  `Set` sends its copy of the receiver ([rule](r:class.set.deviation.239)):
  ooRexx raises `SYNTAX 93.948` for an answer that is not a string, whatever
  string it converts to, and sends an instance of a subclass of `String` the
  operator it tests it with.
* The `isA` that `register` of `CommandHandler` sends the handler
  ([rule](r:class.commandhandler.deviation.239)), the `isA` and the `dimension`
  that `of` of `MapCollection` sends an argument
  ([rule](r:class.mapcollection.deviation.239)), the `isRedirected` that
  `input`, `output` and `error` of `CommandContext` send the receiver and the
  `isA` that its `raise` sends `additional`
  ([rule](r:class.commandcontext.deviation.239)), the `isA` that `classType` and
  `requestClassType` of `Validate` send
  ([rule](r:class.validate.deviation.239)), the `isA` that `renameTo`,
  `lastModified=`, `lastAccessed=`, `compareTo` and `writeLines` of `File` send
  ([rule](r:class.file.deviation.239)), the `isA` that `compareTo` of `DateTime`
  sends ([rule](r:class.datetime.deviation.239)), the `isA` that `-` and
  `compareTo` of `TimeSpan` send ([rule](r:class.timespan.deviation.239)), and
  the `isA` that `init` of `Alarm` and of `Ticker` sends the target
  ([rule](r:class.alarm.deviation.239), [rule](r:class.ticker.deviation.239)):
  ooRexx sends the answer the operator `\`, so an answer that does not define
  it, `.nil` included, raises `SYNTAX 97.1`.

Ruled by the owner on 2026-12-17 (#1806).

## 240. Withdrawn

A short escape in a DNS name is refused, as in ooRexx r14327
([rule](r:oosockets.dns.lookup.escape)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 241. The session queue with no API service

The `SESSION` queue works when the API service cannot be reached, whether no
service runs and none can be started or its directory is refused (Deviation
86): the queue is then kept in the program's process
([rule](r:bif.rxqueue.session.deviation.241)). QUEUE and PUSH, and the
`queue`, `push`, `lineOut` and `say` methods of a `.RexxQueue` on it, keep
their lines, QUEUED and the `queued` method count them, and PULL, PARSE PULL
and the `pull` method take them out. A command, which would share the queue,
runs while the queue is empty and raises `SYNTAX 48.1` while it holds lines.
A program that inherits the handle of a session queue in the environment
variable `RXQUEUESESSION`, as one that a command of another program starts
does when that program has a service, uses that queue, in the service, and
with no service its QUEUE and PUSH raise `SYNTAX 48.1`, as in ooRexx.
ooRexx keeps the `SESSION` queue in its service alone: with no service, QUEUE,
PUSH and those methods raise `SYNTAX 48.1` with `RXAPI_NORXAPI`, and QUEUED
answers `0`. The `lineIn` method on the empty `SESSION` queue is refused as a
wait that nothing can end, exit code 120, as Deviation 20 says; ooRexx answers
`.nil`. Ruled by the owner on 2026-12-18 (#1839).

## 242. writeLines takes an Array subclass from request

`File~writeLines` accepts an instance of a subclass of `Array` as the answer to
the `request` with `ARRAY` that it sends the collection, since such an
instance is an array, and writes its items; it sends the answer `hasIndex` for
each position and reads that answer as an IF reads its value
([rule](r:class.file.deviation.242)). ooRexx raises `SYNTAX 98.913` for such an
answer and sends it no `hasIndex`. Ruled by the owner on 2026-12-18 (#1854).

## 243. DO WITH: an index or item that answers nothing

A supplier's `index` or `item` that answers nothing in a DO WITH loop raises
`SYNTAX 91.999`, as the same message used as a term does, and the variable it
was for keeps its value ([rule](r:instr.do.deviation.243)). ooRexx raises
nothing: it drops that variable for the pass and goes on with the loop. Ruled
by the owner on 2026-12-18 (#1863).

## 244. Withdrawn

`File~writeLines` reads the collection and the strings of its items before it
opens the file, as in ooRexx r14385 ([rule](r:class.file.writelines)). Withdrawn
on 2026-12-26.

## 245. A HALT pending as a CATCH or FINALLY clause starts

A HALT that the host asks for while a clause runs, and that is still to be
taken when the CATCH clause that takes the clause's condition, or the FINALLY
clause that the clause left its block through, starts, is taken at the start
of that CATCH or FINALLY clause, the clause boundary at which a host's request
is raised: a `SIGNAL ON HALT` trap sees the line of the CATCH or FINALLY
clause in `SIGL`, and a `CALL ON HALT` handler runs once the clause's first
instruction has run ([rule](r:conc.halt.deviation.245)). ooRexx takes it one
clause into the CATCH or FINALLY clause: the SIGNAL trap after the clause's
first instruction, and the CALL handler after its second. Ruled by the owner
on 2026-12-18 (#1883).

## 246. A HALT pending at a CATCH after an INTERPRET

A HALT that the host asks for while the last clause of the text of an
INTERPRET runs, where that clause raises a condition that a CATCH clause
takes, is taken at the start of the CATCH clause, as Deviation
245 says, and a
`CALL ON HALT` handler runs once the clause's first instruction has run, a SAY
included ([rule](r:conc.halt.deviation.246)). ooRexx, where that first
instruction is a SAY, raises the HALT while the SAY writes its line, where no
trap for HALT is on. What ooRexx does depends on timing: in some runs it ends
the program with Error 4.1 from the SAY's monitor before the line is written,
in others it loses the HALT and prints only `end`. Ruled by the owner
on 2026-12-18 (#1933).

## 247. renameTo reads the argument's absolutePath

`File~renameTo` moves the file to the path that the argument's `absolutePath`
answers, so a subclass of `File` that overrides `absolutePath` decides where the
file goes ([rule](r:class.file.deviation.247)). ooRexx sends the argument no
`absolutePath` and moves the file to the path the instance was made with.
Ruled by the owner on 2026-12-18 (#1917).

## 248. Withdrawn

A PEM key encrypted the older way is refused everywhere, as in ooRexx r14327
([rule](r:oosockets.tlsoptions.key.legacy)). Withdrawn on 2026-12-26, when the
oracle answered every example of the Deviation as correxxt does (#2244).

## 249. The key derivation budget

A PKCS#12 keystore or an encrypted private key that `TLSOptions~trust` or
`TLSOptions~certificate` of the `oosockets.cls` package reads, whose key
derivations together take more than 10,000,000 iterations of their hash, raises
`SYNTAX 48.4`, as a file made to stall its reader. ooRexx reads such a file
([rule](r:oosockets.tlsoptions.deviation.249)). Ruled by the owner on
2026-12-18 (#1245).

## 250. Withdrawn

The names in the data of an `SOA` record and the other types RFC 1035 defines
with names are written out in full on correxxt and on ooRexx r14230. See the
[rule for DNSRecord](r:oosockets.dns.record.rdata.names). Withdrawn on
2026-12-21.

## 251. A TLS name that is no host name is refused

`startTLS` of the `oosockets.cls` package, given a name that is no host name
or address, such as `127.1`, `.example` or `a..b`, raises `SYNTAX 48.4` with
`not a host name or address` before any handshake and closes the socket, and
`TLSSocket~new` given such a host raises the same before it connects
([rule](r:oosockets.tlssocket.deviation.251)). ooRexx makes the handshake and
checks the certificate for the name as a host name, so that its `SYNTAX 48.4`
says `certificate does not match the host name`. The null string and a name
with a NUL are refused as ooRexx refuses them. Ruled by the owner on
2026-12-19 (#1245).

## 252. Reads after a failed server handshake fail again at once

After the handshake of a `TLSServerSocket`'s accepted socket has failed, every
later read of the socket raises `NOTREADY` at once with the description
`ERROR:TLS handshake failed:` and the failure's words, as the first did, and
`chars` answers 0 ([rule](r:oosockets.tlsserversocket.deviation.252)). ooRexx
r13934 fails only the first read: a later read waits out `readTimeout` and
ends with `NOTREADY:TIMEOUT`, `chars` answers 1, and a read ends with
`NOTREADY:EOF` only once the client has closed the connection. Ruled by the
owner on 2026-12-19 (#1245).

## 253. TLS records held after a write timed out

Where a write of a `TLSSocket` has timed out with records that TLS has made
and not written, `flush` waits for them and raises `NOTREADY` with
`NOTREADY:TIMEOUT` if it cannot write them, and a `close` whose other end has
gone before they were written reports `ERROR:ECONNRESET` and the system's
words ([rule](r:oosockets.tlssocket.deviation.253)). ooRexx r13934 answers
`READY:` from `flush` without writing them, and answers `READY:` from `close`
and loses them. Ruled by the owner on 2026-12-19 (#1245).

## 254. A UDP socket connected to itself loses its peer

A `UDPSocket` with a peer that is connected to its own address and port raises
`SYNTAX 48.3` with `ECONNREFUSED`, as ooRexx does, and has no peer afterwards:
`connected` returns `.false` ([rule](r:oosockets.udpsocket.deviation.254)).
ooRexx keeps `connected` at `.true`, although the system has dropped the old
peer, so that its next `send` without a host and port raises `SYNTAX 48.3`.
Ruled by the owner on 2026-12-19 (#1949).

## 255. A position the system refuses moves nothing

A `SEEK` by character to a position that the system refuses for the file, such
as one past the largest file its file system can hold, answers 0, leaves both
positions where they were and the state `ERROR` with the system's reason, and
raises NOTREADY. A `CHAROUT` from such a `start` writes nothing and fails as a
write does ([rule](r:bif.stream.deviation.255)). ooRexx answers and raises the
same, but after the `SEEK` it answers -1 for the position, and the next
`CHAROUT` lands where the stream's earlier operations leave it: at the end of
the file after an open or a read, and one character past the position that an
earlier `SEEK` set. After either refusal it can also leave the state
`NOTREADY:EOF` instead of `ERROR`, depending on what the stream did before.
A `LINEOUT` and a `SEEK` by line are refused in the same way for a record that
would start at such a position; there ooRexx's `SEEK` answers the line and
leaves the state `READY`.
Ruled by the owner on 2026-12-21 (#1955).

## 257. A queue time on Windows is a whole SYSTEMTIME

On Windows, `RexxPullQueue` writes the time an item was queued as a
`SYSTEMTIME` that holds the whole year and counts the month from 1 for January
([rule](r:native.header.deviation.257)). ooRexx writes C's `struct tm` values
into it unchanged: the year less 1900 and the month from 0, so an item queued
in December 2026 reads as month 11 of year 126, and a program that adds 1900
and 1 itself reads a wrong date from correxxt. Both write the weekday from 0
for Sunday, the day of the month, the hour, minute and second, and 0
milliseconds. The Unix `REXXDATETIME` and `RexxPullFromQueue` count as ooRexx
does. ooRexx's Windows values come from a reading of the ooRexx 5.3.0 source
that the owner approved, not from a run on Windows. Ruled by the owner on
2026-12-21 (#1721).

## 258. A failed connection to an unset address on macOS

On macOS, a stream socket can connect after `SockConnect` fails with an address
read as all zeros. The system may assign it a local port on the failed call. In
the observed ooRexx run, a subsequent connection failed with `EISCONN`. The
owner ruled on 2026-12-21 that correxxt preserves the reusable socket state
([rule](r:rxsock.sockets.deviation.258), #1894).

## 259. YAML is read as its specification says

Where ooRexx's `yaml.cls` reads valid YAML as something else than the YAML 1.2.2
specification says, correxxt's follows the specification
([rule](r:pkg.yaml.deviation.259)). The rule lists the kinds of text: pairs in flow sequences, keys without a
value, folded blocks, tags, merge keys, long numbers and documents that are null.
ooRexx reads such a text without an error and answers another object, often a
string. Flow collections more than 255 deep are refused, a limit of the parser
that ooRexx does not have. In double quotes `\x` stands for a character, and ooRexx
answers a byte. A text that is no YAML is refused, while ooRexx often answers an
object, such as what comes before the fault. One kind is read all the same: a plain scalar in a flow
collection that goes on at the left edge. Ruled by the owner on 2026-12-23 (#2069, #2082). Narrowed for
flow collections with an anchor or a tag (ooRexx r14381, upstream bug #2337).

## 260. YAML that is written reads back as the same object

correxxt's `yaml.cls` writes a negative number plain, and quotes each string that
would be read as something else ([rule](r:pkg.yaml.deviation.260)). ooRexx's puts
a negative number in quotes, which makes it a string for other YAML readers, and
writes some strings, the anchors of tagged objects and some merged mappings so that they do
not come back.
A collection that is in more than one place gets an anchor also where the program
gives none, so it is still one object when it is read, and a short text of nested
aliases does not grow without bound when it is written again. The owner ruled on
the negative numbers, the strings and the anchors on 2026-12-23 (#2069). Narrowed for
the anchors of sequences in sequences (ooRexx r14381, upstream bug #2337).

## 261. CSV that is written is valid

correxxt's `csvStream.cls` writes valid CSV and reads all of it
([rule](r:pkg.csvstream.deviation.261)). ooRexx's writes some values, column names
and rows so that the file cannot be read back or a row is lost, and answers
`ERROR` as its state after a valid field with a line end in it. Its book promises
the closing qualifier and fields with line ends. As there, a value that is a field
in qualifiers already is written as it is, so it is read back without them. With
`skipBOM?`, a byte order mark is left out of every row and kept in the file
([rule](r:pkg.csvstream.read.bom.deviation.261)), where ooRexx leaves it out of the
column names only and loses it when it writes the header. To close
a stream with a header that was never opened does nothing, and ooRexx raises `SYNTAX
97.1`. Ruled
by the owner on 2026-12-23 (#2070, #2082), and for `skipBOM?` on 2026-12-25 (#2270).

## 262. EXECIO loses no data

correxxt's `EXECIO` ([rule](r:hostemu.index.deviation.262)) works in the cases below where
ooRexx's loses data or hides an error. `HostEmu` stands for the
command of that name in IBM's TSO/E and CMS, so IBM's manuals decide where they say
something. TSO/E is the z/OS 2.1 TSO/E REXX Reference (SA32-0972-00), chapter 10,
"EXECIO"; CMS is the z/VM 7.5 CMS Commands and Utilities Reference (SC24-6260-75),
chapter 2, "EXECIO". Narrowed for a file that may not be written, a line with a
`'00'x` or of 99,999 characters or more, `SKIP LIFO`, a number above 2,147,483,647 and
lines that can't be written, where correxxt and ooRexx answer the same (ooRexx r14363
and r14366, upstream bugs #2329 and #2335).

* `DISKW` without a line to write leaves a file alone that is not open: with a count of
  0, and with `*` or a higher count where the queue is empty or the stem has no line.
  ooRexx's makes the file, or empties it if it is there, so that a program that closes a
  file twice loses it. Both manuals do no input or output for a count of 0 but to close
  an open file, and in TSO/E to open one with `OPEN`, which `HostEmu` doesn't have.
  TSO/E says the same of `*` without a line. For a higher count neither says what
  becomes of the file, but CMS always writes behind what a file has, so it is never
  emptied there. The owner chose IBM's rule on 2026-12-23.
* A read that fails answers 103 and raises `FAILURE`. ooRexx's takes it for the end of
  the file. In CMS it is 100 and the return code of the read, which is 3 for a failed
  operation (z/VM 7.4 CMS Macros and Functions Reference, SC24-6262-74, "FSREAD"), and
  in TSO/E 20.

## 263. An FTP client reads what a server may send

correxxt's `rxftp` ([rule](r:pkg.rxftp.deviation.263)) reads a reply whose lines end with
a line feed alone, for which ooRexx's class waits forever. Without a log `FtpAnnotateLog`
does nothing, where ooRexx's raises `SYNTAX 97.1`. An upload without a session and a reply
to `PASV` without an address answer -1 with `FTPCOMMAND`, as the book says of an error, and
raise nothing. A refused account answers -1 and not 0. The last line of a listing needs no
line end. A doubled quote in the reply to `PWD` stands for a quote in the name (RFC 959,
appendix II). Ruled by the owner on 2026-12-23 (#2083). Narrowed for what ooRexx r14391
fixed (its bug 2339): closed connections, refused transfers, the hosts and ports of the
data connection, and line ends in arguments.

## 264. The methods of CommandContext are guarded alike

`isRedirected`, `isValid` and `variables` of `CommandContext` are guarded on
correxxt, like the class's other documented methods
([rule](r:class.commandcontext.deviation.264)). On ooRexx these three are
unguarded, so `isGuarded` answers `0` for them; nothing they do needs that, and
it is reported as ooRexx bug 2306. Ruled by the owner on 2026-12-23 (#2060).

## 265. A write that fails is not hidden

The code that sent a command gets one NOTREADY where a
[redirection](r:bif.stream.deviation.265) writes an instance of `Stream` and the
file cannot take a line, as it does for a stream that the instruction names.
ooRexx says nothing for the instance. The stream that the condition gives has the
state `ERROR`, also in a CALL ON handler where output and error go to one stream,
for which ooRexx answers `UNKNOWN`. A `SysFileMove` to another file system
that cannot write the whole file removes the part it wrote
([rule](r:util.sysfilemove.deviation.265)), where ooRexx leaves it. When the
last write of a copy is cut short, `SysFileMove` and `SysFileCopy` answer the
system's number ([rule](r:util.sysfilecopy.deviation.265)). ooRexx answers 0 for
both, and its `SysFileMove` has then deleted the source. Ruled by the owner on
2026-12-23 (#2096), and on 2026-12-24 for `SysFileCopy`. Narrowed for the
operations of a stream itself, which fail as ooRexx's do (ooRexx r14385,
upstream bug #2326), on 2026-12-28 to one NOTREADY for a stream that the
instruction names and a command writes itself, as in ooRexx (#2409), and on
2026-12-30 to one for an instance and for what a command handler writes. The state
was ruled by the owner on 2026-12-31.

## 266. Withdrawn

A negative fraction that rounds to -1 as the exponent of `**` is the exponent
-1, as in ooRexx since upstream bug #2314 ([rule](r:num.arithmetic.exponent.sign)).

## 267. A power within the exponent range is answered however its base is written

A power whose result fits the exponent range answers that result. Near the
lower end of the range, ooRexx refuses some of these with 42.902.
`'5E-333333331' ** 3` is 1.25E-999999991 on both, and `'5000E-333333334' ** 3`,
the same power, is 1.25E-999999991 here and raises 42.902 on ooRexx. So does,
under NUMERIC DIGITS 2, `'9.9E-333333333' ** 3`, which is 9.7E-999999997 here.
Ruled by the owner on 2026-12-23 (#2103).

Of the powers that are too small for the range, a few raise another error than on
ooRexx: under NUMERIC DIGITS 12, `'4E9900990' ** '-101'` raises 42.901, as [the
error rule](r:num.arithmetic.power.error) says, and 42.902 on ooRexx.

## 268. A traced IF or WHEN ends before THEN on the next line

The clause of an IF or a WHEN that is continued over a line end shows the text
before THEN, as [the text rule](r:instr.trace.text) says. Where THEN is the
first character of the continuing line, ooRexx shows that whole line too, with
THEN and the instruction after it, and then shows both again as clauses of their
own. Ruled by the owner on 2026-12-23 (#2105).

## 269. A SIGNAL inside INTERPRET sets the trace level to zero

A SIGNAL to a label of the program sets the indentation of the trace to zero
wherever it runs, as [the SIGNAL rule](r:instr.trace.indent.signal) says. For
one that runs in the text of an INTERPRET, ooRexx keeps the level that the
INTERPRET clause had, so the clauses from the label on stand as far to the
right as the block that the INTERPRET stood in, although the block is no longer
open. Ruled by the owner on 2026-12-23 (#2105).

## 270. A sign after a number that ends with its E

A symbol of a period, digits and an `E` with nothing after it, such as `.5E`,
is a constant symbol wherever it stands ([rule](r:lex.symbols.deviation.270)).
In ooRexx it is one too, except right before a sign that no digit follows:
`.5E+a` looks up an entry of the environment named `5E` there and uses its value.

## 271. More than 65,535 arguments in one call

A clause that holds more than 65,535 values at once while it runs raises
`SYNTAX 5`, system resources exhausted, when it runs: a call, a function call
or a parenthesized list with more than 65,535 arguments or items, a message
with more than 65,534 arguments, the `ARRAY` of a `RAISE` with more than 65,534
items, or fewer where the `RAISE` also gives a code, a description or a value
for `RETURN` or `EXIT`, a `USE ARG` with more than 65,535 targets, and fewer
where the clause holds other values beside them, and a `PARSE ARG` with more
than 32,768 comma-separated templates ([rule](r:instr.call.args.deviation.271)).
ooRexx runs them: it takes a million arguments in one call. An Array of
arguments passed by `callWith`, `sendWith` or `startWith`, or to a `Message`,
has no such limit. correxxt compiles a clause to operations whose register
numbers and argument counts are 16 bits wide, and a width of the compiled form
that runs out raises `SYNTAX 5` (`docs/design/expressions.md`, decided on
2026-11-23 in #609). Lifting the limit would widen the argument count of every
operation that calls, sends or builds a list, in the interpreter's loop and in
its compiled code, and would free each argument's register once it is pushed,
which the compiled code's calls of built-in functions read at the call. Ruled
by the owner on 2026-12-23.

## 272. Which output of two streams on one file stays

When a program writes to one open file through two streams, one of them a
`HANDLE:n` stream, a write at a named position can go over what the other stream
has written ([rule](r:bif.stream.deviation.272)). That happens on ooRexx too, but
in some programs other output is lost than on correxxt. An example is a program
that is run with its standard output redirected to a file, and writes there
through `HANDLE:1` and a stream named `stdout`, and then at line 1 again. Ruled
by the owner on 2026-12-24 (#2213).

## 273. The order of the unloaders of more than 16 libraries

When a program has loaded more than 16 native libraries, their unloaders can run
in another order than on ooRexx ([rule](r:native.loading.unload.deviation.273)).
Up to 16 libraries unload in the order that ooRexx has. Each unloader still runs
once. Ruled by the owner on 2026-12-24 (#2212).

## 274. A CHARIN count or a record length larger than memory

CHARIN with a count larger than the memory the interpreter can take answers the
characters that the stream holds, as for any count past its end, on every kind
of stream ([rule](r:bif.charin.deviation.274)). ooRexx raises
`SYNTAX 5`, system resources exhausted, for such a count, on a named file as on
standard input. correxxt builds the answer from what it reads, not from a
buffer of the count. Ruled by the owner on 2026-12-24 (#2216). LINEIN of a
stream whose record length is larger than memory answers what the file holds of
the record that it ends in ([rule](r:bif.linein.deviation.274)). ooRexx raises
`SYNTAX 5` there too. Ruled for LINEIN by the owner on 2026-12-25.

## 275. A record that starts beyond 63 bits

A `LINEOUT`, `LINEIN` or `SEEK` of a line of records whose start 63 bits do not
hold raises NOTREADY and leaves the data and the positions as they were
([rule](r:bif.stream.deviation.275)). ooRexx goes to another place in the file,
where it can read another record or write over the data, and it reports nothing.
Ruled by the owner on 2026-12-24 (#2213).

## 276. Withdrawn

What a program writes to its standard output or error stream after an `OPEN` of
it stays, as in ooRexx r14327 ([rule](r:bif.stream.std.open)). Withdrawn on
2026-12-25.

## 277. rexxc says that a full disk took the output

`rexxc` whose output file cannot be written, as on a full disk or to
`/dev/full`, ends with the error `3.902` and the status 253
([rule](r:env.invocation.deviation.277)). ooRexx says nothing and ends with 0,
though the file holds nothing of the image, or only its start. Ruled by the
owner on 2026-12-24.

## 278. The trace setting `?` of a package

`options('Trace', '?')` of a package answers the setting before it and sets
the package to NORMAL, which a later `options('Trace')` answers
([rule](r:class.package.options.deviation.278)). ooRexx sets the same untraced
setting, so that code of the package then runs untraced on both, but
`options('Trace')` answers it as `?n/a?`. Ruled by the owner on 2026-12-24.

## 279. A damaged catalog that NLSPATH finds

A damaged catalog is told apart however it was found: one that `NLSPATH` finds
for a name with no slash answers the text for a damaged catalog, as one named
by its path does ([rule](r:util.sysgetmessage.deviation.279)). ooRexx tells a
damaged catalog apart only for a name with a slash. For one that `NLSPATH`
finds, it answers the message it reads there, says that the catalog or the
message is not found, or ends, depending on the damage. Ruled by the owner on
2026-12-24.

## 280. A halt ends the open of a FIFO

A halt of an activity that waits in an `OPEN` for reading of a FIFO ends the
wait: the `OPEN` fails with `EINTR` and the halt is raised
([rule](r:bif.stream.deviation.280)). ooRexx raises the halt only once a writer
opens the FIFO, and waits for good where none comes; a halt by a signal while
one activity runs ends the wait with `EINTR` on both. Ruled by the owner on
2026-12-25.

## 281. A current directory with a colon in its name

`SysSearchPath` with the option `C`, which is also the default, finds a file
of the current directory whatever the name of that directory is, also when it
holds a colon ([rule](r:util.syssearchpath.deviation.281)). ooRexx reads the
name as a part of the list, so that it looks in other directories in place of
the current one. Ruled by the owner on 2026-12-25.

## 282. Withdrawn

A comparison that changes the array it sorts causes no error, and the array ends
with the items it had when the sort began, as in ooRexx r14451
([rule](r:class.array.sort.changed)). Withdrawn on 2026-12-30, when ooRexx had
fixed its bug 2349 (r14443).

## 283. A carriage return at the end of a command's output

A carriage return at the very end of the output that ADDRESS WITH redirects is
kept, as LINEIN keeps it ([rule](r:instr.address.deviation.283)). ooRexx drops
it, which is reported as ooRexx bug 2330. Ruled by the owner on 2026-12-25.

## 284. Withdrawn

A target that is also the input of a command that a condition ends keeps the
lines written before the condition, as in ooRexx r14385
([rule](r:instr.address.with.ended)). Withdrawn when ooRexx fixed its bug 2331
(r14373).

## 285. Withdrawn

A FAILURE with the return code `.nil` is what a trap for ANY takes, as in ooRexx
r14385 ([rule](r:class.commandcontext.raise.nil)). Withdrawn when ooRexx fixed
its bug 2332 (r14383).

## 286. The time zone after the program asked for the time

SysGettzname2 answers the same before and after TIME or DATE
([rule](r:rxunixsys.sysgettzname2.deviation.286)). In a zone that no longer has
daylight saving time ooRexx answers another name after them. The times of a
`File` follow a change of `TZ` at once ([rule](r:class.file.deviation.286)). In
ooRexx the first one after the change can still be in the old zone.
Ruled by the owner on 2026-12-25.

## 287. A 0 byte in the options of OPEN

OPEN refuses a word of its options that holds a 0 byte, as it refuses any other
word it does not know ([rule](r:bif.stream.deviation.287)). ooRexx ignores the 0
byte and what follows it. [Deviation 165](r:bif.date.deviation.165) is the same
for DATE. Ruled by the owner on 2026-12-25.

## 288. Withdrawn

`instanceMethods` does not list `INIT` for `DateTime`, as in ooRexx r14385
([rule](r:class.datetime.instance-methods)). Withdrawn on 2026-12-26.

## 289. A RETURN after a REPLY that found no memory

After a REPLY that raised `SYNTAX 48.1` because its continuation could not be
had, a RETURN with an expression hands its value to the caller
([rule](r:instr.reply.deviation.289)). ooRexx raises `SYNTAX 98.936`, as after
a REPLY that replied, though the REPLY gave the caller no value. Ruled by the
owner on 2026-12-25.

## 290. Withdrawn

A LINEOUT to a stream of records ends when the system refuses the blanks, as in
ooRexx r14385 ([rule](r:bif.stream.write.failed)). Withdrawn on 2026-12-26.

## 291. A trace line that its setMakeString method refuses

A line of an error report that a `TraceObject~setMakeString` method refuses
is written to standard output, and the rest of the report after it, and the
run ends with the error's own exit code; ooRexx ends the run at that line with
the exit code 207 and writes nothing more, also with no `TRACE` on. An
exhausted control stack while a line is rendered leaves the line at its
destination, where ooRexx ends the run in the same way. A refused trace line
is written to standard output, where ooRexx writes it nowhere. Where a trap
takes the condition, both go on alike
([rule](r:class.traceobject.deviation.291)). Ruled by the owner on
2026-12-25.

## 292. A TZ with summer time and no rule for its changes

Where `TZ` names a summer time and not when it starts and ends, it does so on the
days of the United States at 02:00 local time, on every host
([rule](r:bif.time.deviation.292)). ooRexx takes the days and the hour from the
file `posixrules` of the host where there is one, so that one `TZ` can mean
another time on another host. Ruled by the owner on 2026-12-25.

## 293. A message's halt ends a wait on a socket

A `halt` sent to the message an activity runs ends that activity's wait in a
call of the `rxsock` library that waits on a socket, `SockAccept`,
`SockConnect`, `SockRecv`, `SockRecvFrom`, `SockSend`, `SockSendTo` or
`SockSelect`, as a halt that a signal asks for does: the call answers `-1` with
`EINTR`, and the activity takes the HALT at the end of that clause. Such a wait
begun after the halt ends at once only in the call that the activity ran when
the halt came, as for a signal. ooRexx goes on waiting until the call answers,
which for a connection or data that never comes is for ever
([rule](r:rxsock.sockets.deviation.293)). Ruled by the owner on 2026-12-26
(#1690).

## 294. A HALT while a trace line is written or a pause reads its line

A HALT asked for while the interpreter writes a trace line to the standard
error or the standard output, or reads the line typed at an interactive trace
pause, belongs to the traced clause, so that the program's `SIGNAL ON HALT` or
`CALL ON HALT` traps it ([rule](r:conc.halt.deviation.294)). ooRexx takes it in
its own code that writes the line or reads the input, where the program's trap
does not apply: under `TRACE ?R` or `TRACE R`, a Ctrl-C usually ends the program
with `4.1` reported at a line of ooRexx's built-in code, though the program
traps HALT. Ruled by the owner on 2026-12-26.

## 295. Help for the command

`rexx -h` and `rexx --help` with no program write a help text that lists the
option words to standard output and end with the status 0
([rule](r:env.invocation.deviation.295)). ooRexx gives the usage text and the
status 255 for them, as for any option word that it does not know. A command
that names a program runs it on both. Ruled by the owner on 2026-12-26.

## 296. PROGRAM of an error that a native routine returns to its host

The condition object of a SYNTAX with which a native routine or method returns
to a host that called it, with no Rexx code running, has a `PROGRAM` that is
the null string, as that of any other error of such a host's calls has
([rule](r:cond.information.object.unpositioned.deviation.296)). ooRexx's object
has no `PROGRAM` entry there, and the null string for the others, such as a
`CallProgram` that finds no program. Ruled by the owner on 2026-12-27.

## 297. A condition that a host raises itself

A condition that a host raises by name with `RaiseCondition`, with no Rexx code
and no native routine running, is held until the host clears it, so that
`CheckCondition` and `GetConditionInfo` answer it
([rule](r:native.calls.condition.deviation.297)). ooRexx holds a `SYNTAX` only,
and drops any other, a `HALT` included. Ruled by the owner on 2026-12-27.

## 298. A host's signals once its programs have ended

A host's SIGINT, SIGTERM, SIGHUP and SIGPIPE have the actions the host gave them
again once the last program that it ran with `RexxStart` and the last instance
it created have ended, so that a SIGTERM ends a server that has run a program,
and so does one that comes while an instance lives and runs no program, or that
the program ends without taking. A child that the host forks has them too. A
handler that the host has set itself is never replaced
([rule](r:native.threads.signals.deviation.298)). ooRexx replaces the actions
with the first program or instance, a handler of the host's own included, and
leaves its own in place, so that from then on the signals halt the program that
runs, and do nothing where none does. Ruled by the owner on 2026-12-27.

## 299. The RexxUtil semaphore functions on macOS

SysCreateEventSem and the other semaphore functions of RexxUtil are provided on
macOS as on every other system
([rule](r:util.syseventsem.deviation.299)). ooRexx has none of them there, and
a call raises 43.1. Ruled by the owner on 2026-12-27 (#2362).

## 300. The RexxUtil semaphore functions on Windows

The semaphore functions of RexxUtil follow the same rules on Windows as on Linux
and macOS ([rule](r:util.syseventsem.deviation.300)). On Windows, those of
ooRexx keep one post at the most, give a lock an owner that can take it again,
answer `288` for a release by anyone else and `258` where the time of a wait ran
out, and wait without a limit for a time below 0. SysCreateEventSem makes a
semaphore for the null string there, and SysPulseEventSem exists. ooRexx
deprecates these functions. Ruled by the owner on 2026-12-27 (#2362).

## 301. SETLOCAL and ENDLOCAL on Windows

SETLOCAL saves the directory and the environment variables on Windows too and
answers `1`, and ENDLOCAL puts them back, as does the end of a routine or a
method ([rule](r:bif.setlocal.deviation.301)). ooRexx documents both functions
for Linux only: on Windows they answer `0` and do nothing. Ruled by the owner
on 2026-12-27 (#2362).

## 302. A file that another stream has open, on Windows

On Windows, a file that a stream of the program has open can be opened, read,
written, moved and deleted, as on other systems
([rule](r:bif.stream.deviation.302)). ooRexx opens a file for itself alone there,
unless the options `SHARED`, `SHAREREAD` or `SHAREWRITE` say otherwise, so that
a second stream gets `ERROR:13` or reads nothing, also in one program. Ruled by
the owner on 2026-12-27 (#2362).

## 303. A slash before the file name of a caller on Windows

On Windows, a program loaded by a name such as `C:/dir/called.rex` finds the
programs in its own directory ([rule](r:env.search.caller.deviation.303)).
ooRexx on Windows doesn't look there when `new` or `newFile` of `Routine` was
given a name whose last separator is `/`, and `findProgram` answers `.nil`. It
does after `rexx C:/dir/called.rex` and `call 'C:/dir/called.rex'`. Its manual
names the caller's directory as the first place of the search, so this is a bug
of ooRexx, upstream bug #2346. Ruled by the owner on 2026-12-27 (#2362).

## 304. A temporary name that Windows does not allow

On Windows, SysTempFileName answers the null string where every name that the
template can make has a character that Windows allows in no name, such as a `?`
that the call did not make the filler
([rule](r:util.systempfilename.deviation.304)). ooRexx answers such a name,
which no file can have. Ruled by the owner on 2026-12-27 (#2362).

## 305. Names, arguments and the environment are UTF-8 on Windows

On Windows, the names of files, the arguments of the program and the
environment variables are strings in UTF-8
([rule](r:conv.string.deviation.305)). ooRexx uses the ANSI code page of the
system. Every file can be named and every argument read in correxxt, where
ooRexx gives a `?` for a character outside the code page. A program saved in
code page 1252 that names a file with `ü` finds the file in ooRexx and not in
correxxt; saved in UTF-8, it is the other way round. Ruled by the owner on
2026-12-27 (#2362).

## 306. Files equal but for case hash alike

Where file names don't count their case, two `File` objects that `=` finds
equal have the same hash code, so that a `Set` or a `Table` finds one by the
other ([rule](r:class.file.deviation.306)). ooRexx hashes the absolute path as
it is spelled, on Windows and on macOS, against its own rule that objects equal
by `==` hash alike. Ruled by the owner on 2026-12-30.

## 307. A colon after more than one character in FILESPEC on Windows

On Windows `FILESPEC` takes a drive only as one character and a colon at the
start of the name, also after `\\?\` or `\\.\`, and a later colon is part of
the path or the name. ooRexx takes all the text up to and including the first
colon as the drive, wherever that colon stands: for it `a\b:c` has the drive
`a\b:` and the name `c`, `ab:\c` the drive `ab:` and the path `\`, `b.txt:s`
the drive `b.txt:`, the name `s` and no extension, and `\\server\share\f.txt:s`
the drive `\\server\share\f.txt:`. Here `a\b:c` has the path `a\` and the name
`b:c`, `ab:\c` the path `ab:\`, `b.txt:s` the name `b.txt:s` and the extension
`txt:s`, and `\\server\share\f.txt:s` the path `\\server\share\` and the name
`f.txt:s`, as ooRexx's own `.File` and the `_wsplitpath_s` function of the
Windows C runtime divide these four names
([rule](r:bif.filespec.deviation.307)). Ruled by the owner on 2026-12-27.

## 308. A registration that names nothing to call

A host that registers a function, a subcommand handler or an exit handler with a
`NULL` entry point, or with a `NULL` library or procedure name, gets `1001`, and
nothing is registered
([rule](r:native.header.classic-functions.deviation.308)). ooRexx answers `0` for
a `NULL` entry point and holds the name as registered, though no program can call
it, and it crashes for a `NULL` library or procedure name (upstream bug #2347).
Ruled by the owner on 2026-12-28.

## 309. The service program beside the running program

A program that needs the API service and finds no service program in the `bin`
beside its interpreter's library looks for `rxapi` in the directory of the
running program before it looks on `PATH`
([rule](r:util.macrospace.service.deviation.309)). On Linux and macOS ooRexx
looks only in that `bin` and on `PATH`, so a program run from a directory that
holds `rxapi` and is not on the path, as Cargo's build directory holds `rexx`
and `rxapi` together, gets `1004` there. On Windows ooRexx looks beside its own
library, beside the running program and on `PATH`, in that order, and answers
the call with the service that program gives, or `1004` where there is none, as
correxxt does. Ruled by the owner on 2026-12-28 (#2396) for the look beside the
running program, and on 2026-12-29 for a Windows host whose library has no
`rxapi.exe` beside it.

## 310. No service for a program with raised rights

A program that runs with rights that whoever started it lacks, as a
set-user-id program does, uses no API service on a Unix-like system
([rule](r:util.macrospace.service.raised.deviation.310)). Its caller chooses
the service directory and can run a service there, or a program that passes
the connection on to one, so the service's macros, exits and queues would run
the caller's code with the program's rights. On Linux the kernel's mark for a
program started with raised rights decides. On macOS a program whose real and
effective ids differ is refused, and one that `issetugid()` marks but whose ids
are the same, as a host that root started and that has dropped to another user,
or a set-user-id program that has set its real ids to its effective ones, uses a
service in a fixed directory of its user's, `/tmp/correxxt-` and the user's
number, started only from the `rxapi` of its installation, with
`REXX_API_DIR`, `XDG_RUNTIME_DIR`, `TMPDIR` and `PATH` passed over and none of
its environment handed to the service. That directory is taken only where it
belongs to the user, is no link and gives no access to anyone else, so another
user who makes it first keeps the service from that program, whose calls then
answer `1004`, but cannot serve it. Such a
program shares no queues, macros or registrations with programs of the same
user that find their service through those variables. A set-user-id program
that drops to its caller's user this way talks to a service that the caller
can also run, so the caller's code can run in that service with the caller's
rights and whatever the program still holds open, where Linux refuses that
program by its mark. Elsewhere the real and effective ids alone decide, so on
the BSDs a set-user-id program that sets its real ids to its effective ones
uses the service of its environment again. A program with raised rights still
finds external routines, required files and commands through its caller's
`PATH`, `REXX_PATH` and current directory, as in ooRexx, and closing that
search is the host's. Ruled by the owner on 2026-12-29, and for macOS's marked
programs on 2026-12-30.

## 311. One open file for a change of permissions

On a Unix-like system, `setReadOnly` and `setWritable` of a `File` read the mode
of a file and change it on one open file, so that the mode of one file is never
written to another ([rule](r:class.file.permissions.owner.deviation.311)).
ooRexx r14451 can give one file another file's mode there (upstream bug 2354).
On systems other than Linux a file that the user may neither read nor write
keeps its mode there. Ruled by the owner on 2026-12-29. Narrowed for the owner's write
permission and the links on 2026-12-30, which are as in ooRexx r14451 (upstream
bug 2350).

## 312. Withdrawn

A copy has neither the set-user-id nor the set-group-id bit of its source, as in
ooRexx r14451 ([rule](r:util.sysfilecopy.attributes.set-id)). Withdrawn on
2026-12-30, when ooRexx had fixed its bug 2350 (r14447).

## 313. Withdrawn

A socket that `SockSocket` makes or `SockAccept` answers is closed in the
commands that the program runs, as in ooRexx r14451
([rule](r:rxsock.sockets.inherit)). Withdrawn on 2026-12-30, when ooRexx had
fixed its bug 2350 (r14447).

## 314. Withdrawn

A line end in the value of a part's header no longer becomes a blank: `mime.cls`
raises `SYNTAX 88.940` when the value is set, and takes a folded value, as in
ooRexx r14476 ([rule](r:rxsock.mime.headers)). Withdrawn on 2026-12-30, when
ooRexx had fixed its bug 2351 (r14476).

## 315. Withdrawn

`rxftp.cls` shows `XXXX` in place of the passwords of a `SITE PSWD` command, as
in ooRexx r14476 ([rule](r:pkg.rxftp.trace.pswd)). Withdrawn on 2026-12-30, when
ooRexx had fixed its bug 2352 (r14476).

## 316. A HALT that breaks off a SAY's write

A halt that a signal asks for while SAY waits for room in a standard output
that is a pipe is taken at the end of the SAY's clause, where the program's
`CALL ON HALT` or `SIGNAL ON HALT` takes it, as at any other clause
([rule](r:instr.say.halt.deviation.316)). ooRexx r14451 raises it inside the
monitor that writes the SAY's line, where no trap of the program reaches it,
so the program ends with Error 4.1 whatever traps are on. A SAY in a method
that has replied, on an activity of its own, is ended the same way, and that
activity takes the HALT; in ooRexx r14451 that SAY keeps waiting, and the
process does not end. Ruled by the owner on 2026-12-30.

## 317. The macrospace with no service

Where no service can be reached, the functions of the macrospace answer as for
a macrospace that holds no macro: SysDropRexxMacro and SysReorderRexxMacro
answer `2`, SysSaveRexxMacroSpace and SysLoadRexxMacroSpace answer `5`,
SysClearRexxMacroSpace answers `0`, SysQueryRexxMacro answers the null string,
and SysAddRexxMacro answers `1004`, the code for no service
([rule](r:util.macrospace.service.none.deviation.317)). ooRexx r14451 answers
`1`, the code for no storage, for SysAddRexxMacro, SysDropRexxMacro,
SysReorderRexxMacro, SysSaveRexxMacroSpace and SysClearRexxMacroSpace, where
with a service it answers `0`, `2`, `2`, `5` and `0` for the same calls. Ruled
by the owner on 2026-12-30.

## 318. SysFork: a file that both programs write

A stream that is open for writing when SysFork is called writes each line to its
file once, and the lines of the two programs follow in the order in which they
were written ([rule](r:util.sysfork.streams.deviation.318)), as they do in the
standard output. ooRexx writes a line that the stream's buffer still holds in
both programs, and where the buffer is empty, one program writes over the lines
of the other. Whether a line is in the file twice, once or not at all then
follows from how much was in the buffer at the call. Ruled by the owner on
2026-12-30.

## 319. A borrowed method answers as it does in its own class

A method that `define` or a message with a scope runs on an object of another
class raises the error, or answers the missing value, that its own class gives.
This covers more than error codes: for some receivers one side raises a condition
and the other answers. A receiver that lacks a message which a set operation of
`Set` or `Bag` sends it raises `SYNTAX 97.1`
([rule](r:class.object.borrowed-set-operations.deviation.319)), where ooRexx raises
`SYNTAX 93.948` for an argument that is a collection. The `new` of `Object` raises
`SYNTAX 93.967` for every built-in class with instances of a kind of their own
([rule](r:class.object.new.own-kind.deviation.319)), where ooRexx raises `SYNTAX
97.1` for four of them. `Array`'s `delete`, `Object`'s `||` and `Supplier`'s
`allItems` and `allIndexes` treat every receiver that lacks the entry, the string
value or the message alike ([rule](r:class.object.borrowed-native.deviation.319)).
On ooRexx the class of the receiver decides: `delete` raises `SYNTAX 93.966` for an
empty `Queue` and answers `.nil` here, `||` answers for a `Stem` and raises NOSTRING
here, and `allItems` answers `ITEMS` for a `Directory` and raises `SYNTAX 97.1` here.
Ruled by the owner on 2026-12-30 (#2311) and 2026-12-31.

## 320. A character found before a write fails

A stream that cannot write what it holds reads nothing, whether or not `chars`
found a character to read before
([rule](r:class.stream.chars.deviation.320)). ooRexx answers the character that
`chars` found to the next `charIn`, so that `arrayIn('C')` answers one item, and
fails after it. Ruled by the owner on 2026-12-30 (#2319).

## 321. The parent of a device on Windows

On Windows the absolute path of a file whose name is that of a device is that
name alone, so it has no parent: `parent` and `parentFile` answer `.nil` for
every device ([rule](r:class.file.parent.deviation.321)). ooRexx answers so for
`NUL`, `CON`, `PRN` and `AUX`, but takes the last character off the name of a
numbered port, so that the parent of `COM1` is `COM` and its `parentFile` is a
file `COM` in the current directory (upstream bug #2356). Ruled by the owner on
2026-12-30.

## 322. The text of a system error that has a placeholder

On Windows SysGetErrorText answers the description that Windows gives for a
number as it stands, also where it has a placeholder, such as the `%1` of
`Insert the diskette for drive %1.`
([rule](r:util.sysgeterrortext.deviation.322)). ooRexx answers the null string
for each such number, 34, 106 and 129 among them, as it does for a number that
has no description (upstream bug #2357). Ruled by the owner on 2026-12-30.

## 323. A class object's own method after inherit

A class object keeps a method that `setMethod` gave it when it or one of its
superclasses inherits a mixin class or gives one up with `uninherit`
([rule](r:class.methods.deviation.323)). In ooRexx the method is gone, without an
error, though it stays after a `define`, a `delete` and a `subclass`, and an
instance keeps its own methods after all of them (upstream bug #2359). Ruled by the
owner on 2026-12-30.

## 324. A condition while native code runs

Native code that sends a message, or reads or writes a line of a redirection, runs on
to its return when that raises a condition other than SYNTAX which a SIGNAL ON trap of the
calling code takes ([rule](r:native.calls.send.deviation.324)). It can release what
it holds, and the trap takes the condition afterwards. ooRexx leaves the native code
at once. A condition other than SYNTAX that a command handler raises stays raised
when the handler then reads or writes a line of the redirections
([rule](r:native.handlers.redirected.deviation.324)), as it does when the handler
sends a message. ooRexx drops it there and tells nobody, so a handler that raises
ERROR with a return code and then writes its message leaves RC 0
(upstream bug #2361). Ruled by the owner on 2026-12-31.

## 325. A long message from a pipe on Windows

On Windows, a stream reads a message of any length whole from a named pipe that
is opened by the name of a machine, as `\\server\pipe\name`
([rule](r:bif.index.stream.transient.message.deviation.325)). Both engines read
the same message whole where the pipe is opened as `\\.\pipe\name`. In ooRexx
the first read of a message longer than 4096 bytes fails under the machine's
name, and the bytes that it took are lost (upstream bug #2360). CHARS and LINES
answer 0 for such a message and lose its start too, and on a stream opened with
`NOBUFFER` for a shorter one as well. Ruled by the owner on 2026-12-31.

## 326. The value of a Directory's method that returns nothing

The array that `allItems` of a `Directory` answers holds `.nil` for a method that
returns nothing ([rule](r:class.directory.makearray.deviation.326)), as `at` and the
supplier answer. ooRexx leaves its place in the array empty. The array's `items`
counts that place, but `hasIndex` answers 0 for it and a DO OVER leaves it out
(upstream bug #2362). Ruled by the owner on 2026-12-31 (#2311).

## 327. A native request on an object of another class

36 requests of the native API work on an object of one class. An object of
another class raises `SYNTAX 98.901` in each of them. ooRexx checks the class in
the ten requests for a string table, a directory and a supplier. In the other 26,
which work on an array, a stem, a package, a method, a routine or a variable
reference ([rule](r:native.calls.deviation.327)), it does not, and crashes or
answers what it finds in the object's memory. Ruled by the owner on 2026-12-31.

## 328. CHARIN after CHARS on an unbuffered stream

On a transient stream that is opened with `NOBUFFER`, such as a named pipe, a
CHARIN after CHARS or LINES returns the characters that were sent, in order
([rule](r:bif.charin.deviation.328)), as it does on a buffered stream and as
CHARINs of one character do in ooRexx too. In ooRexx a CHARIN of two or more
characters returns the first one, then one that was never sent, and loses the
last one that it was asked for. It does so on Linux and on Windows (upstream bug
#2363). Ruled by the owner on 2026-12-31.

## 329. The items of ADDITIONAL that native code leaves out

`items` of the `ADDITIONAL` array counts only what is there, where native code raises a
SYNTAX error and leaves a substitution out
([rule](r:native.calls.raise.omitted.deviation.329)), and where `::OPTIONS` makes a
SYNTAX error of a command handler's condition that has no description or no return code
([rule](r:native.handlers.escalated.deviation.329)). ooRexx counts the empty places too,
though `hasIndex` answers 0 for them and `allItems` leaves them out (upstream bug
#2364). Ruled by the owner on 2026-12-31.

## 330. The place of a condition from a native routine that native code called

A `SYNTAX` or thrown condition that leaves a native routine is placed at the clause of
Rexx code that runs, also where native code called the routine with `CallRoutine` and
holds the condition ([rule](r:native.calls.condition-object.place.deviation.330)).
ooRexx's condition object has no `POSITION`, `PROGRAM` or `PACKAGE` there, though it has
them where the native code sends the same routine `CALL`, and `DecodeConditionInfo`
gives a null pointer for the program (upstream bug #2365). Where a native method that
`start` began raises the condition, and no Rexx code runs, `PROGRAM` is the null string,
as for a method of the class library
([rule](r:cond.information.object.unpositioned.deviation.330)). ooRexx's object has no
`PROGRAM` then, as in Deviation 296. Ruled by the owner on 2026-12-31.
