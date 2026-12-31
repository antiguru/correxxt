---
element: "SysFork"
kind: function
syntax: "SysFork()"
deviations: [42, 318]
rexxref: "Rexx Utilities (RexxUtil) > SysFork (Unix-like systems only)"
---

# SysFork

SysFork makes a copy of the running program, and both go on after the call.
The calls that correxxt refuses are listed in [Deviation
42](r:util.sysfork.deviation.42).

## Arguments

r[util.sysfork.args]
SysFork takes no argument. Any argument raises `SYNTAX 88.922`, and the call
copies the program only when it has none. The same holds for an omitted
place that is followed by an argument.

```rexx
call try "SysFork(1)"
call try "SysFork('')"
call try "SysFork(.nil)"
call try "SysFork(, 1)"
call try "SysFork(1, 2)"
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

## The two programs

r[util.sysfork.answer]
A call answers `0` in the copy, the child, and the child's process number in
the original, its parent. The child starts with the parent's variables, objects,
open streams and queues, and goes on with the clause after the call. What either
one sets later the other does not see, but both use the same files, session
queue and named queues. [SysWait](syswait.md) in the parent waits for the child.
For a child that ended with EXIT and a whole number from `0` to `255` it answers
256 times that number. What the program wrote to its standard output and standard
error before the call comes before what the child writes there, so the call waits
where another activity's write there [waits for room](r:instr.say.halt). A halt
that ends that wait leaves the program without a child, and the call answers `-1`.
A test shows this, since the wait needs a reader outside the program.

```rexx
who = 'parent'
pid = SysFork()
if pid = 0 then do
  who = 'child'
  exit 3
end
say datatype(pid, 'W') SysWait() who
```

```output
1 768 parent
```

r[util.sysfork.end]
The child ends as a program does. It reports an error that it does not trap,
and ends all calls of routines and methods that it was made in.

```rexx
say 'forks'
call inside
say 'after the call'
exit
inside:
  if SysFork() = 0 then exit 5
  say 'the child ended with' SysWait() / 256
  return
```

```output
forks
the child ended with 5
after the call
```

## Deviations

r[util.sysfork.child.deviation.42]
The child has the main activity alone: the other activities of the parent are
gone from it, with what they had not done yet, and a lock that one of them held
stays held. A wait for one of them is a wait that nothing can end, as in
[Deviation 20](r:conc.locks.deviation.20). An object whose lock is held in this
way gets no `UNINIT` as the child ends. In ooRexx a child made while other
activities run, or after one has run, does not end, and the first answer that a
queue gives after the fork can be the one meant for the other program.

```rexx
m = .worker~new~start('work')
call SysSleep 0.1
if SysFork() = 0 then do
  call SysSleep 1
  say 'child'
  exit 4
end
say m~result SysWait() / 256
::class worker
::method work
  call SysSleep 0.3
  return 'done'
::method uninit
  say 'uninit'
```

```output
child
done 4
uninit
```

r[util.sysfork.streams.deviation.318]
A stream that is open for writing at the call goes on in both programs at one
place in its file. A line written before the call is in the file once, and the
lines that the two write after it follow in the order in which they were
written. In ooRexx, both programs write what the stream still holds in its
buffer at the call, so it is in the file twice. Where the buffer is empty, as
with `NOBUFFER` or after FLUSH, each program writes at a place of its own, and
one writes over the lines of the other, unless the stream was opened with
`APPEND`.

```rexx
s = .stream~new('spec-sysfork-zq.tmp')
do how over .array~of('write replace', 'write replace nobuffer')
  say s~open(how)
  s~lineout('before')
  if SysFork() = 0 then do
    s~lineout('child')
    s~close
    exit
  end
  call SysWait
  s~lineout('parent')
  s~close
  say s~arrayIn~toString('Line', ' ')
  s~close
end
call SysFileDelete 'spec-sysfork-zq.tmp'
```

```output
READY:
before child parent
READY:
before child parent
```

r[util.sysfork.deviation.42]
SysFork raises `SYNTAX 48.1` where the child would lack a thread that the
program returns to: in an activity other than the main one, in a method or
routine that native code calls, in a program that a host runs through the API,
and in the main activity while another one waits beneath it for want of a
thread ([Deviation 14](r:conc.locks.deviation.14)). The error's text says which
it is. The call makes no child and changes nothing, so that a program that traps
the error goes on. ooRexx makes the child, which can go on in the host's code.
Such a child of another activity does not end there.

```rexx
say .worker~new~start('work')~result
say 'no child:' SysWait()
say FxSend(.worker~new, 'work')
say FxSend(.worker~new, 'fork')
x = .worker~new~start('fork')~result
say 'not reached'
::requires 'specfixture' LIBRARY
::class worker
::method work
  signal on syntax
  return SysFork()
syntax:
  return 'trapped' condition('o')~code
::method fork
  return SysFork()
```

```output rc=208
trapped 48.1
no child: -1
trapped 48.1
condition 48.1
```
