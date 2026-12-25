---
element: "SysGetpwuid"
kind: function
syntax: "SysGetpwuid(uid, option)"
rexxref: "Unix extensions > User and Group Functions"
---

# SysGetpwuid

SysGetpwuid answers a field of the entry of a user found by number. What every
function of [the rxunixsys library](index.md) shares holds here too. The lookup
sets [the error number](r:rxunixsys.index.errno) to `0` before it looks.

## The result

r[rxunixsys.sysgetpwuid.answer]
`SysGetpwuid(uid, option)` answers one field of the entry of the user with
the number `uid`, a [whole number](r:rxunixsys.index.whole). `option` names the field by its first character in either case: `N`
the name, `U` the number, `G` the number of the primary group, `R` the real
name or comment, `D` the home directory, `S` the login shell and `P` the
password, which is the null string. A number is written as a whole number. The
answer is the null string where there is no such user. An option that starts
with another character raises `SYNTAX 40.1` where the user exists; the null
string raises it whether the user exists or not.

```rexx
say SysGetpwuid(0, 'n') SysGetpwuid(0, 'Name') SysGetpwuid(0, 'u') SysGetpwuid(0, 'G')
say '['SysGetpwuid(2000000000, 'n')']' SysGeterrno() '['SysGetpwuid(2000000000, 'x')']'
call try "SysGetpwuid(0, 'x')"
call try "SysGetpwuid(0, '')"
call try "SysGetpwuid('x', 'n')"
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
root root 0 0
[] 0 []
40.1
40.1
88.907
```
