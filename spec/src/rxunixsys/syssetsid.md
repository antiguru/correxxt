---
element: "SysSetsid"
kind: function
syntax: "SysSetsid()"
rexxref: "Unix extensions > Process Functions"
---

# SysSetsid

SysSetsid makes the process the leader of a new session. What every function of
[the rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syssetsid.answer]
`SysSetsid()` makes the process the leader of a new session and of a new
process group, whose numbers are the number of the process, and answers the
number of the new session. It answers `-1` with the error `1` for a process
that already leads its process group, as it does after a first call. The call
changes the process that runs the program, so a test shows it in a process of
its own.
