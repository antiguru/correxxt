---
element: "SysGetppid"
kind: function
syntax: "SysGetppid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetppid

SysGetppid answers the number of the parent of the process. What every function
of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetppid.answer]
`SysGetppid()` answers the number of the parent of the process: a whole number
that is not the number of the process itself, and `0` for a process that has no
parent.

```rexx
say datatype(SysGetppid(), 'W') (SysGetppid() >= 0) (SysGetppid() <> SysGetpid())
::requires 'rxunixsys' library
```

```output
1 1 1
```
