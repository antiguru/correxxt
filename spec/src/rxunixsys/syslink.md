---
element: "SysLink"
kind: function
syntax: "SysLink(file, link)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysLink

SysLink gives a file a second name. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.syslink.answer]
`SysLink(file, link)` makes the name `link` a second name of the file
`file`, a hard link, and answers `0`, or `-1` with the error `2` for a `file`
that does not exist and `17` for a `link` that exists. Both names then name one
file, whose number of links is `2`.

```rexx
call lineout 'c1zqf1', 'hello'
call lineout 'c1zqf1'
say SysLink('c1zqf1', 'c1zqh1') SysStat('c1zqf1', 'n') SysStat('c1zqh1', 'n') SysStat('c1zqh1', 's')
say SysLink('c1zqf1', 'c1zqh1') SysGeterrno()
say SysLink('c1zqnone', 'c1zqh2') SysGeterrno()
say SysUnlink('c1zqh1') SysUnlink('c1zqf1')
::requires 'rxunixsys' library
```

```output
0 2 2 6
-1 17
-1 2
0 0
```
