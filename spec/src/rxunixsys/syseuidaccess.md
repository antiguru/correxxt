---
element: "SysEuidaccess"
kind: function
syntax: "SysEuidaccess(file, mode)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysEuidaccess

SysEuidaccess asks whether the process, with its effective user and group, may
use a file. What every function of [the rxunixsys library](index.md) shares
holds here too.

## The result

r[rxunixsys.syseuidaccess.answer]
`SysEuidaccess(file, mode)` asks what [SysAccess](sysaccess.md) asks, of the
effective user and group of the process, and answers as it does: `0` where the
access is allowed, and `-1` where it is not, with the error `13` for a refused
permission and `2` for a name that does not exist.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
call SysChmod 'c1zqf1', 'rwxrwxrwx'
say SysEuidaccess('c1zqf1', 0) SysEuidaccess('c1zqf1', 7)
call SysChmod 'c1zqf1', 'rw-rw-rw-'
say SysEuidaccess('c1zqf1', 1) SysGeterrno()
call SysFileDelete 'c1zqf1'
say SysEuidaccess('c1zqnone', 4) SysGeterrno()
::requires 'rxunixsys' library
```

```output
0 0
-1 13
-1 2
```

## The mode

r[rxunixsys.syseuidaccess.mode]
`SysEuidaccess` looks only at the bits `1`, `2` and `4` of its mode, and
ignores every other bit: a mode of `8` asks as `0` does, and `9` asks as `1`
does, so that the call raises no error for them. This differs from
`SysAccess`, which answers `-1` with the error `22` for any other bit.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
call SysChmod 'c1zqf1', 'rw-rw-rw-'
say SysEuidaccess('c1zqf1', 8) SysEuidaccess('c1zqf1', 16) SysEuidaccess('c1zqf1', 9) SysEuidaccess('c1zqf1', 6)
say SysAccess('c1zqf1', 8)
call SysFileDelete 'c1zqf1'
::requires 'rxunixsys' library
```

```output
0 0 -1 0
-1
```
