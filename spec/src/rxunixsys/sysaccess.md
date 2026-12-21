---
element: "SysAccess"
kind: function
syntax: "SysAccess(file, mode)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysAccess

SysAccess asks whether the process may use a file. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysaccess.answer]
`SysAccess(file, mode)` asks whether the process, with its real user and
group, may use the file `file` as `mode` says. `mode` is a [whole
number](r:rxunixsys.index.whole), the sum of `4` for reading, `2` for writing
and `1` for executing, or `0` for asking only whether the file exists. The call
answers `0` where the access is allowed and `-1` where it is not, with the error
`13` for a refused permission and `2` for a name that does not exist. It answers
`-1` with the error `22` for a mode that has another bit.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
call SysChmod 'c1zqf1', 'rw-rw-rw-'
say SysAccess('c1zqf1', 0) SysAccess('c1zqf1', 4) SysAccess('c1zqf1', 2) SysAccess('c1zqf1', 6)
say SysAccess('c1zqf1', 1) SysGeterrno()
say SysAccess('c1zqf1', 7) SysGeterrno()
call SysChmod 'c1zqf1', 'rwxrwxrwx'
say SysAccess('c1zqf1', 1) SysAccess('c1zqf1', 7)
say SysAccess('c1zqf1', 8) SysGeterrno()
say SysAccess('c1zqf1', 16) SysGeterrno()
call SysFileDelete 'c1zqf1'
say SysAccess('c1zqnone', 0) SysGeterrno()
::requires 'rxunixsys' library
```

```output
0 0 0 0
-1 13
-1 13
0 0
-1 22
-1 22
-1 2
```
