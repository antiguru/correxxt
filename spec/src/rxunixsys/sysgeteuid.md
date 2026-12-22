---
element: "SysGeteuid"
kind: function
syntax: "SysGeteuid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGeteuid

SysGeteuid answers the effective user number of the process. What every function
of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgeteuid.answer]
`SysGeteuid()` answers the effective user number of the process, a whole
number of `0` or more: the user whose permissions the process has. A file made
by the process belongs to its effective user.

```rexx
say datatype(SysGeteuid(), 'W') (SysGeteuid() >= 0)
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say (SysStat('c1zqf1', 'u') == SysGeteuid())
call SysFileDelete 'c1zqf1'
::requires 'rxunixsys' library
```

```output
1 1
1
```
