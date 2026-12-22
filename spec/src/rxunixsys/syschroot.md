---
element: "SysChroot"
kind: function
syntax: "SysChroot(dir)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysChroot

SysChroot changes the root directory of the process. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syschroot.answer]
`SysChroot(dir)` asks for the directory `dir` to become the root directory of
the process and answers `0`, or `-1`: with the error `2` for a name that does not
exist, and `1` where the process may not change its root directory, which is a
privilege.

```rexx
say SysChroot('c1zqnone') SysGeterrno()
::requires 'rxunixsys' library
```

```output
-1 2
```
