---
element: "SysChown"
kind: function
syntax: "SysChown(file, uid, gid)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysChown

SysChown changes the owner and the group of a file. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syschown.answer]
`SysChown(file, uid, gid)` changes the owner and the group of the file
`file`, following a symbolic link, and answers `0` or `-1`. A `uid` or `gid` of `-1` leaves that one as it is, so that `-1` for both
changes nothing and always succeeds on a file that exists; the error is `2` for
a name that does not exist. Giving a file to another user, or to a group that
the process is not a member of, is refused unless the process is privileged,
with the error `1`. Both numbers are [whole numbers](r:rxunixsys.index.whole).

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
say SysChown('c1zqf1', -1, -1) SysChown('c1zqf1', SysGeteuid(), SysGetegid())
say (SysStat('c1zqf1', 'u') == SysGeteuid()) (SysStat('c1zqf1', 'g') == SysGetegid())
say SysChown('c1zqnone', -1, -1) SysGeterrno()
call SysFileDelete 'c1zqf1'
::requires 'rxunixsys' library
```

```output
0 0
1 1
-1 2
```
