---
element: "SysGetpid"
kind: function
syntax: "SysGetpid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetpid

SysGetpid answers the number of the process. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetpid.answer]
`SysGetpid()` answers the number of the process that runs the program: a
whole number greater than `0`, the same for every call while the program runs.
The number depends on the run, so the example shows only that it is one.

```rexx
say datatype(SysGetpid(), 'W') (SysGetpid() > 0) (SysGetpid() == SysGetpid())
::requires 'rxunixsys' library
```

```output
1 1 1
```
