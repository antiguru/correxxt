# Where next

You have seen most of the language. What remains is its library, and the ways in which a program
reaches the system around it. The specification describes both, and most of its examples are whole
programs that you can paste into the playground. It has the same editor without a lesson, and its
*Copy link* button makes a link that brings your program to someone else.

A browser keeps some of Rexx out of reach. Clauses that are only a string are *commands* for the
system, such as `"ls"`, and there is no system here to run them. The same goes for sockets, for
libraries written in C, and for files that outlast the program. An installed correxxt has all of
these, and its README says how to install it.

This last program has no task. It says what is running it, and then it is yours.

```program
say "This is" .rexxinfo~languageLevel "of the language."
say "Numbers start with" digits() "digits."
```

```output
This is 6.07 of the language.
Numbers start with 9 digits.
```

```settings
spec: introduction.html
```
