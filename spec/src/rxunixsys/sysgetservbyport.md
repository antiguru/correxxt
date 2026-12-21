---
element: "SysGetservbyport"
kind: function
syntax: "SysGetservbyport(port, protocol, option)"
rexxref: "Unix extensions > Name Lookup Functions"
---

# SysGetservbyport

SysGetservbyport answers a field of the entry of a network service found by
port. What every function of [the rxunixsys library](index.md) shares holds here
too. The lookup sets [the error number](r:rxunixsys.index.errno) to `0` before
it looks.

## The result

r[rxunixsys.sysgetservbyport.answer]
`SysGetservbyport(port, protocol, option)` answers one field of the entry of
a network service in the database of services, found by its port number, a
[whole number](r:rxunixsys.index.whole), for a protocol such as `tcp` or `udp`.
`option` names the field by its first character in either case: `N` the
official name, `P` the port and `A` the aliases, an `Array`. The answer is the
null string where there is no such service, whatever `option` is; a service
that is found and an option that starts with another character raise `SYNTAX
40.1`. A `protocol` that is the null string raises `SYNTAX 40.1`. The three
arguments are all required. A port outside `1` to `65534` raises `SYNTAX 40.1` too.

```rexx
say '['SysGetservbyport(65000, 'c1zqnoproto', 'n')']' SysGeterrno()
call try "SysGetservbyport(0, 'tcp', 'n')"
call try "SysGetservbyport(65535, 'tcp', 'n')"
call try "SysGetservbyport(-1, 'tcp', 'n')"
call try "SysGetservbyport(80, '', 'n')"
call try "SysGetservbyport(80, 'tcp')"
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
[] 0
40.1
40.1
40.1
40.1
88.901
```
