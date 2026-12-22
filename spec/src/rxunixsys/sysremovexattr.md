---
element: "SysRemovexattr"
kind: function
syntax: "SysRemovexattr(file, name)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysRemovexattr

SysRemovexattr removes an extended attribute of a file. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysremovexattr.answer]
An extended attribute is a named value that the file system keeps with a
file, and the name of a user attribute starts with `user.`. `SysRemovexattr(file, name)` removes the attribute `name` of
the file `file` and answers `0`, or `-1` with the error `61` for an attribute
that the file does not have and `2` for a file that does not exist. The example
needs a file system that keeps user attributes.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
call SysSetxattr 'c1zqf1', 'user.c1zqa', 'v'
say SysRemovexattr('c1zqf1', 'user.c1zqnone') SysGeterrno()
say SysRemovexattr('c1zqf1', 'user.c1zqa') SysListxattr('c1zqf1')~items
call SysFileDelete 'c1zqf1'
say SysRemovexattr('c1zqnone', 'user.c1zqa') SysGeterrno()
::requires 'rxunixsys' library
```

```output
-1 61
0 0
-1 2
```
