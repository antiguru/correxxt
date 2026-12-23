---
element: "SysGeterrno"
kind: function
syntax: "SysGeterrno()"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGeterrno

SysGeterrno answers the number of the error of the last failed call. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgeterrno.answer]
`SysGeterrno()` answers [the error number](r:rxunixsys.index.errno): the
number of the error of the call of the library that failed last. The example
reads it in the clause of the failed call, as [the error number
rule](r:rxunixsys.index.errno) says a program can rely on.

```rexx
say SysUnlink('c1zqnone') SysGeterrno()
say SysMkdirUnix('c1zqd1', 493) SysMkdirUnix('c1zqd1', 493) SysGeterrno()
say SysRmdirUnix('c1zqd1') SysRmdirUnix('c1zqd1') SysGeterrno()
::requires 'rxunixsys' library
```

```output
-1 2
0 -1 17
0 -1 2
```
