---
element: "Macrospace"
kind: concept
deviations: [86, 309, 310, 317]
rexxref: "Rexx Utilities (RexxUtil) > SysAddRexxMacro; Rexx Utilities (RexxUtil) > SysDropRexxMacro; Rexx Utilities (RexxUtil) > SysQueryRexxMacro; Rexx Utilities (RexxUtil) > SysReorderRexxMacro"
---

# The macrospace

The macrospace is a table of named routines that the interpreter's service
keeps for every program that uses it. A program puts a routine into it with
[SysAddRexxMacro](sysaddrexxmacro.md), and a program calls the routine by its
name, as it calls any other routine that it does not define itself. A routine
of the table is a macro. This page says what a macro is and how it runs; the
pages of the functions that work on the table say how each one is called and
what it answers:

* [SysAddRexxMacro](sysaddrexxmacro.md),
  [SysDropRexxMacro](sysdroprexxmacro.md),
  [SysQueryRexxMacro](sysqueryrexxmacro.md) and
  [SysReorderRexxMacro](sysreorderrexxmacro.md): putting a macro in, taking it
  out, asking whether it is there, and moving it before or after the files.
* [SysClearRexxMacroSpace](sysclearrexxmacrospace.md),
  [SysSaveRexxMacroSpace](syssaverexxmacrospace.md) and
  [SysLoadRexxMacroSpace](sysloadrexxmacrospace.md): emptying the table, and
  keeping it in a file or bringing it back.

> **Note.** The examples add only macros of their own, whose names start with
> `C4ZQ` (and, to show a point, `LEFT` and the null string), and drop each one
> again, so that a macro that an example leaves does not change what a later
> one finds.

## What a macro is

r[util.macrospace.shared]
A macro belongs to the service and not to the program that added it. It is
found by every program that uses the service, whether that program started
before the macro was added or starts later. It stays until it is dropped,
until the macrospace is cleared, or until the service ends; how long the
service lives is not specified. In the example a program starts another with a
command: the child finds the macro of its parent, adds a macro and drops the
macro of the parent, and the parent, after the child has ended, finds the one
and not the other.

```rexx
call lineout 'c4zqshared.rex', 'return "from the parent" arg(1)'
call lineout 'c4zqshared.rex'
call lineout 'c4zqchild.rex', 'say "child:" SysQueryRexxMacro("C4ZQONE") C4ZQONE("x")'
call lineout 'c4zqchild.rex', 'call SysAddRexxMacro "C4ZQTWO", "c4zqshared.rex", "A"'
call lineout 'c4zqchild.rex', 'call SysDropRexxMacro "C4ZQONE"'
call lineout 'c4zqchild.rex'
say SysAddRexxMacro('C4ZQONE', 'c4zqshared.rex')
address system 'rexx c4zqchild.rex'
say 'parent: [' || SysQueryRexxMacro('C4ZQONE') || '] [' || SysQueryRexxMacro('C4ZQTWO') || ']'
call SysDropRexxMacro 'C4ZQTWO'
call SysFileDelete 'c4zqshared.rex'
call SysFileDelete 'c4zqchild.rex'
```

```output
0
child: B from the parent x
parent: [] [A]
```

r[util.macrospace.deviation.86]
The service prints its own messages (Deviation 86), and the
refusal of its directory is one of them. The service runs detached, in a
session of its own, and is no child of the program that started it. The service keeps its files in a
directory, which the environment variable `REXX_API_DIR` names where it is set and not empty. The directory has to belong to the user
who runs the program and to give no access to anyone else: a directory that
the group or others can use is refused, and no service is started or reached in
it, so that every function that works on the macrospace answers its code for no
service (`1004` for SysAddRexxMacro, `2` for SysDropRexxMacro). The refusal is
reported: a program that is refused writes a line to standard error that says
the service directory is not private to the user. ooRexx does not refuse such
a directory: its calls answer `0`. A directory whose path is too long to hold
the service's socket is refused in the same way, and its line says the service
directory is too long; it is never exchanged for another directory. A directory
that only the user can use is accepted. In the example a program is run with a
directory that the group can write to, and its standard error is read for the
line.

```rexx
call SysMkDir 'c4zqapi'
call SysChmod 'c4zqapi', 'rwxrwxr-x'
call lineout 'c4zqapi.rex', 'say SysAddRexxMacro("C4ZQAPI", "c4zqapi.rex") SysDropRexxMacro("C4ZQAPI")'
call lineout 'c4zqapi.rex'
old = value('REXX_API_DIR', directory() || '/c4zqapi', 'ENVIRONMENT')
address system 'rexx c4zqapi.rex 2>&1' with output stem got.
call value 'REXX_API_DIR', old, 'ENVIRONMENT'
say got.0 (pos('is not private to this user', got.1) > 0) '['word(got.2, 1)']' got.2
call SysFileDelete 'c4zqapi.rex'
call SysRmDir 'c4zqapi'
::requires 'rxunixsys' library
```

```output
2 1 [1004] 1004 2
```

r[util.macrospace.service.deviation.309]
A program that needs the service while none is running starts the service
program, `rxapi` (`rxapi.exe` on Windows), which it looks for in three places
in turn, and runs it from the first place where it is a file that can be run.
The first is the directory of the library that the interpreter is loaded from
on Windows, where an installation keeps its libraries beside its programs, and
elsewhere the `bin` directory beside the library's directory, with the symbolic
links in the library's path resolved, as an installation puts `rxapi` in `bin`
and the libraries in `lib`. The second is the directory of the running program,
and the third is each directory of `PATH` in order. On a Unix-like system a file
in one of these places that cannot be run is passed over, but a service program
that is found and does not start the service is not followed by a later one:
the call answers its code for no service, as when no service program is found
(`1004` for a registration). On Linux and macOS ooRexx does not look in the
directory of the running program (Deviation 309).

r[util.macrospace.service.raised.deviation.310]
On a Unix-like system, a program that runs with rights that whoever started it
lacks, as a set-user-id or set-group-id program or one with file capabilities
does, uses no service: it starts no service program and connects to no service
that is running, so each call that needs the service answers its code for no
service (`1004` for a registration). The service directory, the service that runs in it and
the program that starts one are all its caller's to choose (Deviation 310). The
program's search for external routines, required files and commands is not
changed: it still uses its caller's `PATH`, `REXX_PATH` and current directory,
which a host that runs with raised rights sets itself before it runs a program.
On macOS a program that the system marks as started set-user-id or
set-group-id, but whose real and effective ids are the same, uses a service in
the fixed directory `/tmp/correxxt-` and its user's number, which it takes only
where that directory belongs to the user, is no link and gives no access to
anyone else, so that one another user made first leaves it with no service,
and it starts only the `rxapi` beside its installation's library
directory, with none of its environment: `REXX_API_DIR`, `XDG_RUNTIME_DIR`,
`TMPDIR` and `PATH` are passed over for it.

r[util.macrospace.service.none.deviation.317]
Where no service can be reached, as where none is running and no service
program starts one, or where the service directory is refused, each function of
the macrospace answers as for a macrospace that holds no macro, except
SysAddRexxMacro, which answers `1004`, the code for no service: SysDropRexxMacro
and SysReorderRexxMacro answer `2`, as for a name that is not there,
SysSaveRexxMacroSpace and SysLoadRexxMacroSpace answer `5` and write or add
nothing, SysClearRexxMacroSpace answers `0`, and SysQueryRexxMacro answers the
null string. ooRexx answers `1` for SysAddRexxMacro, SysDropRexxMacro,
SysReorderRexxMacro, SysSaveRexxMacroSpace and SysClearRexxMacroSpace there
(Deviation 317). In the
example a program runs with a service directory that the group can write to,
which is refused, and writes what each function answers.

```rexx
call SysMkDir 'c4zqnone'
call SysChmod 'c4zqnone', 'rwxrwxr-x'
call lineout 'c4zqnone.rex', 'say SysAddRexxMacro("C4ZQNONE", "c4zqnone.rex")' -
  'SysDropRexxMacro("C4ZQNONE") SysReorderRexxMacro("C4ZQNONE", "A")' -
  'SysSaveRexxMacroSpace("c4zqnone.ms") SysLoadRexxMacroSpace("c4zqnone.ms")' -
  'SysClearRexxMacroSpace() "["SysQueryRexxMacro("C4ZQNONE")"]"' -
  '(stream("c4zqnone.ms", "c", "query exists") = "")'
call lineout 'c4zqnone.rex'
old = value('REXX_API_DIR', directory() || '/c4zqnone', 'ENVIRONMENT')
address system 'rexx c4zqnone.rex 2>/dev/null' with output stem got.
call value 'REXX_API_DIR', old, 'ENVIRONMENT'
say got.1
call SysFileDelete 'c4zqnone.rex'
call SysRmDir 'c4zqnone'
::requires 'rxunixsys' library
```

```output
1004 2 2 5 5 0 [] 1
```

r[util.macrospace.names]
The name of a macro is a string, and it is matched without regard to case: a
macro added as `c4zqmn` is found, queried and dropped under `C4ZQMN` and under
any other spelling of the letters, and an add with a name that differs from
the name of a macro only in case replaces that macro. The blanks in a name
count, so that `c4zq b` and `c4zq  b` are two names. The null string is a name
like any other: a macro can be added, queried and dropped under it.

```rexx
call lineout 'c4zqnames.rex', 'return "m"'
call lineout 'c4zqnames.rex'
say SysAddRexxMacro('c4zqmn', 'c4zqnames.rex', 'A')
say SysQueryRexxMacro('C4ZQMN') SysQueryRexxMacro('C4zqMn') '[' || SysQueryRexxMacro(' c4zqmn') || ']'
say SysAddRexxMacro('C4ZQMN', 'c4zqnames.rex', 'B') SysQueryRexxMacro('c4zqmn')
say SysAddRexxMacro('c4zq b', 'c4zqnames.rex')
say SysQueryRexxMacro('C4ZQ B') '[' || SysQueryRexxMacro('c4zq  b') || ']'
say SysDropRexxMacro('c4zq  b') SysDropRexxMacro('C4ZQ B')
say '[' || SysQueryRexxMacro('') || ']' SysAddRexxMacro('', 'c4zqnames.rex', 'A') SysQueryRexxMacro('')
say SysDropRexxMacro('') '[' || SysQueryRexxMacro('') || ']'
say SysDropRexxMacro('C4zqmn') '[' || SysQueryRexxMacro('c4zqmn') || ']'
call SysFileDelete 'c4zqnames.rex'
```

```output
0
A A []
0 B
0
B []
2 0
[] 0 A
0 []
0 []
```

r[util.macrospace.run]
A call of the name of a macro, whether as a function or by CALL, runs the
program that the macro was made from, as a routine of the code that makes the
call. The call passes its arguments the way a call of any routine does:
`arg()` holds their number and an omitted argument is empty. Each call starts
a fresh run, so the variables of the caller are not there and the variables of
an earlier run are gone. A `RETURN` with a value ends the macro with that
value as the answer; a `RETURN` without one, or the end of the program, leaves
the call without an answer, so that a function call raises `SYNTAX 44.1` and a
CALL sets no `RESULT`. An `EXIT` ends only the macro, and the caller goes on:
the value of the `EXIT` is the answer, and an `EXIT` without a value leaves
the call without one. A `SYNTAX` condition that the macro raises is raised in
the caller, with the same code. For `PARSE SOURCE`, the second word is
`FUNCTION` or `SUBROUTINE` as for any routine, and the third is the name as
the call wrote it, whatever case the macro was added in: in capitals for a
name written as a symbol, and as written for a name written as a string. A
macro is run the same way from a routine, from a method and from another
macro, and it can call itself.

```rexx
call lineout 'c4zqrunf.rex', 'parse arg a, b'
call lineout 'c4zqrunf.rex', 'if var("count") then count = count + 1; else count = 1'
call lineout 'c4zqrunf.rex', 'return arg() "[" || a || "][" || b || "] count=" || count || " x=" || symbol("x")'
call lineout 'c4zqrunf.rex'
call lineout 'c4zqsrcf.rex', 'parse source . kind name .; return kind name'
call lineout 'c4zqsrcf.rex'
call lineout 'c4zqnonef.rex', 'say "ran"'
call lineout 'c4zqnonef.rex'
call lineout 'c4zqexitf.rex', 'exit arg(1)'
call lineout 'c4zqexitf.rex'
call lineout 'c4zqexit0f.rex', 'exit'
call lineout 'c4zqexit0f.rex'
call lineout 'c4zqdivf.rex', 'return 1 / 0'
call lineout 'c4zqdivf.rex'
call lineout 'c4zqrecf.rex', 'if arg(1) = 0 then return 0; return arg(1) + C4ZQREC(arg(1) - 1)'
call lineout 'c4zqrecf.rex'
names = .array~of('C4ZQRUN', 'c4zqsrc', 'C4ZQNONE', 'C4ZQEXIT', 'C4ZQEXIT0', 'C4ZQDIV', 'C4ZQREC')
files = .array~of('run', 'src', 'none', 'exit', 'exit0', 'div', 'rec')
do i = 1 to names~items
  call SysAddRexxMacro names[i], 'c4zq' || files[i] || 'f.rex'
end
x = 5
say C4ZQRUN('p', 'q')
say C4ZQRUN()
say C4ZQRUN(, 'z')
call C4ZQRUN 1, 2, 3
say result
say C4ZQSRC()
call C4ZQSRC
say result
say 'c4zqsrc'()
signal on syntax name none
say C4ZQNONE()
none: say condition('o')~code
signal off syntax
drop result
call C4ZQNONE
say symbol('result')
call C4ZQEXIT 7
say 'went on' result
drop result
call C4ZQEXIT0
say 'went on' symbol('result')
signal on syntax name div
say C4ZQDIV()
div: say condition('o')~code
signal off syntax
say C4ZQREC(4)
say fromroutine() .c4zqc~new~go
do n over names
  call SysDropRexxMacro n
end
do f over files
  call SysFileDelete 'c4zq' || f || 'f.rex'
end
exit
fromroutine: return C4ZQRUN('r')
::class c4zqc
::method go
return C4ZQRUN('m')
```

```output
2 [p][q] count=1 x=LIT
0 [][] count=1 x=LIT
2 [][z] count=1 x=LIT
3 [1][2] count=1 x=LIT
FUNCTION C4ZQSRC
SUBROUTINE C4ZQSRC
FUNCTION c4zqsrc
ran
44.1
ran
LIT
went on 7
went on LIT
42.3
10
1 [r][] count=1 x=LIT 1 [m][] count=1 x=LIT
```

r[util.macrospace.source]
The program of a macro is read once, when the macro is added, and what is kept
is that program as it was then: a later change to the file, or its removal,
does not change the macro. The directives of the program work as they do in
any program. A routine that its `::ROUTINE` directive defines without `PUBLIC`
is called by the code of the macro and by nothing else. The public routines
and public classes of the macro's program are not found by a program before
that program first calls the macro; after the call, the program finds them by
name, and they stay found when the macro is dropped. A `::REQUIRES` directive
is not looked at until the macro runs, so a macro whose directive names a file
that is not there is added without a fault, and a call of it raises `SYNTAX
43.901`.

```rexx
call lineout 'c4zqsrc1.rex', 'return "first"'
call lineout 'c4zqsrc1.rex'
call lineout 'c4zqsrc2.rex', 'return inner(arg(1))'
call lineout 'c4zqsrc2.rex', '::routine inner'
call lineout 'c4zqsrc2.rex', 'return "inner of macro:" arg(1)'
call lineout 'c4zqsrc2.rex', '::routine c4zqpub public'
call lineout 'c4zqsrc2.rex', 'return "public of macro"'
call lineout 'c4zqsrc2.rex', '::class c4zqk public'
call lineout 'c4zqsrc2.rex'
call lineout 'c4zqsrc3.rex', 'return "never"'
call lineout 'c4zqsrc3.rex', '::requires "c4zqnofile.rex"'
call lineout 'c4zqsrc3.rex'
call SysAddRexxMacro 'C4ZQS1', 'c4zqsrc1.rex'
call SysFileDelete 'c4zqsrc1.rex'
say C4ZQS1()
call lineout 'c4zqsrc1.rex', 'return "second"'
call lineout 'c4zqsrc1.rex'
say C4ZQS1()
call SysFileDelete 'c4zqsrc1.rex'
say SysAddRexxMacro('C4ZQS2', 'c4zqsrc2.rex')
signal on syntax name e0
say c4zqpub()
e0: say condition('o')~code
signal off syntax
say C4ZQS2('x') c4zqpub()
call SysDropRexxMacro 'C4ZQS2'
say c4zqpub() .c4zqk~id
say SysAddRexxMacro('C4ZQS3', 'c4zqsrc3.rex')
signal on syntax name e1
say inner('y')
e1: say condition('o')~code
signal on syntax name e2
say C4ZQS3()
e2: say condition('o')~code
signal off syntax
call SysDropRexxMacro 'C4ZQS1'
call SysDropRexxMacro 'C4ZQS3'
call SysFileDelete 'c4zqsrc2.rex'
call SysFileDelete 'c4zqsrc3.rex'
```

```output
first
first
0
43.1
inner of macro: x public of macro
public of macro C4ZQK
0
43.1
43.901
```

r[util.macrospace.search]
A call finds a macro only after the labels of the code that makes the call and
the built-in functions: a macro whose name is that of a built-in function
never runs in its place. Where the macro stands among the routines of the
program, the packages it requires, the registered functions and the files is
the subject of [the search order rule](r:env.search.order), and the order that
decides it is [the order rule](r:util.sysaddrexxmacro.order) of the add
function. [The macro rule](r:env.search.macro) of the environment chapter
gives the rest.

```rexx
call lineout 'c4zqleftf.rex', 'return "macro"'
call lineout 'c4zqleftf.rex'
say SysAddRexxMacro('LEFT', 'c4zqleftf.rex', 'B') SysAddRexxMacro('C4ZQLEFT', 'c4zqleftf.rex', 'B')
say left('abcdef', 3) 'LEFT'('abcdef', 3) C4ZQLEFT()
call SysDropRexxMacro 'LEFT'
call SysDropRexxMacro 'C4ZQLEFT'
call SysFileDelete 'c4zqleftf.rex'
```

```output
0 0
abc abc macro
```
