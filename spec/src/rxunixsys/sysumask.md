---
element: "SysUmask"
kind: function
syntax: "SysUmask(mask)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysUmask

SysUmask sets the mask of the permissions that new files do not get. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysumask.answer]
`SysUmask(mask)` sets the mask of the permission bits that a file or
directory made by the process does not get, and answers the mask that was in
force before. The mask is a [whole number](r:rxunixsys.index.whole), and only
its low nine bits count: `18` is `022`, which holds back the write bits of the
group and of others, and `512` is `0`. The mask belongs to the process, so that
a program restores the mask it found.

```rexx
old = SysUmask(18)
say SysUmask(63) SysUmask(0) SysUmask(512)
say SysUmask(old) (SysUmask(old) == old)
::requires 'rxunixsys' library
```

```output
18 63 0
0 1
```
