---
element: QUALIFY
kind: builtin
syntax: "QUALIFY(name)"
ansi: "9.7.7"
rexxref: "Functions > Built-in Functions > QUALIFY"
---

# QUALIFY

QUALIFY answers the full name of a file: the name made absolute, with the
current directory put in front of a relative one and the parts of the path
that go nowhere taken out. It looks at no file, so the file need not exist.
The rules here are those of a Unix-like system, where a name is
separated into its components by slashes; the names of other platforms are
not specified.

> **Note.** The result of a relative name depends on the current directory. The
> examples build their expected value from the current directory, which the
> DIRECTORY builtin answers when it has no argument, and name no directory.

## Arguments

r[bif.qualify.args]
`name` is a [string](r:conv.string.null), the name of a file or directory.
QUALIFY is not a [String method](r:class.string.builtins). It takes one
argument, by the [call rules](r:bif.index.call.count): a call with none raises
`SYNTAX 40.3`, and a call with a second one raises `SYNTAX 40.4`. A name that
is not a string is used by its string value.

```rexx
signal on syntax name a
say qualify()
a: say condition('o')~code
signal on syntax name b
say qualify('x', 'y')
b: say condition('o')~code
signal on syntax name c
say 'x'~qualify
c: say condition('o')~code
signal off syntax
p = directory() || '/'
say (qualify(12) == p || '12')
```

```output
40.3
40.4
97.1
1
```

> **Note.** The ANSI draft (9.7.7) takes `name` as an optional argument; ooRexx
> requires it, and so does this rule.

## The result

r[bif.qualify.relative]
A name that does not begin with a slash or with `~` is relative to the
current directory: QUALIFY answers the current directory, a slash and the
name. The name is not looked up, so the answer is the same whether or not
the file exists, and QUALIFY creates nothing. A name with a blank in it, or
one that is a number, is a name like any other, and so is one that has a `~`
anywhere but first. What QUALIFY answers for a name that begins with `~` is
not specified, but it is not relative: the example shows that the answer is
not the current directory and the name.

```rexx
p = directory() || '/'
say (qualify('spec-qualify-none.tmp') == p || 'spec-qualify-none.tmp')
say (qualify('a b/c d') == p || 'a b/c d')
say (qualify('.a') == p || '.a') (qualify('a.') == p || 'a.') (qualify('..a') == p || '..a')
say stream('spec-qualify-none.tmp', 'c', 'query exists') == ''
say (qualify('a/~') == p || 'a/~') (qualify('./~') == p || '~')
say (qualify('~') \== p || '~') (qualify('~/x') \== p || '~/x')
```

```output
1
1
1 1 1
1
1 1
1 1
```

r[bif.qualify.absolute]
A name that begins with a slash is absolute, and QUALIFY answers it with the
changes of [the next rule](r:bif.qualify.normal) and no more: the current
directory plays no part.

```rexx
say qualify('/spec-qualify/x') qualify('/') qualify('/spec-qualify/x y')
```

```output
/spec-qualify/x / /spec-qualify/x y
```

r[bif.qualify.normal]
The answer is cleaned up. A run of slashes is one slash. A component that is
a single period is dropped. A slash at the end of the name stays, since the
name then names a directory: `file/` is not the file `file`. A
component of two periods, and the component before it, are dropped
together; at the root there is no component to drop, and the double period
goes alone. The root is the answer `/` when nothing else is left, and a
component of three or more periods, or of periods and other characters, is
a name.

```rexx
p = directory() || '/'
say qualify('/a//b///c') qualify('/a/./b/.') qualify('/a/b/') qualify('/a/b//')
say qualify('/a/b/../c') qualify('/a/b/c/../..') qualify('/a/..') qualify('/..') qualify('/../../a')
say qualify('//') qualify('/./') qualify('///a')
say qualify('/a/.../b') qualify('/a/..b/c') qualify('/a/.b/c/../d')
say qualify('/a//..') qualify('/a//../b') qualify('/a/.b/../c') qualify('/a/b//.//../c')
say (qualify('x//y') == p || 'x/y') (qualify('./x/') == p || 'x/') (qualify('x/..') == directory())
say (qualify('.') == directory()) (qualify('./') == p) (qualify('x/../y') == p || 'y')
```

```output
/a/b/c /a/b /a/b/ /a/b/
/a/c /a / / /a
/ / /a
/a/.../b /a/..b/c /a/.b/d
/ /b /a/c /a/c
1 1 1
1 1 1
```

r[bif.qualify.windows]
On Windows the answer spells each slash as a backslash, also in the name of a
server, so that `qualify('//a/../b')` is `\\a\..\b`, where `\\a\..` is
the server and its share, which no `..` goes above. The drive letter is in
upper case, and the dots and blanks at the end of the last part go, so that
`qualify('c:\a\b.txt.')` is `C:\a\b.txt`. A name relative to another drive,
as `D:b`, is relative to that drive's own directory where the environment
variable `=D:` names one, and else to its root. A name in the form `\\?\` or
`\\.\` is only spelled. The name of a device is the device's name alone,
without the dots, blanks and colons after it. These are `NUL`, in every
directory, so that `C:\a\NUL` gives `NUL`, and `CON`, `PRN`, `AUX`, `CONIN$`,
`CONOUT$`, `COM1` to `COM9` and `LPT1` to `LPT9` with no directory before them,
so that `C:\a\COM1` is the name of a file. Each part that names an entry that
exists, up to the first that doesn't, is spelled as its directory stores it,
so that `qualify('SUB/B.TXT')` gives `Sub\b.txt` after the current directory
where the directory holds `Sub\b.txt`, and a short name such as `ALONGF~1.TXT`
gives the long name. A `~` at the start of the name is a character of
the name, so that `qualify('~')` is the current directory, a backslash and
`~`.

r[bif.qualify.null]
A name that is the null string has no full name: QUALIFY answers the null
string for it. A name of blanks is a name.

```rexx
p = directory() || '/'
say '[' || qualify('') || ']' '[' || qualify(copies('x', 0)) || ']'
say (qualify(' ') == p || ' ') (qualify('  ') == p || '  ')
```

```output
[] []
1 1
```
