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
`SysCrypt(text, setting)` answers the hash of `text` that the function
`crypt_r` of the system's crypt library makes with `setting`. The start of
`setting` names the method and the salt: two characters for the traditional
method, or a prefix such as `$6$` with a salt after it. The hash begins with
them, so it is itself a setting, and a text has the hash `h` when
`SysCrypt(text, h)` is `h` again. Which methods there are, and how much of the
text a method reads, is the library's choice: the traditional one reads eight
characters. Both arguments are read as far as their first null character, and
one that is then the null string raises `SYNTAX 40.21`. The other activities of
the program run while a hash is made.

```rexx
h = SysCrypt('abc', '$6$salt$')
say h
say (SysCrypt('abc', h) == h) (SysCrypt('abd', h) == h)
say SysCrypt('abc', 'ab')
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
$6$salt$i1etou/cjGIhaFRAAe9Ovyu8VW7eoR4C1h8EpVn8PpPcvBVwfsaYgJRGnPhBZyT5Z3JenrlmY/p02tjS7Gl0w/
1 0
abFZSxKKdq5s6
1
40.21 SYSCRYPT 1
40.21 SYSCRYPT 2
```

> An ooRexx built without a crypt library has no SysCrypt, so the check against
> ooRexx leaves the examples of this page out. An ooRexx r14230 with one answers
> as shown.

r[rxunixsys.syscrypt.refused]
Where the library makes no hash with `setting`, or none of `text`, the answer is
the string that it gives instead, which starts with `*` and never equals
`setting`, or the null string where it gives none. The call has then failed, and
[SysGeterrno](sysgeterrno.md) answers why: `22` for a setting that is none.

```rexx
bad = SysCrypt('abc', '!!')
say SysGeterrno() (bad == '' | bad~startsWith('*'))
say (SysCrypt('abc', '*0') == '*0')
::requires 'rxunixsys' library
```

```output no-oracle
22 1
0
```

r[rxunixsys.syscrypt.library]
The crypt library is loaded by the first call of SysCrypt, and no other function
needs it. On a system without the library a call raises `SYNTAX 43.1`, as it
does on an ooRexx that was built without one. macOS has no `crypt_r`, and
`rxunixsys` has no SysCrypt there.
