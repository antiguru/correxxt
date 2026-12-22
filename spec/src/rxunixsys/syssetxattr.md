---
element: "SysSetxattr"
kind: function
syntax: "SysSetxattr(file, name, value)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysSetxattr

SysSetxattr sets an extended attribute of a file. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssetxattr.answer]
An extended attribute is a named value that the file system keeps with a
file, and the name of a user attribute starts with `user.`. `SysSetxattr(file, name, value)` makes or replaces the
attribute `name` of the file `file` with `value` and answers `0`, or `-1` with
the error `2` for a file that does not exist, `95` for a name that does not
start with a known prefix such as `user.` and `22` for a name that is only a
prefix. The example needs a file system that keeps user attributes.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say SysSetxattr('c1zqf1', 'user.c1zqa', 'val') SysGetxattr('c1zqf1', 'user.c1zqa')
say SysSetxattr('c1zqf1', 'user.c1zqa', 'new') SysGetxattr('c1zqf1', 'user.c1zqa')
say SysSetxattr('c1zqf1', 'user.c1zqb', '') '['SysGetxattr('c1zqf1', 'user.c1zqb')']'
say SysSetxattr('c1zqf1', 'c1zqa', 'v') SysGeterrno()
say SysSetxattr('c1zqf1', 'user.', 'v') SysGeterrno()
call SysFileDelete 'c1zqf1'
say SysSetxattr('c1zqnone', 'user.c1zqa', 'v') SysGeterrno()
::requires 'rxunixsys' library
```

```output
0 val
0 new
0 []
-1 95
-1 22
-1 2
```
