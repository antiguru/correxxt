---
element: "SysRmdirUnix"
kind: function
syntax: "SysRmdirUnix(dir)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysRmdirUnix

SysRmdirUnix removes an empty directory. Its name carries the suffix `Unix`
because [RexxUtil](../rexxutil/index.md) has a function `SysRmDir`. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysrmdirunix.answer]
`SysRmdirUnix(dir)` removes the directory `dir`, which must be empty, and
answers `0`, or `-1` with the error `2` for a name that does not exist, `20` for
one that is not a directory and `39` for a directory that is not empty.

```rexx
call SysMkdirUnix 'c1zqd1', 493
call SysMkdirUnix 'c1zqd1/c1zqd5', 493
say SysRmdirUnix('c1zqd1') SysGeterrno()
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say SysRmdirUnix('c1zqf1') SysGeterrno()
call SysFileDelete 'c1zqf1'
say SysRmdirUnix('c1zqnone') SysGeterrno()
say SysRmdirUnix('c1zqd1/c1zqd5') SysRmdirUnix('c1zqd1')
::requires 'rxunixsys' library
```

```output
-1 39
-1 20
-1 2
0 0
```
