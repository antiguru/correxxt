---
element: "SysGetpwnam"
kind: function
syntax: "SysGetpwnam(user, option)"
rexxref: "Unix extensions > User and Group Functions"
---

# SysGetpwnam

SysGetpwnam answers a field of the entry of a user found by name. What every
function of [the rxunixsys library](index.md) shares holds here too. The lookup
sets [the error number](r:rxunixsys.index.errno) to `0` before it looks, so that
`SysGeterrno()` answers `0` after it whether the user was found or not.

## The result

r[rxunixsys.sysgetpwnam.answer]
`SysGetpwnam(user, option)` answers one field of the entry of the user named
`user`. `option` names the field by its first character in either case: `N`
the name, `U` the number, `G` the number of the primary group, `R` the real
name or comment, `D` the home directory, `S` the login shell and `P` the
password, which is the null string. A number is written as a whole number. The
answer is the null string where there is no such user. An option that starts
with another character raises `SYNTAX 40.1` where the user exists; the null
string raises it whether the user exists or not. A `user` that is the null string raises `SYNTAX
40.1` too. The user with the number `0` is named `root` on a system that has the
user at all.

```rexx
say SysGetpwnam('root', 'n') SysGetpwnam('root', 'u') SysGetpwnam('root', 'g')
say (SysGetpwnam('root', 'd') <> '') (SysGetpwnam('root', 's') <> '') '['SysGetpwnam('root', 'p')']'
say '['SysGetpwnam('c1zqnouser', 'n')']' SysGeterrno() '['SysGetpwnam('c1zqnouser', 'x')']'
call try "SysGetpwnam('root', 'x')"
call try "SysGetpwnam('root', '')"
call try "SysGetpwnam('', 'n')"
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
root 0 0
1 1 []
[] 0 []
40.1
40.1
40.1
```
