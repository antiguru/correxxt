---
element: "SysGethostname"
kind: function
syntax: "SysGethostname()"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGethostname

SysGethostname answers the name of the host. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgethostname.answer]
`SysGethostname()` answers the name of the host, which is not the null
string and is what [`SysUname('N')`](sysuname.md) answers.

```rexx
say (SysUname('n') == SysGethostname()) (length(SysGethostname()) > 0)
::requires 'rxunixsys' library
```

```output
1 1
```
