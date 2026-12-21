---
element: "SysUnlink"
kind: function
syntax: "SysUnlink(file)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysUnlink

SysUnlink removes a name of a file. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.sysunlink.answer]
`SysUnlink(file)` removes the name `file`, a symbolic link itself when it is
one, and answers `0`, or `-1` with the error `2` for a name that does not exist
and `21` for a directory. The file goes when its last name does.

```rexx
call lineout 'c1zqf1', 'hello'
call lineout 'c1zqf1'
call SysLink 'c1zqf1', 'c1zqh1'
call SysSymlink 'c1zqf1', 'c1zql1'
say SysUnlink('c1zqh1') SysStat('c1zqf1', 'n')
say SysUnlink('c1zql1') SysStat('c1zqf1', 's')
say SysUnlink('c1zql1') SysGeterrno()
call SysMkdirUnix 'c1zqd1', 493
say SysUnlink('c1zqd1') SysGeterrno()
call SysRmdirUnix 'c1zqd1'
say SysUnlink('c1zqf1') SysUnlink('c1zqf1') SysGeterrno()
::requires 'rxunixsys' library
```

```output
0 1
0 6
-1 2
-1 21
0 -1 2
```
