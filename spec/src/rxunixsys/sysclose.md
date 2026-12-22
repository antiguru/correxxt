---
element: "SysClose"
kind: function
deviations: [92]
syntax: "SysClose(fd)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysClose

SysClose closes a file descriptor. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.sysclose.answer]
`SysClose(fd)` closes the file descriptor `fd` of the process, a [whole
number](r:rxunixsys.index.whole), and answers `0`, or `-1` with the error `9`
for a number that is not an open descriptor.

```rexx
say SysClose(999) SysGeterrno()
say SysClose('-1') SysGeterrno()
::requires 'rxunixsys' library
```

```output
-1 9
-1 9
```

## Deviations

r[rxunixsys.sysclose.deviation.92]
The interpreter's own descriptors, such as those of the streams a program has
open, are numbered 1000 or above. They are not the program's to close:
`SysClose` answers `-1` with the error `9` for each, `SockClose` answers `-1`,
and the interpreter goes on using them. ooRexx numbers its descriptors from 3,
and a program can close them (Deviation 92). A test shows this in a process of
its own, since it tries to close every one of them.
