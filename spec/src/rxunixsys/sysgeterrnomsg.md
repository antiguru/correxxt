---
element: "SysGeterrnomsg"
kind: function
syntax: "SysGeterrnomsg(number)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysGeterrnomsg

SysGeterrnomsg answers the text of an error number. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.sysgeterrnomsg.answer]
`SysGeterrnomsg(number)` takes the number as a [whole
number](r:rxunixsys.index.whole) and answers a string that is not null for every
number, `0` and a number that no error has included: the system's description
of the error, as C's `strerror` gives it at run time, so that two numbers of
different errors answer different strings. The wording is that of the platform
and is not specified (see [the rule on error messages](r:conv.error.text)), and
the example looks only at whether strings are alike.

```rexx
say (SysGeterrnomsg(0) \== '') (SysGeterrnomsg(2147483647) \== '') (SysGeterrnomsg(1000) \== '')
do n over .array~of(1, 2, 13, 17, 20, 21, 22, 39)
  do m over .array~of(1, 2, 13, 17, 20, 21, 22, 39)
    if n \= m, SysGeterrnomsg(n) == SysGeterrnomsg(m) then say 'alike' n m
  end
end
say 'checked'
::requires 'rxunixsys' library
```

```output
1 1 1
checked
```
