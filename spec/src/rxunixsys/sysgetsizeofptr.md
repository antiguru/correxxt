---
element: "SysGetsizeofptr"
kind: function
syntax: "SysGetsizeofptr()"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGetsizeofptr

SysGetsizeofptr answers the size of a pointer. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetsizeofptr.answer]
`SysGetsizeofptr()` answers the size of a pointer in bits, `32` or `64`. The
interpreters answer `64` on a 64-bit system.

```rexx
say (SysGetsizeofptr() == 32) | (SysGetsizeofptr() == 64)
::requires 'rxunixsys' library
```

```output
1
```
