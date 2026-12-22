---
element: "SysGetdirlist"
kind: function
syntax: "SysGetdirlist(dir)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysGetdirlist

SysGetdirlist lists the entries of a directory. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetdirlist.answer]
`SysGetdirlist(dir)` answers an `Array` of the names of the entries of the
directory `dir`: every entry, `.` and `..` included and files that start with a
dot too, each once and in an order that is not specified. The array is empty
where the directory cannot be listed, and the error is then `2` for a name that
does not exist and `20` for one that is not a directory.

```rexx
call SysMkdirUnix 'c1zqd1', 493
call lineout 'c1zqd1/b', 'x'
call lineout 'c1zqd1/b'
call lineout 'c1zqd1/.a', 'x'
call lineout 'c1zqd1/.a'
call SysMkdirUnix 'c1zqd1/c', 493
list = SysGetdirlist('c1zqd1')
say list~class~id list~items
sorted = list~sort
do name over sorted~allItems
  say name
end
say SysGetdirlist('c1zqd1/c')~items SysGetdirlist('c1zqd1/b')~items SysGeterrno()
say SysGetdirlist('c1zqnone')~items SysGeterrno()
call SysRmdirUnix 'c1zqd1/c'
call SysFileDelete 'c1zqd1/b'
call SysFileDelete 'c1zqd1/.a'
call SysRmdirUnix 'c1zqd1'
::requires 'rxunixsys' library
```

```output
Array 5
.
..
.a
b
c
2 0 20
0 2
```
