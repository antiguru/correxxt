---
element: "SysGetgrgid"
kind: function
deviations: [88]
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
empty where it lists none. An option that starts with another character, and
the null string, raise `SYNTAX 40.1`. The group with the number `0` is named
`root` on Linux.

```rexx
say SysGetgrgid(0, 'n') SysGetgrgid(0, 'G') '['SysGetgrgid(0, 'p')']' SysGetgrgid(0, 'M')~class~id
call try "SysGetgrgid(0, 'x')"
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
40.1
88.907
```

## Deviations

r[rxunixsys.sysgetgrgid.deviation.88]
A group that does not exist raises `SYNTAX 40.1`, where ooRexx crashes
(Deviation 88).

```rexx
call try "SysGetgrgid(2000000000, 'n')"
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
40.1
```
