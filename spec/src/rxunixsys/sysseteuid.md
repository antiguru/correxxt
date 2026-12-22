---
element: "SysSeteuid"
kind: function
syntax: "SysSeteuid(uid)"
rexxref: "Unix extensions > Process Functions"
---

# SysSeteuid

SysSeteuid changes the effective user number of the process. What every function
of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysseteuid.answer]
`SysSeteuid(uid)` sets the effective user number of the process to `uid`, a
[whole number](r:rxunixsys.index.whole), and answers `0` where the system made
the change and `-1` where it refused. The change asks for a privilege, unless the number is one the process
already has: a process without the privilege, as a program that runs for an
ordinary user, is refused with the error `1`. Setting the number the process
already has succeeds whatever the privilege, which the example shows.

```rexx
say SysSeteuid(SysGeteuid())
::requires 'rxunixsys' library
```

```output
0
```
