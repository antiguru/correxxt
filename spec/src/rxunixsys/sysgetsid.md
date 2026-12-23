---
element: "SysGetsid"
kind: function
syntax: "SysGetsid(pid)"
rexxref: "Unix extensions > Process Functions"
---

# SysGetsid

SysGetsid answers the number of the session of a process. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetsid.answer]
`SysGetsid(pid)` answers the number of the session of the process `pid`, a
whole number greater than `0`, where `0` names the process itself. It answers
`-1` with the error `3` for a process that does not exist. `pid` is a [whole
number](r:rxunixsys.index.whole).

```rexx
say (SysGetsid(0) > 0) (SysGetsid(SysGetpid()) == SysGetsid(0))
say SysGetsid(999999999) SysGeterrno()
::requires 'rxunixsys' library
```

```output
1 1
-1 3
```
