---
element: "SysKill"
kind: function
syntax: "SysKill(pid, signal)"
rexxref: "Unix extensions > Process Functions"
---

# SysKill

SysKill sends a signal to a process. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.syskill.answer]
`SysKill(pid, signal)` sends the signal with the number `signal` to the
process `pid`, as the `kill` command does, and answers `0`, or `-1` with the
error `3` for a process that does not exist, `1` for one that the process may
not signal and `22` for a signal number that does not exist. A `pid` of `0`
names every process of the process group of the process, itself included. The
signal `0` sends nothing and asks only whether the process could be signalled.
The other signals do what the process has set for them with
[SysSignal](syssignal.md), or what the system does by default: a signal sent to
the program itself can end it, which the example does not do. Both arguments
are [whole numbers](r:rxunixsys.index.whole).

```rexx
say SysKill(SysGetpid(), 0) SysKill(0, 0)
say SysKill(999999999, 0) SysGeterrno()
say SysKill(SysGetpid(), 99999) SysGeterrno()
say SysKill(SysGetpid(), '-1') SysGeterrno()
::requires 'rxunixsys' library
```

```output
0 0
-1 3
-1 22
-1 22
```
