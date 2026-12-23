---
element: "SysGetservbyname"
kind: function
syntax: "SysGetservbyname(name, protocol, option)"
rexxref: "Unix extensions > Name Lookup Functions"
---

# SysGetservbyname

SysGetservbyname answers a field of the entry of a network service found by
name. What every function of [the rxunixsys library](index.md) shares holds here
too. The lookup sets [the error number](r:rxunixsys.index.errno) to `0` before
it looks.

## The result

r[rxunixsys.sysgetservbyname.answer]
`SysGetservbyname(name, protocol, option)` answers one field of the entry of
a network service in the database of services, found by its name or one of its
aliases, for a protocol such as `tcp` or `udp`. `option` names the field by its first character in either case: `N` the
official name, `P` the port and `A` the aliases, an `Array`. The answer is the
null string where there is no such service, whatever `option` is; a service
that is found and an option that starts with another character raise `SYNTAX
40.1`. A `protocol` that is the null string raises `SYNTAX 40.1`. The three
arguments are all required. A `name` that
is the null string raises `SYNTAX 40.1` too.

```rexx
say '['SysGetservbyname('c1zqnosvc', 'tcp', 'p')']' SysGeterrno() '['SysGetservbyname('c1zqnosvc', 'tcp', 'x')']'
say '['SysGetservbyname('c1zqnosvc', 'c1zqnoproto', 'n')']'
call try "SysGetservbyname('', 'tcp', 'p')"
call try "SysGetservbyname('c1zqnosvc', '', 'p')"
call try "SysGetservbyname('c1zqnosvc', 'tcp')"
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
[] 0 []
[]
40.1
40.1
88.901
```
