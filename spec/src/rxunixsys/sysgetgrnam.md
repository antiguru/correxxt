---
element: "SysGetgrnam"
kind: function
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
empty where it lists none. The answer is the null string where there is no such
group. An option that starts with another character raises `SYNTAX 40.1` where
the group exists; the null string raises it whether the group exists or not.
The group with the number `0` is named `root` on Linux. A `group` that is the null string raises
`SYNTAX 40.1` too.

```rexx
say SysGetgrnam('root', 'n') SysGetgrnam('root', 'g') '['SysGetgrnam('root', 'p')']' SysGetgrnam('root', 'm')~class~id
say '['SysGetgrnam('c1zqnogroup', 'n')']' '['SysGetgrnam('c1zqnogroup', 'x')']' SysGeterrno()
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
[] [] 0
40.1
40.1
40.1
```

