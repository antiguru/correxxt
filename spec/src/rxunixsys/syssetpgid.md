---
element: "SysSetpgid"
kind: function
syntax: "SysSetpgid(pid, group)"
rexxref: "Unix extensions > Process Functions"
---

# SysSetpgid

SysSetpgid moves a process into a process group. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssetpgid.answer]
`SysSetpgid(pid, group)` moves the process `pid` into the process group
`group`, where `0` for `pid` names the process itself and `0` for `group` the
group whose number is that of the process `pid`. It answers `0` where the
system made the change and `-1` where it refused: with the error `3` for a
process that does not exist and `1` for a change the process may not make. Both
arguments are [whole numbers](r:rxunixsys.index.whole). The example shows only
the refusals that hold in every run.

```rexx
say SysSetpgid(999999999, 0) SysGeterrno()
say SysSetpgid(2147483647, 2147483647) SysGeterrno()
::requires 'rxunixsys' library
```

```output
-1 3
-1 3
```
