---
element: "SysWait"
kind: function
syntax: "SysWait()"
rexxref: "Rexx Utilities (RexxUtil) > SysWait (Unix-like systems only)"
deviations: [10]
---

# SysWait

SysWait waits for a child process that the program has made with
[SysFork](sysfork.md) to end, and answers what the system reports about it.
[SysFork](sysfork.md) is refused ([Deviation
42](r:util.sysfork.deviation.42)), so that a program has no child process to
wait for. A call answers `-1` when there is no child to wait for ([the
rule](r:util.syswait.no-child)).

## Arguments

r[util.syswait.args]
SysWait takes no argument. Any argument raises `SYNTAX 88.922`, whether it is
a string, an object that has no string value, or an omitted place that is
followed by another argument.

```rexx
call try "SysWait(1)"
call try "SysWait('')"
call try "SysWait(.nil)"
call try "SysWait(, 1)"
call try "SysWait(1, 2)"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
```

```output
88.922
88.922
88.922
88.922
88.922
```

## No child

r[util.syswait.no-child]
A call of SysWait made when the program has no child process that it could
wait for answers `-1`. The example runs the calls in a program of its own, which has
no child.

```rexx
address system 'rexx -e "say SysWait(); say SysWait()"' with output stem r.
do i = 1 to r.0
  say r.i
end
```

```output
-1
-1
```

## While it waits

r[util.syswait.waiting]
The other activities run while SysWait waits.

r[util.syswait.deviation.10]
A HALT, whether a signal, a
message's `halt` or native code asks for it, ends the wait at once, as [the rule
for the waits a HALT ends](r:conc.halt.deviation.10) says: SysWait answers `-1`,
and the clause that called it finishes before the HALT is taken. The child is
still there, and a later SysWait answers for it. In the example an activity
waits for the child that a command of another activity started, and is halted
while it waits. In ooRexx only a signal's HALT ends the wait, and only in the activity
that the program began on (Deviation 10).

```rexx
f = SysTempFileName('c1zqsw????.rex')
do line over .resources~halted
  call lineout f, line
end
call lineout f
address system 'rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource halted
command = .waits~new
sleeps = command~start('sleeps')
call SysSleep 0.3
waits = command~start('waits')
call SysSleep 0.3
say 'this activity runs, and the wait has ended:' waits~completed
say 'halted:' waits~halt('enough')
say waits~result
say 'the command has ended:' sleeps~completed
exit
::class waits
::method sleeps unguarded
  address system 'sleep 2'
  return 0
::method waits unguarded
  signal on halt
  answer = 'none'
  answer = SysWait()
  return 'not halted' answer
halt:
  return 'answered' answer
::END
```

```output
this activity runs, and the wait has ended: 0
halted: 1
answered -1
the command has ended: 0
```
