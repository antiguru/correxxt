---
element: "SysGettzname2"
kind: function
syntax: "SysGettzname2()"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGettzname2

SysGettzname2 answers the abbreviation of the daylight saving time of the time
zone. What every function of [the rxunixsys library](index.md) shares holds here
too.

## The result

r[rxunixsys.sysgettzname2.answer]
`SysGettzname2()` answers the abbreviation of the name of the time zone of the
program for daylight saving time: the one of the latest daylight saving time
that the zone has had, so `JDT` for `Asia/Tokyo`, or what
[SysGettzname1](sysgettzname1.md) answers where the zone never had any. The
zone is the one the environment variable `TZ` names at the time of the call, or
the local zone of the system where it has none, and a call reads the variable
again.

```rexx
call value 'TZ', 'Asia/Tokyo', 'ENVIRONMENT'
say SysGettzname1() SysGettzname2()
::requires 'rxunixsys' library
```

```output
JST JDT
```

```rexx
call value 'TZ', 'EST5EDT', 'ENVIRONMENT'
say SysGettzname2()
call value 'TZ', 'UTC', 'ENVIRONMENT'
say SysGettzname2()
call value 'TZ', 'XYZ-3', 'ENVIRONMENT'
say SysGettzname2() (SysGettzname2() == SysGettzname1())
::requires 'rxunixsys' library
```

```output
EDT
UTC
XYZ 1
```
