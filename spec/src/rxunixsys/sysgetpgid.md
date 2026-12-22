---
element: "SysGetpgid"
kind: function
syntax: "SysGetpgid(pid)"
rexxref: "Unix extensions > Process Functions"
---

# SysGetpgid

SysGetpgid answers the number of the process group of a process. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetpgid.answer]
`SysGetpgid(pid)` answers the number of the process group of the process
`pid`, a whole number greater than `0`, where `0` names the process itself. It
answers `-1` with the error `3` for a process that does not exist. `pid` is a
[whole number](r:rxunixsys.index.whole).

```rexx
say (SysGetpgid(0) > 0) (SysGetpgid(0) == SysGetpgrp()) (SysGetpgid(SysGetpid()) == SysGetpgrp())
say SysGetpgid(999999999) SysGeterrno()
say SysGetpgid(2147483647) SysGeterrno()
::requires 'rxunixsys' library
```

```output
1 1 1
-1 3
-1 3
```
