---
element: "SysSetpgrp"
kind: function
syntax: "SysSetpgrp()"
rexxref: "Unix extensions > Process Functions"
---

# SysSetpgrp

SysSetpgrp makes the process the leader of a process group of its own. What
every function of [the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssetpgrp.answer]
`SysSetpgrp()` makes the process the leader of a new process group, whose
number is the number of the process, in the session it is in, and answers `0`,
or `-1` with the error `1` for a process that leads its session. The call
changes the process that runs the program, so a test shows it in a process of
its own.
