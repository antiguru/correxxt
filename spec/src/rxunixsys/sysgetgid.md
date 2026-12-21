---
element: "SysGetgid"
kind: function
syntax: "SysGetgid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetgid

SysGetgid answers the real group number of the process. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetgid.answer]
`SysGetgid()` answers the real group number of the process, a whole number of
`0` or more.

```rexx
say datatype(SysGetgid(), 'W') (SysGetgid() >= 0)
::requires 'rxunixsys' library
```

```output
1 1
```
