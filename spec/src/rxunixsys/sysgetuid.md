---
element: "SysGetuid"
kind: function
syntax: "SysGetuid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetuid

SysGetuid answers the real user number of the process. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetuid.answer]
`SysGetuid()` answers the real user number of the process, a whole number of
`0` or more: the number of the user that started it.

```rexx
say datatype(SysGetuid(), 'W') (SysGetuid() >= 0)
::requires 'rxunixsys' library
```

```output
1 1
```
