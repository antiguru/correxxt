---
element: "SysWait"
kind: function
syntax: "SysWait()"
rexxref: "Rexx Utilities (RexxUtil) > SysWait (Unix-like systems only)"
deviations: [10]
---

# SysWait

SysWait waits for a child process that the program has made with
[SysFork](sysfork.md) to end, and answers what the system reports about it
([the rule](r:util.sysfork.answer)). A call answers `-1` when there is no child
to wait for ([the rule](r:util.syswait.no-child)).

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
The other activities run while SysWait waits. SysWait waits for any child of the
program, so it can take the child of a command that another activity runs
meanwhile, as in ooRexx: SysWait then answers what the system reports about that
child, and the command's return code is `-1`
([the rule](r:env.commands.rc.reaped)).

r[util.syswait.deviation.10]
A HALT, whether a signal, a
message's `halt` or native code asks for it, ends the wait at once, as [the rule
for the waits a HALT ends](r:conc.halt.deviation.10) says: SysWait answers `-1`,
and the clause that called it finishes before the HALT is taken. The child is
still there, and a later SysWait answers for it. In the example a shell starts a
child and then becomes the interpreter, whose child it is. In ooRexx only a
signal's HALT ends the wait, and only in the activity that the program began on
(Deviation 10).

```rexx
f = SysTempFileName('c1zqsw????.rex')
do line over .resources~halted
  call lineout f, line
end
call lineout f
address system '(sleep 2; exit 3) & exec rexx' f with output stem out.
do i = 1 to out.0
  say out.i
end
call SysFileDelete f
::resource halted
waits = .waits~new~start('go')
do until .local~waiting = 1; call SysSleep 0.01; end
call SysSleep 0.2
say 'this activity runs, and the wait has ended:' waits~completed
say 'halted:' waits~halt('enough')
say waits~result
say 'the child ended with' SysWait() / 256
exit
::class waits
::method go
  signal on halt
  answer = 'none'
  .local~waiting = 1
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
the child ended with 3
```
