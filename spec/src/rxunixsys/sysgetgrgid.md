---
element: "SysGetgrgid"
kind: function
syntax: "SysGetgrgid(gid, option)"
rexxref: "Unix extensions > User and Group Functions"
---

# SysGetgrgid

SysGetgrgid answers a field of the entry of a group found by number. What every
function of [the rxunixsys library](index.md) shares holds here too. The lookup
sets [the error number](r:rxunixsys.index.errno) to `0` before it looks.

## The result

r[rxunixsys.sysgetgrgid.answer]
`SysGetgrgid(gid, option)` answers one field of the entry of the group with
the number `gid`, a [whole number](r:rxunixsys.index.whole). `option` names the field by its first character in either case: `N` the
name, `G` the number, `P` the password, which is the null string, and `M` the
members, an `Array` of the names of the users that the entry lists, which is
empty where it lists none. The answer is the null string where there is no such
group. An option that starts with another character raises `SYNTAX 40.1` where
the group exists; the null string raises it whether the group exists or not.
The group with the number `0` is named `root` on Linux.

```rexx
say SysGetgrgid(0, 'n') SysGetgrgid(0, 'G') '['SysGetgrgid(0, 'p')']' SysGetgrgid(0, 'M')~class~id
say '['SysGetgrgid(2000000000, 'n')']' '['SysGetgrgid(2000000000, 'x')']' SysGeterrno()
call try "SysGetgrgid(0, 'x')"
call try "SysGetgrgid(2000000000, '')"
call try "SysGetgrgid('x', 'n')"
exit
try:
  signal on syntax name e
  interpret 'say' arg(1)
  return
e: say condition('o')~code
  return
::requires 'rxunixsys' library
```

```output
root 0 [] Array
[] [] 0
40.1
40.1
88.907
```

