---
element: "SysGettzname1"
kind: function
syntax: "SysGettzname1()"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGettzname1

SysGettzname1 answers the abbreviation of the standard time of the time zone.
What every function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgettzname1.answer]
`SysGettzname1()` answers the abbreviation of the name of the time zone of
the program for standard time. The zone is the one the environment variable `TZ` names at the time of the
call, or the local zone of the system where it has none, and a call reads the
variable again.

```rexx
call value 'TZ', 'EST5EDT', 'ENVIRONMENT'
say SysGettzname1()
call value 'TZ', 'UTC', 'ENVIRONMENT'
say SysGettzname1()
call value 'TZ', 'XYZ-3', 'ENVIRONMENT'
say SysGettzname1() (length(SysGettzname1()) > 0)
::requires 'rxunixsys' library
```

```output
EST
UTC
XYZ 1
```
