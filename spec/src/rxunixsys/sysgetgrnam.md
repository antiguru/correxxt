---
element: "SysGetgrnam"
kind: function
deviations: [88]
syntax: "SysGetgrnam(group, option)"
rexxref: "Unix extensions > User and Group Functions"
---

# SysGetgrnam

SysGetgrnam answers a field of the entry of a group found by name. What every
function of [the rxunixsys library](index.md) shares holds here too. The lookup
sets [the error number](r:rxunixsys.index.errno) to `0` before it looks.

## The result

r[rxunixsys.sysgetgrnam.answer]
`SysGetgrnam(group, option)` answers one field of the entry of the group named
`group`. `option` names the field by its first character in either case: `N` the
name, `G` the number, `P` the password, which is the null string, and `M` the
members, an `Array` of the names of the users that the entry lists, which is
empty where it lists none. An option that starts with another character, and
the null string, raise `SYNTAX 40.1`. The group with the number `0` is named
`root` on Linux. A `group` that is the null string raises
`SYNTAX 40.1` too.

```rexx
say SysGetgrnam('root', 'n') SysGetgrnam('root', 'g') '['SysGetgrnam('root', 'p')']' SysGetgrnam('root', 'm')~class~id
call try "SysGetgrnam('root', 'x')"
call try "SysGetgrnam('root', '')"
call try "SysGetgrnam('', 'n')"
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
40.1
40.1
```

## Deviations

r[rxunixsys.sysgetgrnam.deviation.88]
A group that does not exist raises `SYNTAX 40.1`, where ooRexx crashes
(Deviation 88).

```rexx
call try "SysGetgrnam('c1zqnogroup', 'n')"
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
