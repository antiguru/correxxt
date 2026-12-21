---
element: "SysGetxattr"
kind: function
syntax: "SysGetxattr(file, name)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGetxattr

SysGetxattr reads an extended attribute of a file. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetxattr.answer]
An extended attribute is a named value that the file system keeps with a
file, and the name of a user attribute starts with `user.`. `SysGetxattr(file, name)` answers the value of the
attribute `name` of the file `file`, up to its first null character, or the null
string where there is none: with the error `61` for an attribute that the file
does not have and `2` for a file that does not exist. The example needs a file
system that keeps user attributes.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say '['SysGetxattr('c1zqf1', 'user.c1zqa')']' SysGeterrno()
say SysSetxattr('c1zqf1', 'user.c1zqc', 'a' || '00'x || 'b') c2x(SysGetxattr('c1zqf1', 'user.c1zqc'))
call SysFileDelete 'c1zqf1'
say '['SysGetxattr('c1zqnone', 'user.c1zqa')']' SysGeterrno()
::requires 'rxunixsys' library
```

```output
[] 61
0 61
[] 2
```
