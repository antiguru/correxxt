---
element: "SysGetegid"
kind: function
syntax: "SysGetegid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetegid

SysGetegid answers the effective group number of the process. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetegid.answer]
`SysGetegid()` answers the effective group number of the process, a whole
number of `0` or more: the group whose permissions the process has.

```rexx
say datatype(SysGetegid(), 'W') (SysGetegid() >= 0)
::requires 'rxunixsys' library
```

```output
1 1
```
