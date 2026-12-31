---
element: "Command environments"
kind: concept
rexxref: "General Concepts > Commands to External Environments > Environment; Useful Services > The RXQUEUE Filter"
deviations: [11, 93, 146, 147, 148]
---

# Command environments

A command that a program sends goes to an environment, which runs it and
answers with a return code. [The commands page](r:instr.command.send)
specifies what is sent and how `RC` and `.RS` are set, [the ADDRESS
instruction](../instructions/address.md) chooses the environment and
redirects its streams, and [the conditions chapter](../conditions/error.md)
specifies ERROR and FAILURE. This page specifies the environments that the
interpreter has on Linux and what they do with a command: which program runs
it and with what, the return codes they answer, what the command starts with,
the commands that the interpreter does itself, and the `rxqueue` filter
through which a command puts lines on the program's queue.
[`CommandHandler`](../classes/commandhandler.md) and
[`NativeCommandHandler`](../classes/nativecommandhandler.md) are the classes
of the environments, and a handler written in Rexx gets
[`CommandContext`](../classes/commandcontext.md),
[`CommandInput`](../classes/commandinput.md) and
[`CommandOutput`](../classes/commandoutput.md) objects for a command that it
runs.

The examples start commands that every Linux host has: the shell's own
commands, `echo`, `printf`, `cat` and `cd`. An example that changes the
current directory, `HOME`, `PATH` or the queue puts it back.

## The environments

r[env.commands.names]
A program has eleven command environments, which
[`CommandHandler~environments`](r:class.commandhandler.environments) lists
under these names: `SYSTEM`, `COMMAND`, `SH`, `BASH`, `BSH`, `KSH`, `CSH`,
`TCSH`, `ZSH`, `PATH` and the null string. They are all
[`NativeCommandHandler`](r:class.nativecommandhandler.creation) objects. The
case of a name plays no part ([the setting rule](r:instr.address.with.set)).
A command sent to any other name raises FAILURE with the return code `30`
([the status rule](r:instr.command.status)), and sets nothing that its
redirections name.

```rexx
do n over .commandhandler~environments~allIndexes~sort
  say '['n']' .commandhandler~handler(n)~kind
end
signal on failure name f
address value 'a4zq_none'
'echo not run'
f: say condition('c') rc .rs
```

```output
[] REDIRECTING
[BASH] REDIRECTING
[BSH] REDIRECTING
[COMMAND] REDIRECTING
[CSH] REDIRECTING
[KSH] REDIRECTING
[PATH] REDIRECTING
[SH] REDIRECTING
[SYSTEM] REDIRECTING
[TCSH] REDIRECTING
[ZSH] REDIRECTING
FAILURE 30 -1
```

r[env.commands.initial]
A program starts with the environment `sh`, written in lower case, whose
name is what the function `ADDRESS()` answers until an ADDRESS instruction
names another one, which then answers its name as that instruction gave it:
in upper case for a symbol and as written for a string ([the name
rule](r:bif.address.name)). A command sent before any ADDRESS instruction is
run as `SYSTEM` runs it, and the instruction `ADDRESS` with no operand
brings the starting environment back ([the initial
rule](r:bif.address.initial)).

```rexx
say address()
address system
say address()
address
say address()
'echo "$0"'
address 'MixEnv'
say address()
```

```output
sh
SYSTEM
sh
/bin/sh
MixEnv
```

## Running a command

r[env.commands.shell]
The environments `SYSTEM`, `COMMAND`, `SH` and the null string run a command
with the program `/bin/sh`, given the two arguments `-c` and the command
string, so that the string is one argument and the shell reads it. `BASH`
does the same with `/bin/bash`, and `BSH`, `KSH`, `CSH`, `TCSH` and `ZSH`
with the program of that name in `/bin`, in lower case. The interpreter waits
for the shell to end and answers its exit status as the return code ([the
return code rule](r:env.commands.rc)). A shell that the host does not have
cannot be run, and the command raises FAILURE with the return code `127`
([the failure rule](r:cond.error.failure)).

```rexx
do n over .array~of('system', 'command', 'sh', '')
  address value n
  'echo "$0"'
end
```

```output
/bin/sh
/bin/sh
/bin/sh
/bin/sh
```

r[env.commands.shell.string]
What the shell does with the string is the shell's business, not the
interpreter's: it reads blanks, quotes, `;`, `|`, `&&`, variables, `$(( ))`,
redirections and a line feed that separates two commands as it does in a
script, and the return code is that of the last command it ran. The
variables of the Rexx program are not variables of the shell, which sees
only the environment variables. The string is not changed, and a string that
holds nothing but blanks runs nothing and answers 0. Which characters the
string may hold beyond those that a string argument of a program can hold is
the host's business, except that [a NUL](r:env.commands.deviation.146) is not
run.

```rexx
address system
x = 'rexx'
'echo "a   b" | cat; x=shell; echo $x $((6 * 7)); printf "[%s]" 1 2 3; echo'
'echo l1' || '0a'x || 'echo l2'
'echo ${x:-unset}'
'   '
say 'blank' rc
```

```output
a   b
shell 42
[1][2][3]
l1
l2
unset
blank 0
```

r[env.commands.deviation.146]
A command string that holds a NUL character is not run in any native
environment: the command raises FAILURE with the return code `127`, and
nothing of the string runs. This is Deviation
146: ooRexx cuts
the string at the NUL and runs the part before it, so that there the shell
gets only `echo ran; echo "a` from the first command of the example, refuses
it as a syntax error and answers 2 (ERROR, nothing printed), and the second
command runs `printf ran`.

```rexx
signal on failure name f
address system 'echo ran; echo "a' || '00'x || 'b"'
f: say condition('c') rc
signal on failure name g
address path 'printf ran' || '00'x || 'x'
g: say condition('c') rc
```

```output
FAILURE 127
FAILURE 127
```

r[env.commands.path]
The environment `PATH` runs no shell. It cuts the command string into words
as [the words rule](r:env.commands.path.words) says, looks for the program
named by the first word and runs it with the other words as its arguments.
A first word that holds a slash names the program itself; any other is
searched for in the directories of the environment variable `PATH`, as the
variable stands when the command is sent, so that a change by VALUE is seen.
An empty entry of `PATH`, and a `PATH` that is the null string, stand for the
current directory. When `PATH` has no value, the host's default list of
system directories is searched, which does not hold the current directory.
A file that cannot be run, or a directory, is passed over and the search goes
on. A string with no word, a program that is not found, and a program named
with a slash that cannot be run raise FAILURE with the return code `127`. The
interpreter answers the exit status of the program as the return code, the
same way as for a shell.

```rexx
e = 'ENVIRONMENT'
address path
'echo one two'
say rc
old = value('PATH', '/a4zq_nonexistent_dir', e)
signal on failure name f
'echo not found'
f: say condition('c') rc
call off failure
'/bin/sh -c "echo by name; exit 4"'
say rc
call value 'PATH', old, e
'echo found again'
say rc
call off failure
signal on failure name g
'   '
g: say condition('c') rc
```

```output
one two
0
FAILURE 127
by name
4
found again
0
FAILURE 127
```

```rexx
e = 'ENVIRONMENT'
f = 'a4zq_prog'
call lineout f, '#!/bin/sh'
call lineout f, 'echo found'
call lineout f
address system 'chmod +x' f
signal on failure name nf
address path
old = value('PATH', '', e)
f
call value 'PATH', ':/a4zq_none', e
f
call value 'PATH', .nil, e
'printf "default\n"'
f
nf: say condition('c') rc
call value 'PATH', old, e
address system 'chmod -x' f
signal on failure name nx
'./'f
nx: say condition('c') rc
address system 'rm' f
```

```output
found
found
default
FAILURE 127
FAILURE 127
```

r[env.commands.deviation.147]
An executable file that the search of `PATH` finds and that has no `#!` line
is run by `PATH` with the program `/bin/sh`, which reads it as a script, given
the file's path and the other words of the command as its arguments, as a
shell runs such a file. The same file named with a slash is not run
this way: the command raises FAILURE with the return code `127`. This is
Deviation
147:
ooRexx raises FAILURE with the return code `127` for the file that the search
finds as well, and runs nothing.

```rexx
e = 'ENVIRONMENT'
f = 'a4zq_noshebang'
call lineout f, 'echo "ran with" $#'
call lineout f
address system 'chmod +x' f
old = value('PATH', directory()':'value('PATH', , e), e)
address path
f 'x' '"y  z"'
say rc
signal on failure name nf
'./'f
nf: say condition('c') rc
call value 'PATH', old, e
address system 'rm' f
```

```output
ran with 2
0
FAILURE 127
```

r[env.commands.path.words]
The words of a command for `PATH` are separated by blanks and tabs, and any
number of them separate two words. A word that begins with a double quote
ends at the first double quote that is followed by a blank, a tab or the end
of the string, and the two quotes are not part of it; it may hold blanks, any
other double quote, and line feeds. A word of this kind that is never closed
ends with the string. Every other character belongs to a word as it is, a
single quote, a backslash, a dollar sign, a tilde, a star, `;`, `|`, `>` and
a line feed among them, so that nothing is expanded and no redirection or
pipe exists. A double quote inside a word that does not begin with one is an
ordinary character.
A string with more than 400 words runs nothing, and the command raises FAILURE
with the return code `127`.

```rexx
address path
q = "'"
'printf [%s] "a  b" c\ d' q'e f'q 'x;y $HOME * ~ >z'
say
'printf [%s] a"b c"d "" "x"y "p q"r" s" "t'
say
'printf [%s] "u' || '0a'x || 'v" w' || '0a'x || 'x'
say
'printf [%s]' || '09'x || 'a' || '09'x || '09'x || 'b'
say
'printf %.0s' copies('w ', 397) 'last'
say rc
signal on failure name f
'printf %.0s' copies('w ', 398) 'last'
f: say condition('c') rc
```

```output
[a  b][c\][d]['e][f'][x;y][$HOME][*][~][>z]
[a"b][c"d][][x"y "p q"r][s"][t]
[u
v][w
x]
[a][b]
0
FAILURE 127
```

## The return code

r[env.commands.rc]
The return code of a command that a shell or a program ran to its end is its
exit status, a whole number from 0 to 255: an `exit` with another number
gives the number modulo 256. It is set in `RC` as [the return code
rule](r:instr.command.rc) says, and a nonzero one raises
[ERROR](r:cond.error.raise), `127` raising
[FAILURE](r:cond.error.failure). A shell answers the status of the command it
ran last, so a command that the shell could not find is the `127` of the
shell, and which codes other than 127 a shell uses for a command that it
cannot run is the shell's business.

```rexx
address system
do c over .array~of('exit 0', 'exit 7', 'exit 255', 'exit 256', 'exit 300',,
    'true', 'false', 'test -d /a4zq_none', '(exit 4)', 'a4zq_none_cmd')
  c
  say c '->' rc .rs
end
```

```output
exit 0 -> 0 0
exit 7 -> 7 1
exit 255 -> 255 1
exit 256 -> 0 0
exit 300 -> 44 1
true -> 0 0
false -> 1 1
test -d /a4zq_none -> 1 1
(exit 4) -> 4 1
a4zq_none_cmd -> 127 -1
```

r[env.commands.rc.signal]
A shell or a program that a signal ended has no exit status, and its return
code is the number of the signal with a minus sign, `-9` for the signal
`KILL`, `-15` for `TERM` and `-1` for `HUP`. The command raises
[ERROR](r:cond.error.raise), and `.RS` is `1`. A shell that runs a program
which a signal ended answers the status `128` plus the signal number for it,
as a shell does, and that is an exit status. This is the same for all
environments.

```rexx
address system with error stem e.
do c over .array~of('kill -s KILL $$', 'kill -s TERM $$', 'kill -s HUP $$',,
    'sh -c "kill -s KILL \$\$"', 'sh -c "kill -s TERM \$\$"')
  c
  say c '->' rc .rs
end
address path with error stem e.
'sh -c "kill -s TERM $$"'
say 'path' rc .rs
```

```output
kill -s KILL $$ -> -9 1
kill -s TERM $$ -> -15 1
kill -s HUP $$ -> -1 1
sh -c "kill -s KILL \$\$" -> 137 1
sh -c "kill -s TERM \$\$" -> 143 1
path -15 1
```

r[env.commands.rc.deviation.11]
A command starts with `SIGPIPE` at its default action, so a shell that
raises `SIGPIPE` is ended by it, with the return code `-13` and ERROR,
[as the rule above](r:env.commands.rc.signal) says for any signal. This is
Deviation 11: ooRexx starts
the command with `SIGPIPE` ignored, and the shell that raises it goes on and
answers 0.

```rexx
address system
'kill -s PIPE $$'
say rc .rs
```

```output
-13 1
```

r[env.commands.rc.reaped]
A command whose process was reaped before the interpreter waited for it has no
exit status that the interpreter can read. Its return code is `-1`, and it
raises [ERROR](r:cond.error.raise). Every command's process is reaped so while
the program has the signal `SIGCHLD` (17 on Linux, 20 on macOS) ignored with
[`SysSignal`](r:rxunixsys.syssignal.action), and a command's process can be when
[`SysWait`](../rexxutil/syswait.md) waits at the same time. A test shows it in
a process of its own, since ignoring `SIGCHLD` holds for every child of the
process.

> **Note.** Deviation 10 says
> what the return code is when a halt interrupts the wait for a command, and
> [the rule above](r:env.commands.rc.reaped)
> what it is for a command whose process was gone before the wait. A command
> that a program sends to an environment that does not exist answers `30`, as
> [the first rule](r:env.commands.names) says.

## The return code on Windows

r[env.commands.windows.rc]
On Windows a command that cannot be started, such as an empty command under
`PATH` or the name of a program that is not there, answers the return code `1`
and raises FAILURE. A command that a program or `cmd.exe` ran to its end
answers its exit status and raises ERROR when that is not `0`, `127` as any
other number.

## Running a command on Windows

r[env.commands.windows.program]
On Windows the environments `CMD`, `COMMAND`, `SYSTEM` and the null string
start the program that a command names without `cmd.exe`, where Windows finds
one, and give it the rest of the command string as it stands. The program is
the part in double quotes at the start of the string, or else the string up to
its first blank, then up to its second, and so on to the whole string, the
first of these that names a file. A name without an extension gets `.exe`, a
name with a path is taken against the current directory, and any other is
looked for in the directory of the interpreter's program, the current
directory, the system directories and the directories of the environment
variable `PATH`, in that order. Only a file whose extension is `.exe` or
`.com` counts, so a batch file and a name that only `cmd.exe` knows, such as
`dir` or `ver`, go to `cmd.exe`. A string that holds `|`, `<`, `>` or `&`
outside double quotes goes to `cmd.exe`, which reads it with `/D /C`. A
program started without `cmd.exe` sees `%`, `^` and the other characters that
`cmd.exe` treats as they stand. `cmd /c` at the start of a command is the way
to have the shell read them, since it names `cmd.exe` as the program. The
environment `PATH` runs no shell for any command, as [its
rule](r:env.commands.path) says.

## Commands the interpreter does itself on Windows

r[env.commands.windows.inprocess]
On Windows the interpreter does the commands `cd`, `chdir` and `set` in the
program instead, and the letter of a drive with its colon, when they are sent
to `CMD`, `COMMAND`, `SYSTEM` or the null string, with or without a
redirection. The word is in any case, after an `@` that may start the string
and any blanks, and a blank follows it. A string that holds `|`, `<`, `>` or
`&` outside double quotes is run as [any other](r:env.commands.windows.program),
and so are the words without an argument, `cd` followed by anything but a
blank, such as `cd..`, and `set` with no `=` or no name before it. The
environment `PATH` does none of these. Their return code is 0 where the rules
below name no other.

r[env.commands.windows.cd]
`cd` and `chdir` make the directory current that the rest of the string names,
without its double quotes. Everything else is part of the name, so that `%`
and `~` stand for themselves and `cd /d x` names a directory `/d x`. A letter
with a colon, alone or before a blank, makes the directory current that its
drive keeps, which is the one that `cd` last made current there, or the root
where it made none. The letter of the current drive changes nothing. The return
code of a directory that cannot be made current is the number that Windows
gives the error: `2` where the name is not there, `3` where its parent is not
there either, or no drive has the letter, `267` where it is a file, `123` for
no name at all or one that Windows does not allow, such as `/d C:\` or `a*`,
and `15` for a character before the colon that is no letter.

r[env.commands.windows.set]
`set` gives an environment variable of the program the text after the first
`=`, blanks and double quotes included. The name is the text before it as it
stands, so that `set X =1` sets a variable whose name ends in a blank. In the
value a name between two `%` that has a value is replaced by it, and what it
is replaced by is not read again. A `%` that starts no such reference stays,
and the next one may start one, so that with `Y` set to `why` and `NO` not set,
`%NO%Y%` is `%NOwhy`. `set X=` gives the variable the null string.

## What a command starts with

r[env.commands.start]
A command starts in the current directory of the program as
[DIRECTORY](r:bif.directory.effect) leaves it, with the environment
variables of the program as [VALUE](r:bif.value.os.command) leaves them, and
with the standard input, output and error of the program, unless a
redirection of [the ADDRESS instruction](r:instr.address.with.normal)
replaces them. What the command itself changes, its current
directory, its variables and what it exports, ends with it and is not seen by
the program: [the commands that the interpreter does
itself](r:env.commands.inprocess) are the exception.

```rexx
e = 'ENVIRONMENT'
address system
call directory '/'
'pwd'
call directory '/usr'
'pwd'
call value 'A4ZQ_V', 'set by rexx', e
'echo "[$A4ZQ_V]"'
'A4ZQ_V=changed; export A4ZQ_V; echo "[$A4ZQ_V]"'
say '['value('A4ZQ_V', , e)']'
'cd /; pwd'
say directory()
call value 'A4ZQ_V', .nil, e
call directory '/'
```

```output
/
/usr
[set by rexx]
[changed]
[set by rexx]
/
/usr
```

r[env.commands.deviation.148]
A command has the standard input, output and error of the program as its
descriptors 0, 1 and 2. No descriptor that the interpreter opens for its own
work is open in it. One that the interpreter was started with is passed on as
the host passes it, so that the example, whose second interpreter is started
with none, lists only these three and the `3` that `ls` opens to list them.
This is Deviation
148: ooRexx
leaves two descriptors of its own open in the command, so that the example
lists two more there.

```rexx
f = 'a4zq_fd.rex'
call lineout f, "address system 'echo $(ls /proc/self/fd)'"
call lineout f
address bash
'for d in $(ls /proc/self/fd); do [ "$d" -gt 2 ] && eval "exec $d>&-"; done;',
  'rexx' f
say rc
'rm' f
```

```output
0 1 2 3
0
```

## Commands the interpreter does itself

r[env.commands.inprocess]
A command that the shell would run in a process of its own, and whose effect
would end with that process, is run by the interpreter in the program instead,
so that its effect is the program's. These are the commands `cd`, `export`,
`set` and `unset`, in lower case, when all of the following hold. The string,
after any blanks and tabs at its start, begins with the word, directly followed
by a blank and an argument, or, for `cd`, by nothing or by blanks only. It has
none of the characters `;`, `&`, `|`, `<` and `>` outside double quotes. Here a
double quote opens or closes a quoted part, and a backslash, inside one or not,
takes the meaning of the character after it, so that `cd "a;b"` and `cd a\;b`
hold none. It is sent as a command clause or by an ADDRESS instruction with a
command to a native environment, any of those that [the first
rule](r:env.commands.names) names, `PATH` included. Which shell that environment
runs, and whether the host has that shell, plays no part. The environment may
also be reached under another name it was registered with, or by a handler that
forwards the command with [`command`](r:class.nativecommandhandler.command). No
`WITH` applies to it: its clause has none, and no earlier ADDRESS instruction
with `WITH` and no command has given the environment one, even one that names
only `NORMAL`. Any other string is run as the environment runs every command, by
a shell or, for `PATH`, as a program that is searched for, in a process whose
effect on the program ends with it, so that a tab in place of the blank after
the word, a capital letter, or a `;` sends the string that way. A command that
the interpreter does itself writes nothing, and its return code is set as the
rules of the four commands say. An ERROR or FAILURE condition it raises names
it, in `CONDITION('D')`, without the blanks and tabs before its word, where a
command that a shell runs keeps them. This and the rules of the four commands
hold on a Unix-like system; [another rule](r:env.commands.windows.inprocess)
says which commands the interpreter does itself on Windows.

```rexx
call directory '/'
address system
'cd /usr'
say directory()
call directory '/'
'cd /usr; true'
say directory()
' cd /usr'
say directory()
call directory '/'
'09'x || 'cd /usr'
say directory()
call directory '/'
'cd' || '09'x || '/usr'
say directory()
'CD /usr'
say rc directory()
address sh 'cd /usr'
say directory()
call directory '/'
address system with output stem o.
'cd /usr'
say rc directory() o.0
address system with output normal
'cd /usr'
say rc directory()
address bash 'cd /usr'
say directory()
call directory '/'
address ksh 'cd /usr'
say directory()
call directory '/'
x = .commandhandler~register('a4zq_alias', .commandhandler~handler('system'))
address a4zq_alias 'cd /usr'
say directory()
x = .commandhandler~deregister('a4zq_alias')
call directory '/'
x = .commandhandler~register('a4zq_to_path', .to_path~new)
address a4zq_to_path 'cd /usr'
say rc directory()
x = .commandhandler~deregister('a4zq_to_path')
call directory '/'
::class to_path inherit CommandHandler
::method command
  use arg command, caller
  return .commandhandler~handler('path')~command(command, caller)
```

```output
/usr
/
/usr
/usr
/
127 /
/usr
0 / 0
0 /
/usr
/usr
/usr
0 /usr
```

```rexx
e = 'ENVIRONMENT'
call directory '/'
address path 'cd /usr'
say rc directory()
address path 'export A4ZQ_P=1'
say rc '['value('A4ZQ_P', , e)']'
address path 'unset A4ZQ_P'
say rc '['value('A4ZQ_P', , e)']'
call directory '/'
```

```output
0 /usr
0 [1]
0 []
```

```rexx
call on error name e
address system
' cd /a4zq_none '
'  false  '
exit
e: say '['condition('d')']' rc
  return
```

```output
[cd /a4zq_none ] 2
[  false  ] 1
```

r[env.commands.cd]
`cd` makes the directory its argument names the current directory of the
program, as [DIRECTORY](r:bif.directory.effect) does, and answers 0. The
argument is the rest of the string after the blanks that follow `cd`; with no
argument the directory is the value of the environment variable `HOME`, read
as any other argument is: unlike [DIRECTORY with `~`](r:bif.directory.home), a
value that does not start with a slash is taken from the current directory. A
`~` at the start of that value is an ordinary character, so that `HOME` set to
`~root` names a directory `~root`. When the argument as written begins with `~`, the tilde is read before
anything else. A `~` alone, or followed by a slash or a blank, stands for the
value of `HOME`, which is then read as the rest of the argument is, its double
quotes and backslashes dropped, but not read again for a `~`. After a slash
the rest of the argument follows as usual; after a blank the rest is not read.
A `~` followed by a name, which runs to the first slash or to the end of the
argument, stands for the home directory of the user of that name in the host's
user database. When there is no such user, the command is not done by the
interpreter: the string goes to the shell, as any other string does. A `~`
that is not the first character of the argument as written, and one that a
quote or backslash comes before, is an ordinary character. The name so formed then loses the blanks at its
end, all but those up to and including a blank that a backslash comes right
before. In what remains every double quote is dropped, even one that nothing
closes, and so is a backslash, the character after it being kept. Nothing
else is read: a `-`, a single quote, a dollar sign or a star is part of the
name. A name that does not start with a slash is taken from the
current directory. When `HOME` is the null string, `cd` with no argument fails
as below, and a `~` that stands for `HOME` stands for nothing, so that `cd ~`
and `cd ~/` make `/` current and `cd ~/x` makes `/x` current. When the
directory cannot be made current, the command answers the number that the host
gives the error, as Linux numbers them: `2` when there is no such directory,
`20` when a part of the name is not a directory, `13` when permission is
refused. It raises [ERROR](r:cond.error.raise) as every nonzero return code
does, and leaves the current directory as it was.

```rexx
e = 'ENVIRONMENT'
old = value('HOME', '/usr', e)
call directory '/'
address system
do c over .array~of('cd', 'cd /', 'cd ~', 'cd ~/..', 'cd ~ /etc', 'cd  usr',,
    'cd "/usr"', 'cd /u"s"r', 'cd \/usr', 'cd /usr/', 'cd /usr ',,
    'cd "/usr"  ', 'cd "/usr "', 'cd /usr\ ', 'cd ~/  ', "cd '/usr'", 'cd $HOME', 'cd -', 'cd "~"', 'cd /a4zq_none',,
    'cd /dev/null', 'cd ""', 'cd /usr lib')
  call directory '/'
  c
  say '['c']' rc .rs directory()
end
call directory '/'
'cd ~a4zq_nouser'
say directory()
address system 'cd ~root 2>/dev/null && pwd -P' with output stem h.
'cd ~root'
say ((rc = 0) == (h.0 = 1)) (rc \= 0 | directory() == h.1)
call directory '/'
call value 'HOME', '', e
'cd ~'
say rc directory()
call directory '/'
call value 'HOME', '~root', e
'cd'
say rc directory()
call value 'HOME', old, e
```

```output
[cd] 0 0 /usr
[cd /] 0 0 /
[cd ~] 0 0 /usr
[cd ~/..] 0 0 /
[cd ~ /etc] 0 0 /usr
[cd  usr] 0 0 /usr
[cd "/usr"] 0 0 /usr
[cd /u"s"r] 0 0 /usr
[cd \/usr] 0 0 /usr
[cd /usr/] 0 0 /usr
[cd /usr ] 0 0 /usr
[cd "/usr"  ] 0 0 /usr
[cd "/usr "] 2 1 /
[cd /usr\ ] 2 1 /
[cd ~/  ] 0 0 /usr
[cd '/usr'] 2 1 /
[cd $HOME] 2 1 /
[cd -] 2 1 /
[cd "~"] 2 1 /
[cd /a4zq_none] 2 1 /
[cd /dev/null] 20 1 /
[cd ""] 2 1 /
[cd /usr lib] 2 1 /
/
1 1
0 /
2 /
```

r[env.commands.export]
`export` and `set`, given an argument, set an environment variable of the
program, as VALUE does ([the variables rule](r:bif.value.os)), and answer 0.
The name is the text from the blanks that follow the word to the first `=`,
and the value is what follows that `=`, to the end of the string, read as a
shell reads it in the simple cases. A double quote is dropped, and opens or
closes a quoted part in which the rest is read as outside one. A single quote
outside double quotes is dropped and opens a part that runs to the next single
quote, also dropped, and keeps every character in it as it is. Outside single
quotes a backslash is dropped and the character after it kept as it is, so
that `\$`, `\"`, `\'` and `\\` stand for themselves; a backslash at the end
of the string is kept. Outside single quotes a `$` followed by a name, or by
`{`, a name and `}`, is a reference, replaced by the value of the environment
variable of that name, or by nothing when there is none. A name is a run of
the ASCII letters, digits and the underscore, at most 255 of them, and ends
at the first other character, which is read as usual. A `$` that no such name
follows, one before a name longer than that, and one whose `{` no `}` closes
straight after the name, is an ordinary character. A quote that nothing
closes runs to the end of the string. Blanks are kept wherever they are, and a
`~` is an ordinary character. A string without `=` sets nothing.
One whose name is empty, `export =3` for one, is run as any other string is
([the rule for an empty name](r:env.commands.export.empty)). A string without `=` that
holds a `|` or a `>` within double quotes or after a backslash is not done by
the interpreter, but run as any other string is. `export` and `set` with no
argument are run by the shell.

```rexx
e = 'ENVIRONMENT'
address system
call value 'A4ZQ_H', 'hval', e
call t 'export A4ZQ_X1=1', 'A4ZQ_X1'
call t 'set A4ZQ_X2=2', 'A4ZQ_X2'
call t 'export  A4ZQ_X3=a  b ', 'A4ZQ_X3'
call t 'export A4ZQ_X4="q r"', 'A4ZQ_X4'
call t 'export A4ZQ_X5=7 A4ZQ_Y5=8', 'A4ZQ_X5 A4ZQ_Y5'
call t 'export A4ZQ_X6', 'A4ZQ_X6'
call t 'export A4ZQ_X8=$A4ZQ_H/s:t', 'A4ZQ_X8'
call t 'export A4ZQ_X9=<$A4ZQ_H$A4ZQ_H>', 'A4ZQ_X9'
call t 'export A4ZQ_X10=${A4ZQ_H}x', 'A4ZQ_X10'
call t 'export A4ZQ_X11=u$A4ZQ_nope', 'A4ZQ_X11'
call t 'export A4ZQ_X12=~/x', 'A4ZQ_X12'
call t 'export A4ZQ_X13=1;', 'A4ZQ_X13'
call t 'export A4ZQ_X14=', 'A4ZQ_X14'
call t 'export A4ZQ_X15="$A4ZQ_H-$A4ZQ_H.b"', 'A4ZQ_X15'
call t "export A4ZQ_X16='$A4ZQ_H \x'"" ""'$A4ZQ_H'", 'A4ZQ_X16'
call t 'export A4ZQ_X17=\$A4ZQ_H \"\\a\', 'A4ZQ_X17'
call t 'export A4ZQ_X18=a$ $- ${A4ZQ_H ${-}', 'A4ZQ_X18'
call t 'export A4ZQ_X19="it''s', 'A4ZQ_X19'
call t ' export A4ZQ_X20=1', 'A4ZQ_X20'
call t 'export A4ZQ_X21="a;b"\|c', 'A4ZQ_X21'
'test "${A4ZQ_X14+set}" = set'
say 'set but null' rc
exit
t: procedure expose e
  parse arg cmd, names
  address system
  cmd
  s = ''
  do n over names~makeArray(' ')
    s = s '['value(n, , e)']'
  end
  say '['cmd']' rc s
  return
```

```output
[export A4ZQ_X1=1] 0  [1]
[set A4ZQ_X2=2] 0  [2]
[export  A4ZQ_X3=a  b ] 0  [a  b ]
[export A4ZQ_X4="q r"] 0  [q r]
[export A4ZQ_X5=7 A4ZQ_Y5=8] 0  [7 A4ZQ_Y5=8] []
[export A4ZQ_X6] 0  []
[export A4ZQ_X8=$A4ZQ_H/s:t] 0  [hval/s:t]
[export A4ZQ_X9=<$A4ZQ_H$A4ZQ_H>] 2  []
[export A4ZQ_X10=${A4ZQ_H}x] 0  [hvalx]
[export A4ZQ_X11=u$A4ZQ_nope] 0  [u]
[export A4ZQ_X12=~/x] 0  [~/x]
[export A4ZQ_X13=1;] 0  []
[export A4ZQ_X14=] 0  []
[export A4ZQ_X15="$A4ZQ_H-$A4ZQ_H.b"] 0  [hval-hval.b]
[export A4ZQ_X16='$A4ZQ_H \x'" "'$A4ZQ_H'] 0  [$A4ZQ_H \x $A4ZQ_H]
[export A4ZQ_X17=\$A4ZQ_H \"\\a\] 0  [$A4ZQ_H "\a\]
[export A4ZQ_X18=a$ $- ${A4ZQ_H ${-}] 0  [a$ $- ${A4ZQ_H ${-}]
[export A4ZQ_X19="it's] 0  [it's]
[ export A4ZQ_X20=1] 0  [1]
[export A4ZQ_X21="a;b"\|c] 0  [a;b|c]
set but null 0
```

r[env.commands.unset]
`unset`, given an argument, removes the environment variable that the rest of
the string after the blanks names, and answers 0. The whole rest is the name,
so a blank in it or at its end is part of it, and a name that no variable has
removes nothing. `unset` followed only by blanks answers 0 and removes nothing.
`unset` alone, one with another character than a blank right after it, and one
with a `=` in its argument are run as any other string is. A value that VALUE
sets, before or afterwards, is the value of the variable and is what a command
sees, whatever `export` and `unset` the interpreter has done.

```rexx
e = 'ENVIRONMENT'
address system
do n over .array~of('A4ZQ_U1', 'A4ZQ_U2', 'A4ZQ_U3', 'A4ZQ_U4', 'A4ZQ_W4',,
    'A4ZQ_U5', 'A4ZQ_U6')
  call value n, 'set', e
end
call t 'unset A4ZQ_U4 A4ZQ_W4', 'A4ZQ_U4 A4ZQ_W4'
call t 'unset A4ZQ_U3 ', 'A4ZQ_U3'
call t 'unset A4ZQ_nope', 'A4ZQ_U5'
call t 'unset A4ZQ_U6;', 'A4ZQ_U6'
call t 'unset A4ZQ_U1', 'A4ZQ_U1'
call t 'unset  A4ZQ_U2', 'A4ZQ_U2'
exit
t: procedure expose e
  parse arg cmd, names
  address system
  cmd
  s = ''
  do n over names~makeArray(' ')
    s = s '['value(n, , e)']'
  end
  say '['cmd']' rc s
  return
```

```output
[unset A4ZQ_U4 A4ZQ_W4] 0  [set] [set]
[unset A4ZQ_U3 ] 0  [set]
[unset A4ZQ_nope] 0  [set]
[unset A4ZQ_U6;] 0  [set]
[unset A4ZQ_U1] 0  []
[unset  A4ZQ_U2] 0  []
```

```rexx
e = 'ENVIRONMENT'
address path
do c over .array~of('unset ', 'unset  ', 'unset', 'unset' || '09'x)
  c
  say rc
end
address system
call value 'A4ZQ_U', 'u', e
'export A4ZQ_U='
call value 'A4ZQ_U', 'u5', e
say '['value('A4ZQ_U', , e)']'
call value 'A4ZQ_Z', 'w', e
'unset A4ZQ_Z'
call value 'A4ZQ_Z', 'w', e
'unset A4ZQ_Z'
call value 'A4ZQ_Z', 'w2', e
say '['value('A4ZQ_Z', , e)']'
```

```output
0
0
127
127
[u5]
[w2]
```

r[env.commands.export.empty]
An `export` or a `set` whose name is empty is not done by the interpreter but
run as any other string is. A shell answers what it says of such a command,
and `PATH`, which finds no program named `export` or `set`, answers 127.

```rexx
address system
'export =3'
say rc \= 0
address path 'export =3'
say rc
address path 'set =3'
say rc
```

```output
1
127
127
```

## Redirection

r[env.commands.redirect]
The redirections of [the ADDRESS instruction](r:instr.address.with.syntax)
apply to the commands of every environment that runs a command: the shells
and `PATH` give the command the streams that the redirection names for its
standard input, output and error. A command that fails still fills the stems
and streams that it wrote: the output and error of a shell that answered 127,
of a program that exited with a nonzero status and of one that a signal ended
are all there, and so are the empty ones, as stems with the count 0. A
command that is sent to an environment that does not exist is not run, and
its redirections are left as they were, as [the rule of `ADDRESS`](r:instr.address.with.untaken)
says.

```rexx
address system
do c over .array~of('echo out; echo err >&2; exit 3', 'exit 127', ,
    'echo o; kill -s KILL $$')
  address system c with output stem o. error stem e.
  say rc o.0 e.0 o.1 e.1
end
o.0 = 'kept'
e.0 = 'kept'
address a4zq_none 'echo x' with output stem o. error stem e.
say rc o.0 e.0
address path 'printf %s-%s a b' with output stem o. error stem e.
say rc o.0 e.0 o.1
address path 'a4zq_none_cmd' with output stem o. error stem e.
say rc o.0 e.0
```

```output
3 1 1 out err
127 0 0 O.1 E.1
-9 1 0 o E.1
30 kept kept
0 1 0 a-b
127 0 0
```

## The queue and the filter

r[env.commands.rxqueue.filter]
`rxqueue` is a program of the interpreter's installation that a command finds
by its name, as it finds any program. It reads its standard input and puts the
lines on a queue of the program that ran the command, which makes it the way
for a command to hand lines to the program: a command whose output is piped
into `rxqueue` leaves its lines in the queue when it ends. That queue is the
program's `SESSION` queue, the one that PUSH, QUEUE, QUEUED and PULL work on
until RXQUEUE sets another ([the get rule](r:bif.rxqueue.get)), and the lines
are put on it as the rules of its options say. A line of the input ends at a
line feed, or at a carriage return followed by a line feed; a carriage return
that no line feed follows also ends a line, and the character after it begins
the next line and belongs to it whatever it is, so that a second carriage
return directly after the first is text of the next line, not the end of an
empty one; text after the last line end is a line, an empty line is a line,
and input with no character puts none. The text is not changed, so that case,
blanks, tabs and control characters stay as they are; only PULL changes the
case, as [its rule](r:instr.pull.source) says. A line is cut after its first
65472 characters, and the rest of it up to its end is lost. The filter ends
with the status 0 when it did its work, and the status of a pipeline that ends
in it is its status, as for any pipeline of a shell. The other statuses are in
the rules below. The text that it writes when it fails goes to its standard
output, and this book does not specify it.

```rexx
address system
queue 'first'
'printf "second\n\n  Third  \r\nfourth" | rxqueue'
push 'zero'
say queued()
do queued()
  parse pull l
  say '['l']'
end
'printf "%70000s\nnext\n" x | rxqueue'
say queued()
parse pull l
say length(l) verify(l, ' ')
parse pull l
say l
'printf "" | rxqueue'
say rc queued()
```

```output
6
[zero]
[first]
[second]
[]
[  Third  ]
[fourth]
2
65472 0
next
0 0
```

```rexx
address system
'printf "a\rb\r\rc\r\r\nd\re" | rxqueue'
do queued()
  parse pull l
  say '['l~changeStr('0d'x, '<CR>')']'
end
```

```output
[a]
[b]
[<CR>c]
[<CR>]
[d]
[e]
```

r[env.commands.rxqueue.options]
`rxqueue` takes at most one option and at most one queue name, in either
order. An option is `/` or `-` directly followed by `FIFO`, `LIFO` or `CLEAR`,
in any letter case, and is the whole word; an abbreviation is not an option.
The option `/FIFO`, which is the default, puts each line at the end of the
queue, so that the lines come out in the order of the input after what the
queue held. `/LIFO` puts each line at the front as it is read, so that the
lines come out in the reverse order of the input and before what the queue
held. `/CLEAR` removes every line of the queue, reads no input and puts
nothing on the queue. A word that begins with `/` or `-` and is not one of
these options, a second option, and a second name are errors in the call:
`rxqueue` writes a usage text, puts nothing on the queue and answers the
status 0.

```rexx
address system
call rxqueue 'create', 'a4zq_opt'
q = .rexxqueue~new('a4zq_opt')
call t 'printf "a\nb\n" | rxqueue a4zq_opt'
call t 'printf "a\nb\n" | rxqueue a4zq_opt /fifo'
call t 'printf "a\nb\n" | rxqueue -LIFO A4ZQ_OPT'
call t 'printf "a\nb\n" | rxqueue /lifo a4zq_opt'
call t 'printf "a\nb\n" | rxqueue a4zq_opt /clear'
call t 'rxqueue /Clear a4zq_opt </dev/null'
call t 'printf "a\nb\n" | rxqueue /li'
call t 'printf "a\nb\n" | rxqueue a4zq_opt /li'
call t 'printf "a\nb\n" | rxqueue a4zq_opt /lifo /fifo'
call t 'printf "a\nb\n" | rxqueue a4zq_opt SESSION'
call t 'printf "a\nb\n" | rxqueue a4zq_opt lifo'
call t 'printf "a\nb\n" | rxqueue'
say 'session' queued()
do queued()
  parse pull
end
call rxqueue 'delete', 'a4zq_opt'
exit
t:
  parse arg cmd
  q~empty
  q~queue('x')
  q~queue('y')
  cmd '>/dev/null'
  say right(rc, 1) '['q~makeArray~makeString('l', ' ')']' cmd~substr(cmd~lastPos('|') + 1)~strip
  return
```

```output
0 [x y a b] rxqueue a4zq_opt
0 [x y a b] rxqueue a4zq_opt /fifo
0 [b a x y] rxqueue -LIFO A4ZQ_OPT
0 [b a x y] rxqueue /lifo a4zq_opt
0 [] rxqueue a4zq_opt /clear
0 [] rxqueue /Clear a4zq_opt </dev/null
0 [x y] rxqueue /li
0 [x y] rxqueue a4zq_opt /li
0 [x y] rxqueue a4zq_opt /lifo /fifo
0 [x y] rxqueue a4zq_opt SESSION
0 [x y] rxqueue a4zq_opt lifo
0 [x y] rxqueue
session 2
```

r[env.commands.rxqueue.name]
The queue that `rxqueue` works on is the queue that its name word names, and
the name need not be written in the case that the queue was created with
([the case rule](r:bif.rxqueue.case)). When there is no name word, it is the
queue that the environment variable `RXQUEUE` names, when the variable has a
value, and the `SESSION` queue otherwise. A name word wins over the
variable. The queue must exist, and a name that is not one of a queue is
refused ([the name rule](r:bif.rxqueue.name)): `rxqueue` writes a message,
puts nothing on any queue and answers the status 9 when the queue does not
exist and 5 when the name is not valid; the null string, a value of blanks
only, and a value with a leading or trailing blank as the value of `RXQUEUE`
count as the second. The function RXQUEUE with `SET` does not set the
variable, and a program's current queue plays no part in which queue the
filter uses.

```rexx
address system
e = 'ENVIRONMENT'
call rxqueue 'create', 'a4zq_nm'
call rxqueue 'create', 'a4zq_other'
n = .rexxqueue~new('a4zq_nm')
o = .rexxqueue~new('a4zq_other')
call t 'echo 1 | rxqueue a4zq_nm'
call t 'echo 2 | rxqueue'
call value 'RXQUEUE', 'A4ZQ_NM', e
call t 'echo 3 | rxqueue'
call t 'echo 4 | rxqueue a4zq_other'
call t 'echo 5 | rxqueue session'
call value 'RXQUEUE', 'a4zq_none', e
call t 'echo 6 | rxqueue'
call value 'RXQUEUE', '', e
call t 'echo 7 | rxqueue'
call value 'RXQUEUE', '  ', e
call t 'echo 7a | rxqueue'
call value 'RXQUEUE', ' a4zq_nm', e
call t 'echo 7b | rxqueue'
call value 'RXQUEUE', 'a4zq_nm ', e
call t 'echo 7c | rxqueue'
call t 'echo 8 | rxqueue "a b"'
call t 'echo 9 | rxqueue a-b'
call t 'echo 10 | rxqueue /clear a4zq_none'
call value 'RXQUEUE', .nil, e
call t 'echo 11 | rxqueue'
do queued()
  parse pull
end
call rxqueue 'set', 'a4zq_other'
'echo 12 | rxqueue >/dev/null'
say 'other' o~queued
say rxqueue('set', 'SESSION') queued()
do queued()
  parse pull
end
call rxqueue 'delete', 'a4zq_nm'
call rxqueue 'delete', 'a4zq_other'
exit
t:
  parse arg cmd
  n~empty
  o~empty
  do queued()
    parse pull
  end
  cmd '>/dev/null'
  say right(rc, 1) 'nm['n~makeArray~makeString('l', ' ')']',
    'other['o~makeArray~makeString('l', ' ')']' 'session['queued()']',
    cmd~substr(cmd~lastPos('|') + 1)~strip
  return
```

```output
0 nm[1] other[] session[0] rxqueue a4zq_nm
0 nm[] other[] session[1] rxqueue
0 nm[3] other[] session[0] rxqueue
0 nm[] other[4] session[0] rxqueue a4zq_other
0 nm[] other[] session[1] rxqueue session
9 nm[] other[] session[0] rxqueue
5 nm[] other[] session[0] rxqueue
5 nm[] other[] session[0] rxqueue
5 nm[] other[] session[0] rxqueue
5 nm[] other[] session[0] rxqueue
5 nm[] other[] session[0] rxqueue "a b"
5 nm[] other[] session[0] rxqueue a-b
9 nm[] other[] session[0] rxqueue /clear a4zq_none
0 nm[] other[] session[1] rxqueue
other 0
A4ZQ_OTHER 1
```

r[env.commands.rxqueue.session]
A program starts with the environment variable `RXQUEUESESSION` set, before
its first clause, to `0x` followed by lower-case hexadecimal digits. The
value names the program's `SESSION` queue for `rxqueue` and for a Rexx
program that a command starts. A command inherits it with the other
variables, as [the start rule](r:env.commands.start) says, and that is how
the filter and [a child program](r:env.commands.rxqueue.child) reach the
queue. The interpreter sets it once, at the start. A value that the program
was started with is used as the session when it begins with hexadecimal
digits, with or without `0x` before them, as for [a child
program](r:env.commands.rxqueue.child), and is replaced otherwise. After that
it is a variable of the program like any other, and a value that the program
gives it is the value that a command sees. The digits depend on the run.

```rexx
v = value('RXQUEUESESSION', , 'ENVIRONMENT')
say left(v, 2) (length(v) > 2) verify(substr(v, 3), '0123456789abcdef')
```

```output
0x 1 0
```

```rexx
call value 'RXQUEUESESSION', 'a4r', 'ENVIRONMENT'
address system 'echo "$RXQUEUESESSION"' with output stem o.
say o.1 value('RXQUEUESESSION', , 'ENVIRONMENT')
```

```output
a4r a4r
```

r[env.commands.rxqueue.child]
A Rexx program that a command starts, as the command `rexx` does, has the
queue `SESSION` of the program that ran the command as its own, and it is its
current queue when it starts, whatever the current queue of the parent is. The
lines that the parent put on it are there for the child to pull, and what the
child leaves on it is there for the parent when the command ends.

```rexx
address system
queue 'parent'
'rexx -e "parse pull a; say a; queue ''child''"'
parse pull b
say b
call rxqueue 'create', 'a4zq_ch'
call rxqueue 'set', 'a4zq_ch'
'rexx -e "say rxqueue(''get'')"'
call rxqueue 'set', 'SESSION'
call rxqueue 'delete', 'a4zq_ch'
```

```output
parent
child
SESSION
```

r[env.commands.rxqueue.deviation.93]
A `rxqueue` that does not run for a program, so that it has no session queue
of a program to use, and that is to work on the `SESSION` queue, whether by
default or by name, writes a message and answers the status 9, and puts
nothing anywhere. This is Deviation
93: ooRexx answers the status 0
and puts the lines on a queue that no program reaches. A command leaves that
state when it takes away the variable `RXQUEUESESSION` ([the session
rule](r:env.commands.rxqueue.session)), which the example does for the shell
that runs it.

```rexx
address system
'unset RXQUEUESESSION; echo line | rxqueue >/dev/null; echo "[$?]"'
'unset RXQUEUESESSION; echo line | rxqueue session >/dev/null; echo "[$?]"'
'unset RXQUEUESESSION; echo line | rxqueue /clear >/dev/null; echo "[$?]"'
say queued()
```

```output
[9]
[9]
[9]
0
```
