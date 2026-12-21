---
element: "SysGettid"
kind: function
syntax: "SysGettid()"
rexxref: "Unix extensions > Process Functions"
---

# SysGettid

SysGettid answers the number of the calling thread. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgettid.answer]
`SysGettid()` answers the number of the thread that makes the call, written
as digits with no sign. The number can have more digits than `NUMERIC DIGITS`
allows a whole number to have, so it is a string of digits and not always a
whole number.

```rexx
say (verify(SysGettid(), '0123456789') == 0) (SysGettid() \== '')
::requires 'rxunixsys' library
```

```output
1 1
```
