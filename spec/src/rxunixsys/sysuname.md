---
element: "SysUname"
kind: function
syntax: "SysUname([option])"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysUname

SysUname answers an item of the name of the system. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysuname.answer]
`SysUname([option])` answers one item of the name of the system: `S` the
name of the operating system, `N` the name of the host, `R` its release, `V` its
version and `M` the type of the machine. `option` is read by its first character
in either case, and is `S` where omitted, so that `SysUname()` answers `Linux`
on Linux. An option that starts with another character, and the null string,
raise `SYNTAX 40.1`.

```rexx
say SysUname() SysUname('s') SysUname('system') SysUname('SYSTEM')
say (length(SysUname('n')) > 0) (SysUname('n') == SysUname('Node'))
say (length(SysUname('r')) > 0) (length(SysUname('Release')) > 0) (length(SysUname('v')) > 0) (length(SysUname('m')) > 0)
say (SysUname('r') == SysUname('R')) (SysUname('m') == SysUname('MACHINE'))
call try "SysUname('x')"
call try "SysUname('')"
call try "SysUname('s', 'x')"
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
Linux Linux Linux Linux
1 1
1 1 1 1
1 1
40.1
40.1
88.922
```
