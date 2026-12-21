---
element: "SysSignal"
kind: function
syntax: "SysSignal(signal, action)"
rexxref: "Unix extensions > Process Functions"
---

# SysSignal

SysSignal sets what the process does on receiving a signal. What every function
of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssignal.action]
`SysSignal(signal, action)` sets what the process does on receiving the
signal with the number `signal`: `action` is `D` for the default action of the
system and `I` for ignoring it, by its first character in either case, and any
other first character, and the null string, raise `SYNTAX 40.1`. The call
answers `0` whether the system took the change or not: a signal number that
does not exist, `0`, and the signals `9` and `19`, whose action cannot be set,
are refused, and then `SysGeterrno()` answers `22`. A signal that is ignored
does not stop the program when it is sent, as the example shows for
[SysKill](syskill.md). A `SysSignal` of the signals that the interpreter
handles itself, as `2` is, replaces its handling for as long as the program
runs.

```rexx
say SysSignal(12, 'I') SysKill(SysGetpid(), 12) 'survived'
say SysSignal(12, 'i') SysSignal(12, 'Ignore') SysSignal(12, 'D') SysSignal(12, 'default')
say SysSignal(99999, 'D') SysGeterrno()
say SysSignal(0, 'I') SysGeterrno()
say SysSignal(9, 'I') SysGeterrno()
say SysSignal(19, 'D') SysGeterrno()
call try "SysSignal(12, 'x')"
call try "SysSignal(12, '')"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
::requires 'rxunixsys' library
```

```output
0 0 survived
0 0 0 0
0 22
0 22
0 22
0 22
40.1
40.1
```
