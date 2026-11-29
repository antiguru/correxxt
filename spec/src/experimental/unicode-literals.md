---
element: "UNICODE_LITERALS"
kind: concept
---

# UNICODE_LITERALS

This page specifies an experimental feature, enabled by `::OPTIONS EXPERIMENTAL
UNICODE_LITERALS` as [the chapter](r:exp.index.option) says. It adds a third
kind of literal string beside the [hexadecimal and binary
strings](r:lex.literals.hex), written as codepoints. Strings stay strings of
bytes, and no builtin counts anything but bytes. Issue #1196 tracks the
feature.

## The literal

r[exp.unicode-literals.value]
In a package that enables the feature, a string with `u` or `U` directly after
the closing quote mark is a codepoint string, where the same text without the
feature is a string joined by abuttal to a symbol. Its text is codepoints
separated by blanks or horizontal tabs. Each group of one to six hexadecimal
digits is one codepoint, and the value is the UTF-8 encoding of the codepoints
in turn, so that `"41 1F3B7"U` is the five bytes of `A` and `1F3B7`. The null
string is the codepoint string with no group. A group is a number and not a run
of bytes, so [the even-digit rule of the hexadecimal
string](r:lex.literals.hex) does not apply to it, and leading zeros count as
digits up to the sixth.

```rexx
say c2x("1F3B7"U)
say c2x("41 E4  1F3B7"U)
say c2x('e4'u) c2x("10FFFF"U) c2x("00041"U) c2x("D7FF E000"U)
say length(""U) length('1F3B7'U)
::options experimental unicode_literals
```

```output
F09F8EB7
41C3A4F09F8EB7
C3A4 F48FBFBF 41 ED9FBFEE8080
0 4
```

r[exp.unicode-literals.suffix]
The `U` is the suffix of a codepoint string under the same rule as the suffix
of a hexadecimal or binary string, [the rule for what may follow
it](r:lex.literals.suffix): a symbol character after it, a blank before it or
a comment between it and the string make it a symbol, and the quoted text is a
plain string.

```rexx
U.x = 'q'; Ux = 'r'
say "41"U.x "41"Ux "41" U
say "41"/**/U
::options experimental unicode_literals
```

```output
41q 41r 41 U
41U
```

r[exp.unicode-literals.default]
A package that does not enable the feature reads `"41"U` as it always did: a
string and the symbol `U`, joined with no blank between them.

```rexx
say "41"U
U = 7
say "41"U
```

```output
41U
417
```

## Faults

r[exp.unicode-literals.blank]
A blank or tab at the start or the end of a codepoint string raises `SYNTAX
15.1`, and a character that is neither a hexadecimal digit, a blank nor a tab
raises `SYNTAX 15.3`, as for [a hexadecimal string](r:lex.literals.hex.blank).
The secondary messages of 15.1 and 15.3 name a hexadecimal string, as for an
X literal. A blank or tab at an edge is found before a character that is no
digit, as [the digit order rule](r:lex.literals.digit.order) orders those two.
Which of 15.3 and 15.0 is raised for a string with both faults is not
specified. Both are found when the program is read.

```rexx
call try ' 41'
call try '41 '
call try '4G'
call try ' 4G'
call try '41 4G'
exit
try:
  signal on syntax name e
  interpret 'say c2x("' || arg(1) || '"U)'
  return
e: say '"'arg(1)'"' condition('o')~code
  return
::options experimental unicode_literals
```

```output
" 41" 15.1
"41 " 15.1
"4G" 15.3
" 4G" 15.1
"41 4G" 15.3
```

r[exp.unicode-literals.range]
A group of more than six digits, a codepoint above `10FFFF`, and a codepoint
from `D800` to `DFFF`, which are surrogates and have no UTF-8 encoding, raise
`SYNTAX 15`, which has no subcode, so its code is `15.0`. A group of more than
six digits is a fault even when its leading digits are zeros. The error is found
when the program is read.

```rexx
call try '1234567'
call try '0000041'
call try '110000'
call try '10FFFF'
call try 'D800'
call try 'DFFF'
call try 'D7FF'
call try 'E000'
call try '41 110000'
exit
try:
  signal on syntax name e
  interpret 'x = "' || arg(1) || '"U'
  say arg(1) '=> ok'
  return
e: say arg(1) '=>' condition('o')~code
  return
::options experimental unicode_literals
```

```output
1234567 => 15.0
0000041 => 15.0
110000 => 15.0
10FFFF => ok
D800 => 15.0
DFFF => 15.0
D7FF => ok
E000 => ok
41 110000 => 15.0
```
