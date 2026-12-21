---
element: "SysMkdirUnix"
kind: function
syntax: "SysMkdirUnix(dir, mode)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysMkdirUnix

SysMkdirUnix makes a directory. Its name carries the suffix `Unix` because
[RexxUtil](../rexxutil/index.md) has a function `SysMkDir`. What every function
of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysmkdirunix.answer]
`SysMkdirUnix(dir, mode)` makes the directory `dir` and answers `0`, or
answers `-1` where it cannot: the error is `17` for a name that exists, whatever
it is, and `2` for a name whose directory does not exist. `mode` is a [whole
number](r:rxunixsys.index.whole) that is the permissions of the new directory as
the decimal value of the bits that [SysChmod](syschmod.md) writes as
`rwxrwxrwx`, so that `493` is `rwxr-xr-x`. The permissions that the new
directory gets are `mode` less the bits of [the mask](sysumask.md).

```rexx
call SysUmask 18
say SysMkdirUnix('c1zqd1', 493) SysStat('c1zqd1', 'p')
say SysMkdirUnix('c1zqd2', 511) SysStat('c1zqd2', 'p')
say SysMkdirUnix('c1zqd3', 448) SysStat('c1zqd3', 'p')
call SysUmask 0
say SysMkdirUnix('c1zqd4', 511) SysStat('c1zqd4', 'p')
call SysUmask 18
say SysMkdirUnix('c1zqd1', 493) SysGeterrno()
say SysMkdirUnix('c1zqd1/c1zqd5/c1zqd6', 493) SysGeterrno()
say SysMkdirUnix('c1zqd1/c1zqd5', 493) SysMkdirUnix('c1zqd1/c1zqd5/c1zqd6', 493)
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say SysMkdirUnix('c1zqf1', 493) SysGeterrno()
call SysFileDelete 'c1zqf1'
say SysRmdirUnix('c1zqd1/c1zqd5/c1zqd6') SysRmdirUnix('c1zqd1/c1zqd5') SysRmdirUnix('c1zqd1')
say SysRmdirUnix('c1zqd2') SysRmdirUnix('c1zqd3') SysRmdirUnix('c1zqd4')
::requires 'rxunixsys' library
```

```output
0 drwxr-xr-x
0 drwxr-xr-x
0 drwx------
0 drwxrwxrwx
-1 17
-1 2
0 0
-1 17
0 0 0
0 0 0
```
