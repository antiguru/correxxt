---
element: "SysGetpgrp"
kind: function
syntax: "SysGetpgrp()"
rexxref: "Unix extensions > Process Functions"
---

# SysGetpgrp

SysGetpgrp answers the number of the process group of the process. What every
function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgetpgrp.answer]
`SysGetpgrp()` answers the number of the process group of the process, a
whole number greater than `0`, which is what [SysGetpgid](sysgetpgid.md)
answers for the process itself.

```rexx
say datatype(SysGetpgrp(), 'W') (SysGetpgrp() > 0) (SysGetpgrp() == SysGetpgid(0))
::requires 'rxunixsys' library
```

```output
1 1 1
```
