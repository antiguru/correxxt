---
element: "SysCrypt"
kind: function
syntax: "SysCrypt(text, setting)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysCrypt

SysCrypt makes the one-way hash of a password that a Unix-like system stores in
place of the password. What every function of [the rxunixsys
library](index.md) shares holds here too.

## The result

r[rxunixsys.syscrypt.answer]
`SysCrypt(text, setting)` answers the hash of `text` that the system's function
`crypt_r` makes with `setting`. The start of `setting` names the method and the
salt: two characters for the traditional method, or a prefix such as `$6$` with
a salt after it. The hash begins with them, so it is itself a setting, and a
text has the hash `h` when `SysCrypt(text, h)` is `h` again. Which methods there
are, and how much of the text a method reads, is the system's choice: the
traditional one reads eight characters. Both arguments are read as far as their
first null character, and one that is then the null string raises `SYNTAX
40.21`. The other activities of the program run while a hash is made, and a
signal that asks for a HALT meanwhile is taken at the end of the clause.

```rexx
h = SysCrypt('abc', 'ab')
say h
say (SysCrypt('abc', h) == h) (SysCrypt('abd', h) == h)
say (SysCrypt('abcdefgh', 'ab') == SysCrypt('abcdefghi', 'ab'))
call null '', 'ab'
call null 'abc', '00'x
exit
null:
  signal on syntax name e
  say SysCrypt(arg(1), arg(2))
  return
e: say condition('o')~code condition('o')~additional~makeString('l', ' ')
  return
::requires 'rxunixsys' library
```

```output no-oracle
abFZSxKKdq5s6
1 0
1
40.21 SYSCRYPT 1
40.21 SYSCRYPT 2
```

> An ooRexx built without a crypt library has no SysCrypt, so the check against
> ooRexx leaves this example out. An ooRexx r14230 with one answers as shown.

r[rxunixsys.syscrypt.refused]
Where the system makes no hash with `setting`, or none of `text`, the answer is
the string that it gives instead, which starts with `*` and never equals
`setting`, or the null string where it gives none. The call has then failed, and
[SysGeterrno](sysgeterrno.md) answers why: `22` for a setting that is none.

r[rxunixsys.syscrypt.library]
`crypt_r` is in the system's crypt library, which the first call of SysCrypt
loads and no other function needs. On a system without the library every call
raises `SYNTAX 43.1`, whatever its arguments, as it does on an ooRexx that was
built without one. The name stays registered there, so `RxFuncQuery('SysCrypt')`
answers 0. macOS has
`crypt` in place of `crypt_r`, and SysCrypt calls that: it knows the traditional
method, so a format such as SHA-512 (`$6$`) does not work there. Such a setting is
no error: its first two characters are taken as the salt of a traditional hash.
