---
element: "SysListxattr"
kind: function
syntax: "SysListxattr(file)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysListxattr

SysListxattr lists the extended attributes of a file. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syslistxattr.answer]
An extended attribute is a named value that the file system keeps with a
file, and the name of a user attribute starts with `user.`. `SysListxattr(file)` answers an `Array` of the names of the
attributes of the file `file`, in an order that is not specified, and an empty
`Array` for a file with none. Where the file does not exist, it answers the null
string and not an array, with the error `2`. The example needs a file system
that keeps user attributes.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
list = SysListxattr('c1zqf1')
say list~class~id list~items
call SysSetxattr 'c1zqf1', 'user.c1zqb', 'v'
call SysSetxattr 'c1zqf1', 'user.c1zqa', 'v'
list = SysListxattr('c1zqf1')
say list~class~id list~items
do name over list~sort~allItems
  say name
end
call SysFileDelete 'c1zqf1'
say '['SysListxattr('c1zqnone')']' SysGeterrno()
::requires 'rxunixsys' library
```

```output
Array 0
Array 2
user.c1zqa
user.c1zqb
[] 2
```
