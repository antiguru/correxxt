---
element: "SysChmod"
kind: function
syntax: "SysChmod(file, mode)"
rexxref: "Unix extensions > File and File System Functions"
---

# SysChmod

SysChmod sets the permissions of a file. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.syschmod.answer]
`SysChmod(file, mode)` sets the permissions of the file `file`, following a
symbolic link, and answers `0`, or `-1` with the error `2` for a name that does
not exist. `mode` is a string of nine characters, three for the owner, three for
the group and three for others, each triple of `r`, `w` and `x` in this order,
with `-` for a bit that is not set. The third character of a triple may also be
`s` (set the bit and the bit of the special permission), `S` (the special
permission alone) or, in the last triple, `t` and `T` in the same way: the
set-user-ID, set-group-ID and sticky bits. A string of another length, a
character that is not allowed in its place, and the null string raise `SYNTAX
40.1`; so does a number, as `493` or `0755`, which is not a mode here.

```rexx
call lineout 'c1zqf1', 'x'
call lineout 'c1zqf1'
call try 'rwxrwxrwx'
call try '---------'
call try 'rw-r-----'
call try 'r-xr-xr-x'
call try 'rwsrwsrwt'
call try 'rwSrwSrwT'
call try 'rws------'
call try '--------t'
call try 'RWXRWXRWX'
call try 'rw-r--r-- '
call try '-rwxr-xr-x'
call try 'rwxrwxrw'
call try 'rwxrwxrwa'
call try 'rwxrwxrwX'
call try '755'
call try ''
say SysChmod('c1zqnone', 'rw-rw-rw-') SysGeterrno()
call SysChmod 'c1zqf1', 'rw-rw-rw-'
call SysFileDelete 'c1zqf1'
exit
try:
  signal on syntax name e
  say '['arg(1)']' SysChmod('c1zqf1', arg(1)) SysStat('c1zqf1', 'p')
  return
e: say '['arg(1)']' condition('o')~code
  return
::requires 'rxunixsys' library
```

```output
[rwxrwxrwx] 0 -rwxrwxrwx
[---------] 0 ----------
[rw-r-----] 0 -rw-r-----
[r-xr-xr-x] 0 -r-xr-xr-x
[rwsrwsrwt] 0 -rwsrwsrwt
[rwSrwSrwT] 0 -rwSrwSrwT
[rws------] 0 -rws------
[--------t] 0 ---------t
[RWXRWXRWX] 40.1
[rw-r--r-- ] 40.1
[-rwxr-xr-x] 40.1
[rwxrwxrw] 40.1
[rwxrwxrwa] 40.1
[rwxrwxrwX] 40.1
[755] 40.1
[] 40.1
-1 2
```
