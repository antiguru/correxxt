---
element: "SysWordexp"
kind: function
syntax: "SysWordexp(text)"
rexxref: "Unix extensions > Miscellaneous Functions"
---

# SysWordexp

SysWordexp splits a list of words as a shell does. What every function of [the
rxunixsys library](index.md) shares holds here too.

## The result

r[rxunixsys.syswordexp.answer]
`SysWordexp(text)` answers an `Array` of the words of `text`, in their order.
Words are separated by spaces and tabs that are not quoted. Single and double
quotes and a backslash quote what follows them and are removed, and a quoted
word that is empty is kept as an empty word. Inside double quotes, `$name` and
`${name}` are replaced by the value of the environment variable `name`, the null
string where it has none, and the value stays part of the word. A text of only
spaces and tabs answers an empty `Array`, and the null string raises `SYNTAX
40.1`. Any other shell syntax, such as command substitution, a `$` outside
quotes, a pattern such as `*`, a tilde or an unmatched quote, raises `SYNTAX
40.1` for the whole call; ooRexx expands it as a shell does (Deviation 90).

```rexx
call value 'C1ZQV', 'val', 'ENVIRONMENT'
call show "SysWordexp('a b  c')"
call show "SysWordexp('a ""b c"" ''d e'' f\ g')"
call show "SysWordexp('""""')"
call show "SysWordexp('   ')"
call show "SysWordexp('""$C1ZQV"" ""${C1ZQV}x"" ""$C1ZQNONE""')"
call show "SysWordexp('')"
exit
show:
  signal on syntax name e
  interpret 'r =' arg(1)
  say r~items '['r~makeString('l', '|')']'
  return
e: say condition('o')~code
  return
::requires 'rxunixsys' library
```

```output
3 [a|b|c]
4 [a|b c|d e|f g]
1 []
0 []
3 [val|valx|]
40.1
```
