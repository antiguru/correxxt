---
element: "SysSymlink"
kind: function
syntax: "SysSymlink(target, link)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysSymlink

SysSymlink makes a symbolic link. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.syssymlink.answer]
`SysSymlink(target, link)` makes a symbolic link named `link` that holds the
text `target`, and answers `0`, or `-1` with the error `17` for a `link` that
exists. `target` is stored as written, not resolved and not checked: it need not
exist, and a relative one is read relative to the directory of `link` when the
link is used.

```rexx
call lineout 'c1zqf1', 'hello'
call lineout 'c1zqf1'
call SysChmod 'c1zqf1', 'rw-r--r--'
say SysSymlink('c1zqf1', 'c1zql1') SysStat('c1zql1', 's') SysStat('c1zql1', 'p')
say SysSymlink('c1zqf1', 'c1zql1') SysGeterrno()
say SysSymlink('c1zqnone', 'c1zql2') '['SysStat('c1zql2', 's')']' SysGeterrno()
say SysUnlink('c1zql1') SysUnlink('c1zql2') SysUnlink('c1zqf1')
::requires 'rxunixsys' library
```

```output
0 6 -rw-r--r--
-1 17
0 [] 2
0 0 0
```
