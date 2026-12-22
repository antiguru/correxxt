---
element: "SysSetegid"
kind: function
syntax: "SysSetegid(gid)"
rexxref: "Unix extensions > Process Functions"
---

# SysSetegid

SysSetegid changes the effective group number of the process. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssetegid.answer]
`SysSetegid(gid)` sets the effective group number of the process to `gid`, a
[whole number](r:rxunixsys.index.whole), and answers `0` where the system made
the change and `-1` where it refused. The change asks for a privilege, unless the number is one the process
already has: a process without the privilege, as a program that runs for an
ordinary user, is refused with the error `1`. Setting the number the process
already has succeeds whatever the privilege, which the example shows.

```rexx
say SysSetegid(SysGetegid())
::requires 'rxunixsys' library
```

```output
0
```
