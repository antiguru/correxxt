---
element: "SysStat"
kind: function
syntax: "SysStat(file, option)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysStat

SysStat answers an item of the information the system holds about a file. What
every function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysstat.answer]
`SysStat(file, option)` answers one item of the information the system holds
about the file `file`, following a symbolic link, as `option` names it by its
first character in either case: `D` the number of the device that holds it, `I`
its inode number, `N` its number of links, `U` and `G` the numbers of its owner
and group, `R` the number of the device it is, `S` its size in bytes, `A`, `M`
and `C` the times of its last access, modification and change of status, and
`P` its permissions. A number is written as a whole number. A time is in the
local time of the program, written `YYYY-MM-DD HH:MM:SS`. The permissions are
ten characters as the `ls` command writes them: the type of the file (`-` for a
regular file, `d` for a directory, `l` never, since a link is followed, `c`,
`b`, `p` and `s` for the other types) and the nine characters that
[SysChmod](syschmod.md) takes, with `s`, `S`, `t` and `T` for the special
permissions. The answer is the null string where the call fails, with the error
`2` for a name that does not exist.

```rexx
call lineout 'c1zqf1', 'hello'
call lineout 'c1zqf1'
call SysChmod 'c1zqf1', 'rw-r-----'
say SysStat('c1zqf1', 's') SysStat('c1zqf1', 'n') SysStat('c1zqf1', 'p')
say (SysStat('c1zqf1', 'u') == SysGeteuid())
say datatype(SysStat('c1zqf1', 'd'), 'W') datatype(SysStat('c1zqf1', 'i'), 'W') SysStat('c1zqf1', 'r')
say SysSetFileDateTime('c1zqf1', '2001-02-03', '04:05:06')
say SysStat('c1zqf1', 'm') SysStat('c1zqf1', 'Modified') SysStat('c1zqf1', 'M')
say length(SysStat('c1zqf1', 'a')) length(SysStat('c1zqf1', 'c')) verify(SysStat('c1zqf1', 'c'), '0123456789-: ')
say substr(SysStat('c1zqf1', 'a'), 5, 1) substr(SysStat('c1zqf1', 'a'), 11, 1) substr(SysStat('c1zqf1', 'a'), 14, 1)
say '['SysStat('c1zqnone', 's')']' SysGeterrno() '['SysStat('c1zqnone', 'p')']' SysGeterrno()
call SysMkdirUnix 'c1zqd1', 493
say left(SysStat('c1zqd1', 'p'), 1) (SysStat('c1zqd1', 'n') >= 2)
call SysRmdirUnix 'c1zqd1'
call SysFileDelete 'c1zqf1'
::requires 'rxunixsys' library
```

```output
6 1 -rw-r-----
1
1 1 0
0
2001-02-03 04:05:06 2001-02-03 04:05:06 2001-02-03 04:05:06
19 19 0
-   :
[] 2 [] 2
d 1
```
