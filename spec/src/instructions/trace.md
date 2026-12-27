---
element: TRACE
kind: instruction
syntax: "TRACE [setting | VALUE expression | (expression)]"
ansi: "6.3.2.85, 8.3.26"
rexxref: "Keyword Instructions > TRACE; Keyword Instructions > TRACE > The Format of Trace Output"
deviations: [0, 7, 268, 269]
---

# TRACE

TRACE chooses how much of a running program the interpreter reports, and the
report is a stream of lines in a fixed format. This page specifies the forms
of the instruction, when a new setting takes effect, where the lines go and
what each kind of line looks like. The nine settings, what the TRACE function
answers and how a setting is scoped across calls belong to [the TRACE
function](r:bif.trace.setting), and this page links them instead of repeating
them.

The examples that show trace lines first send them to standard output with
`.traceoutput~destination(.output)`, because the lines go to the error stream
otherwise, and the examples are checked on standard output only.

## The forms

r[instr.trace.form.name]
`TRACE` followed by one symbol or one string takes it as the setting. A symbol
is never looked up: whatever the variable of that name holds, its own
characters, in either case, are the setting. A setting is chosen by its first
letter after [the prefix](r:bif.trace.prefix), as [the letter
rule](r:bif.trace.letter) says, so a whole word such as `Results` does as
well as `R`, and the string `'a'` does as well as `A`.

```rexx
r = 'I'
trace r
say trace()
trace 'a'
say trace()
trace Results
say trace()
trace "Normal"
say trace()
trace off
say trace()
```

```output
R
A
R
N
O
```

r[instr.trace.form.value]
`TRACE VALUE expression` evaluates the expression and takes its value as the
setting, with the same choice by first letter. A value that is not a string is
converted as [a string argument](r:conv.string.object) says, and `.nil` is not
a setting. VALUE may be left out when the expression starts with a
parenthesis, or with an operator character other than `+`, `-`, `=` and `~`,
so `TRACE (expression)` is the same instruction; the expression is then the
rest of the clause, as it is after VALUE. `TRACE = expression` is an
assignment to the variable `TRACE`, and `TRACE~name` a message instruction, as
[the kinds rule](r:instr.index.kinds) says; neither sets a trace setting.
A null value is the setting `N`. The
expression ends the clause, so `TRACE VALUE 'l' 'x'` takes the value `l x`,
which is the setting `L`.

```rexx
r = 'I'
trace value r
say trace()
trace value 'a' || 'c'
say trace()
trace (r)
say trace()
trace ('E')
say trace()
trace value ''
say trace()
trace value 'l' 'x'
say trace()
```

```output
I
A
I
E
N
L
```

```rexx
call try "trace (r) || 'x'"
call try "trace ('r') 'x'"
call try "trace \'r'"
call try "trace = 'r'"
call try "trace~length"
call try "trace value .array~of('r')"
call try "trace value .array~new"
call try "trace value .nil"
exit
try: procedure
  signal on syntax name e
  interpret arg(1)
  say arg(1) 'set' trace()
  return
e: say arg(1) condition('o')~code
  return
```

```output
trace (r) || 'x' set R
trace ('r') 'x' set R
trace \'r' 34.901
trace = 'r' set N
trace~length set N
trace value .array~of('r') set R
trace value .array~new set N
trace value .nil 24.1
```

r[instr.trace.form.bare]
`TRACE` with nothing after it sets `N`, and so does the null string in any
form of the instruction. Where interactive tracing is on, a setting is
ignored, as [the instruction rule](r:bif.trace.instruction) of the function
says, except in a line typed at a stop ([the rule
there](r:env.debugging.input.trace)); a number in the program still raises the
error of [the number rule](r:instr.trace.number).

```rexx
trace r
say trace()
trace
say trace()
```

```output
R
N
```

r[instr.trace.form.interactive]
A question mark before the setting, or alone, turns interactive tracing on or
off in the way of [the prefix rule](r:bif.trace.prefix): `TRACE ?` alone flips
it and leaves the letter. In the program the instruction cannot turn
interactive tracing off, which the function can; in a line typed at a stop it
can ([the rule there](r:env.debugging.input.trace)). What a stop reads and
what each kind of line does is specified in [the debugging
chapter](r:env.debugging.read); a program run with no input at all goes on
after each stop.

```rexx
trace ?r
say trace()
call trace '?'
say trace()
trace ?
say trace()
```

```output
?R
R
?R
```

r[instr.trace.number]
A setting that is a whole number, written as a symbol, as a string or as the
value of an expression, with a sign and blanks around it as a number may have,
raises `SYNTAX 24.901` in the program. In a line typed at a stop it has a
meaning, as [the debugging rule](r:env.debugging.input.number) says. A value
that is not a whole number is not numeric here and is judged by [the letter
rule](r:bif.trace.letter) as any other, so `1.5` raises `SYNTAX 24.1`, as does
`.5`. A sign directly after TRACE, followed by one symbol or string, makes a
signed number of it: a whole number raises `SYNTAX 24.901`, and any other
operand raises `SYNTAX 26.7`. A parenthesis after the sign raises
`SYNTAX 35.1`, and data after the number raises `SYNTAX 21.906`. A sign alone
is no number: `TRACE -` is the bare form, and `TRACE +` and a second sign
after the first raise `SYNTAX 35.1`.

```rexx
call try '5'
call try '-3'
call try '007'
call try ' 5 '
call try '1.0'
call try '1e1'
call try '1.5'
call try '.5'
exit
try: procedure
  signal on syntax name e
  trace value arg(1)
  say arg(1) 'set'
  return
e: say arg(1) condition('o')~code
  return
```

```output
5 24.901
-3 24.901
007 24.901
 5  24.901
1.0 24.901
1e1 24.901
1.5 24.1
.5 24.1
```

```rexx
call try 'trace -3'
call try 'trace + 5'
call try "trace -'r'"
call try 'trace -3.5'
call try 'trace -(3)'
call try 'trace -3 x'
call try 'trace -'
call try 'trace +'
call try 'trace - -3'
exit
try: procedure
  signal on syntax name e
  interpret arg(1)
  say arg(1) 'set'
  return
e: say arg(1) condition('o')~code
  return
```

```output
trace -3 24.901
trace + 5 24.901
trace -'r' 26.7
trace -3.5 26.7
trace -(3) 35.1
trace -3 x 21.906
trace - set
trace + 35.1
trace - -3 35.1
```

r[instr.trace.invalid]
A setting that is neither a number nor [valid](r:bif.trace.error) raises
`SYNTAX 24.1`. A letter that is valid but is
followed by anything else is no error, so `a5` is `A`.

```rexx
call try 'x'
call try '? 5'
call try 'a5'
call try 'resultsx'
exit
try: procedure
  signal on syntax name e
  trace value arg(1)
  say arg(1) 'set' trace()
  return
e: say arg(1) condition('o')~code
  return
```

```output
x 24.1
? 5 24.1
a5 set A
resultsx set R
```

r[instr.trace.syntax]
Data after the setting, other than the expression of VALUE or the rest of a
clause that starts as [the value rule](r:instr.trace.form.value) says, raises
`SYNTAX 21.906`. VALUE with no expression raises `SYNTAX 35.916`. Both are
found when the program is read, so a program file that has one writes nothing
and ends with the return code of the error, and the subcode shows only in
INTERPRET text. The message of `SYNTAX 24.1` for a setting that is none names
its first letter, without a question mark before it.

```rexx
say 'not run'
trace results extra
```

```output rc=235
```

```rexx
say 'not run'
trace value
```

```output rc=221
```

```rexx
call try 'trace results extra'
call try 'trace value'
call try 'trace'
call try 'trace ?xyz'
exit
try: procedure
  signal on syntax name e
  interpret arg(1)
  say arg(1) 'ok'
  return
e: say arg(1) condition('o')~code
  return
```

```output
trace results extra 21.906
trace value 35.916
trace ok
trace ?xyz 24.1
```

## When it takes effect

r[instr.trace.effect]
A clause is traced with the setting that was in force when it began. The
TRACE clause itself is therefore traced under the old setting and not the new
one: `TRACE R` after `N` shows nothing, and `TRACE N` after `R` is the last
line shown. The setting is in force from the next clause on.

```rexx
.traceoutput~destination(.output)
trace r
x = 1
trace n
x = 2
```

```output
     3 *-* x = 1
       >>>   "1"
     4 *-* trace n
```

r[instr.trace.scope]
The instruction changes the setting that the TRACE function reports and
changes, and the setting has [the same scope](r:bif.trace.scope): an internal
routine starts with the caller's setting and the caller has its own back when
the routine returns, wherever the routine changed it.

```rexx
trace r
call sub
say 'caller' trace()
exit
sub:
  say 'sub' trace()
  trace i
  say 'sub' trace()
  return
```

```output
sub R
sub I
caller R
```

## Where the lines go

r[instr.trace.destination]
Every trace line is written by sending the message `LINEOUT` to the object
that the environment symbol `.TRACEOUTPUT` holds, with one argument, an object
whose string value is the line without a line end. The `.TRACEOUTPUT` object
is a monitor, and by default it writes to the error stream, so a program that
traces shows nothing on its standard output. A program sets another
destination with the message `DESTINATION` to `.TRACEOUTPUT`: any object that
understands `LINEOUT` will do, and `.OUTPUT` sends the lines to standard
output. A destination that raises a condition for a line refuses it: the line
is written to standard output, and the condition is raised in the program, as
it would be by the clause the line traces. If the destination refuses the
clause's opening line, the clause does not run.

```rexx
trace r
x = 1
say 'done'
```

```output
done
```

```rexx
.traceoutput~destination(.sink~new)
trace r
x = 1
trace n
exit
::class sink
::method lineout
  use arg line
  .output~lineout('got <'line'>')
  return 0
```

```output
got <     3 *-* x = 1>
got <       >>>   "1">
got <     4 *-* trace n>
```

```rexx
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
say 'a'
exit
e: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 1 then raise syntax 93.900
  return 0
```

```output
     5 *-* say 'a'
caught 93.900
```

## The format of a line

r[instr.trace.line]
A line that shows a clause has the line number right-aligned in six columns,
a blank, the flag `*-*`, a blank, [the indentation](r:instr.trace.indent) and
the text of the clause. The line
number is the program line on which the clause starts, and clauses that share
a line share its number. A clause run by INTERPRET carries the line number of
the INTERPRET clause, and its text is the text of the string.

```rexx
.traceoutput~destination(.output)
trace r
x  =  3
y = x + 4 ; z = 'a'  'b'
-- 5
-- 6
-- 7
-- 8
-- 9
w = 10
```

```output
     3 *-* x  =  3
       >>>   "3"
     4 *-* y = x + 4 ;
       >>>   "7"
     4 *-* z = 'a'  'b'
       >>>   "a b"
    10 *-* w = 10
       >>>   "10"
```

```rexx
.traceoutput~destination(.output)
trace r
interpret 'x = 1; y = 2'
```

```output
     3 *-* interpret 'x = 1; y = 2'
       >>>   "x = 1; y = 2"
     3 *-* x = 1;
       >>>   "1"
     3 *-* y = 2
       >>>   "2"
```

r[instr.trace.text]
The text of a clause is shown as it was written, from its first token on: the
blanks between tokens are kept, a comment between tokens is kept, a comment
before the first token and a line end are not, and a clause that ends with a
semicolon shows the semicolon. A comment before that semicolon is shown, and
one after it is not. A comment after the last token on its line, with no
semicolon after it, is kept. A clause that ran over several lines, by a
continuation or by a comment, is shown on one line with the line ends
removed, the comma of a continuation and the blanks that begin the next line
kept, and carries the number of its first line. The text of an IF or WHEN
clause ends before THEN, so it keeps the blanks that stood before THEN.

```rexx
.traceoutput~destination(.output)
trace r
/* lead */ a  =  1 /* mid */ + 2 ;
b = 3 +,
    4
c = 5   /* tail */
```

```output
     3 *-* a  =  1 /* mid */ + 2 ;
       >>>   "3"
     4 *-* b = 3 +,    4
       >>>   "7"
     6 *-* c = 5   /* tail */
       >>>   "5"
```

```rexx
.traceoutput~destination(.output)
trace r
n = 1
if n=1 then nop
if (n=1)then nop
g = 7 ; -- after the semicolon
c = 3 /* before */ ;
f = 6 /* two
  lines */ + 1
```

```output
     3 *-* n = 1
       >>>   "1"
     4 *-* if n=1 
       >>>   "1"
     4 *-*   then
     4 *-*     nop
     5 *-* if (n=1)
       >>>   "1"
     5 *-*   then
     5 *-*     nop
     6 *-* g = 7 ;
       >>>   "7"
     7 *-* c = 3 /* before */ ;
       >>>   "3"
     8 *-* f = 6 /* two  lines */ + 1
       >>>   "7"
```

r[instr.trace.text.error]
The report of an error that is found when a text is read names a line and shows
a clause, in the form of [the text rule](r:instr.trace.text): the clause that
the reading was at when it found the fault, from its first token to the
semicolon or the end of the line that ends it. When that clause is a label, it
is shown with what follows it up to there, but a label before the clause with
the fault is not shown. For a THEN or an ELSE with nothing after it where the
text ends, the semicolon after the word is shown too.

```rexx
call try 'if 1 then nop; else ;'
call try 'lab: say (1; nop'
call try 'do; lab: say 1; end'
exit
try:
  signal on syntax name e
  r = .routine~new('test', arg(1))
e: o = condition('o')
  parse value o~traceback~firstItem with '*-* ' clause
  say o~code '['clause']'
  return
```

```output
14.4 [else ;]
36.901 [say (1;]
47.2 [lab: say 1;]
```

r[instr.trace.text.error.part]
An instruction may stand in one line with a THEN, an ELSE, an OTHERWISE or a
FINALLY before it, with no semicolon between. The report of an error in it then
starts at that word, and for a THEN at the IF or WHEN when that is not ended by
a semicolon or a line end either. Two kinds of error are the exception, and
start at the instruction itself: an END whose name does not fit the block that
it closes (`SYNTAX 10.2`, `10.3`, `10.4` and `10.7`), and a SELECT that has no
WHEN (`SYNTAX 7.1`), which is found at its END, after the name of the END is
checked.

```rexx
call try 'if 1 then nop; else ;'
call try 'if 1 then nop; else say (1'
call try 'select; when 1 then nop; otherwise nop 1; end'
call try 'if 1 then nop; else end'
call try 'select; when 1 then nop; otherwise end x'
call try 'if 1 then select; end'
exit
try:
  signal on syntax name e
  interpret arg(1)
e: o = condition('o')
  parse value o~traceback~firstItem with '*-* ' clause
  say o~code '['clause']'
  return
```

```output
14.4 [else ;]
36.901 [else say (1]
21.901 [otherwise nop 1;]
10.6 [else end]
10.7 [end x]
7.1 [select;]
```

r[instr.trace.text.error.open]
A block that is still open where the text or its body of code ends is reported
at the last clause, and that clause is shown alone. An OTHERWISE or a FINALLY
that is the last clause is shown as the word by itself, with nothing that
follows it. There is one exception: when the last instruction completes
an IF that has no ELSE, and that IF is itself the instruction of a THEN or an
ELSE, the report is about what comes next. That is the directive that follows,
or else the line after the last line of the text, and then no clause is shown. A
label is no instruction for this rule.

```rexx
call try .array~of('do', 'if 1 then nop')
call try .array~of('do', 'if 1 then', 'if 1 then nop')
call try .array~of('do', 'if 1 then', 'if 1 then nop', 'else nop')
call try .array~of('do', 'if 1 then', 'if 1 then nop', '', '::routine x')
exit
try:
  signal on syntax name e
  r = .routine~new('test', arg(1))
e: o = condition('o')
  say o~code o~position
  return
```

```output
14.1 2
14.1 4
14.1 4
14.1 5
```

r[instr.trace.text.error.directive]
A directive ends the code before it. An IF or a WHEN whose THEN is still missing
is then reported at the directive (`SYNTAX 18.1` and `18.2`). A THEN, an ELSE, an
OTHERWISE or a FINALLY right before a directive is shown as the word by itself,
and the `::` may even stand in the same clause: `if 1 then ::routine r` raises
`SYNTAX 14.3`. After any other token of a clause the `::` raises `SYNTAX 35.1`,
or the error that the instruction has for what follows it.

```rexx
call try .array~of('if 1 then;', '::routine r')
call try .array~of('if 1 then ::routine r')
call try .array~of('if 1 then nop; else ::routine r')
call try .array~of('select; when 1 then nop; otherwise ::routine r')
call try .array~of('do; finally ::routine r')
call try .array~of('do; finally;')
call try .array~of('if 1 then nop; else ;')
call try .array~of('if 1', '::routine r')
call try .array~of('select; when 1;', '::routine r')
call try .array~of('do; end x')
exit
try:
  signal on syntax name e
  r = .routine~new('test', arg(1))
e: o = condition('o')
  parse value o~traceback~firstItem with '*-* ' clause
  say o~code o~position '['clause']'
  return
```

```output
14.3 1 [then]
14.3 1 [then]
14.4 1 [else]
14.901 1 [otherwise]
14.1 1 [finally]
14.1 1 [finally]
14.4 1 [else ;]
18.1 2 [::routine r]
18.2 2 [::routine r]
10.3 1 [end x]
```

r[instr.trace.result]
A line that shows a value is written below the line of its clause, with seven
blanks, a three-character flag, a blank, the indentation of the clause, two
more blanks and the value in double quotation marks. Blanks inside the quotes
are the value's own. The tab `'09'x`, the line feed `'0A'x`
and the carriage return `'0D'x` are shown as themselves, every other byte
below `'20'x` is shown as `?`, and the bytes from `'20'x` up, `'7F'x` and
`'FF'x` among them, are shown as themselves. A value that is not a string is
shown as its string value.

```rexx
.traceoutput~destination(.output)
trace r
x = ' two  blanks '
y = .array~new
z = 1.50 + 1
```

```output
     3 *-* x = ' two  blanks '
       >>>   " two  blanks "
     4 *-* y = .array~new
       >>>   "an Array"
     5 *-* z = 1.50 + 1
       >>>   "2.50"
```

```rexx
.traceoutput~destination(.sink~new)
trace r
x = 'a' || '01'x || 'b' || '09'x || '1b'x || 'c' || '7f'x || 'ff'x
trace n
exit
::class sink
::method lineout
  use arg line
  line = '' || line
  if line~pos('>>>') > 0 then say line~right(10)~c2x
  return 0
```

```output
22613F62093F637FFF22
```

r[instr.trace.result.refused]
A destination that refuses the result line of a `SAY`, assignment, `PUSH`
or `QUEUE` raises the condition before the output, write or queue insertion.

```rexx
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
say 'a'
exit
e: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 2 then raise syntax 93.900
  return 0
```

```output
       >>>   "a"
caught 93.900
```

```rexx
x = 'old'
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
x = 'new'
exit
e: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code x
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 2 then raise syntax 93.900
  return 0
```

```output
       >>>   "new"
caught 93.900 old
```

```rexx
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
push 'a'
exit
e: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code queued()
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 2 then raise syntax 93.900
  return 0
```

```output
       >>>   "a"
caught 93.900 0
```

## What a setting lists

r[instr.trace.setting.clauses]
Under `A` every clause is shown, before it runs, and nothing else about it.
`R` shows the same clauses and below each of them the final value of its
expression, with the flag `>>>`. `I` shows in addition every step of the
evaluation, with the flags that [the tag rule](r:instr.trace.tags) lists. `O`
shows nothing. The TRACE clause that ends a setting is shown under the setting
it ends, as [the effect rule](r:instr.trace.effect) says.

```rexx
.traceoutput~destination(.output)
call work 'A'
say '--'
call work 'R'
say '--'
call work 'I'
say '--'
call work 'O'
exit
work: procedure
  trace value arg(1)
  n = 2
  x = n + 1
  trace off
  return
```

```output
    12 *-*   n = 2
    13 *-*   x = n + 1
    14 *-*   trace off
--
    12 *-*   n = 2
       >>>     "2"
    13 *-*   x = n + 1
       >>>     "3"
    14 *-*   trace off
--
    12 *-*   n = 2
       >L>     "2"
       >>>     "2"
       >=>     N <= "2"
    13 *-*   x = n + 1
       >V>     N => "2"
       >L>     "1"
       >O>     "+" => "3"
       >>>     "3"
       >=>     X <= "3"
    14 *-*   trace off
--
```

r[instr.trace.setting.commands]
A command is shown by `A`, `R` and `I` with the rest of the clauses, and three
more settings show commands and nothing else. `C` shows each command before it
runs. `E` shows a command that raised [`ERROR`](r:cond.error.raise) or
[`FAILURE`](r:cond.error.failure), `F` shows one that raised `FAILURE`, and
`N` shows what `F` shows. A shown command is followed by a line with the flag
`>>>` that holds the command string that was sent, and by a line with the flag
`+++` that holds `RC(n)` and the return code, when the command raised one of
the two conditions; the return code is 30 when the environment does not exist.
Which commands raise the conditions is specified with [the commands
page](r:instr.command.status).

```rexx
.traceoutput~destination(.output)
call cmds 'C'
say '--'
call cmds 'E'
say '--'
call cmds 'F'
say '--'
call cmds 'N'
exit
cmds: procedure
  trace value arg(1)
  address system
  'exit 0'
  'exit 3'
  address nosuch
  'exit 0'
  trace off
  return
```

```output
    13 *-*   'exit 0'
       >>>     "exit 0"
    14 *-*   'exit 3'
       >>>     "exit 3"
       +++     "RC(3)"
    16 *-*   'exit 0'
       >>>     "exit 0"
       +++     "RC(30)"
--
    14 *-*   'exit 3'
       >>>     "exit 3"
       +++     "RC(3)"
    16 *-*   'exit 0'
       >>>     "exit 0"
       +++     "RC(30)"
--
    16 *-*   'exit 0'
       >>>     "exit 0"
       +++     "RC(30)"
--
    16 *-*   'exit 0'
       >>>     "exit 0"
       +++     "RC(30)"
```

r[instr.trace.setting.commands.object]
A shown command has the `RC(n)` line when its return code is a whole number
other than 0, whether or not a condition is raised for it. The return code of [a
handler written in Rexx](r:class.commandhandler.rc) can be any object: one that
is not a string is asked for its string value, as [the conversion
rule](r:conv.string.object) says, to decide whether it is such a number, and the
line shows the object as a trace line shows a value. The trace raises no
NOSTRING for an object without a string value, such as `.nil`, which has no such
line. Whether a number of more than nine digits has the line is unspecified.

```rexx
.traceoutput~destination(.output)
signal on nostring
x = .commandhandler~register('spec_trace_rc', .answers~new)
do code over .array~of(5, 0, ' 7 ', 'text', .nil, .seven~new)
  .local~code = code
  trace c
  address spec_trace_rc 'x'
  trace off
end
x = .commandhandler~deregister('spec_trace_rc')
exit
nostring: say 'not reached'
::class answers inherit CommandHandler
::method command
  return .code
::class seven
::method makestring
  return 7
```

```output
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
       +++     "RC(5)"
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
       +++     "RC( 7 )"
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
     7 *-*   address spec_trace_rc 'x'
       >>>     "x"
       +++     "RC(a SEVEN)"
```

r[instr.trace.setting.commands.options]
Where [::OPTIONS](r:dir.options.condition) makes a SYNTAX error of a
command's ERROR or FAILURE, what the command shows depends on when the
condition is raised. The interpreter's own environments ([the
shells](r:env.commands.shell), [`PATH`](r:env.commands.path) and [the
commands it runs itself](r:env.commands.inprocess)) and a handler written in C
that raises the condition through its context raise it before the command
returns: the SYNTAX error ends the clause there, so the command shows no `+++`
line, under `E`, `F` and `N` no line at all, and `.RS` keeps the value it
had. A command sent to an environment that does not exist, and one whose
condition a handler written in Rexx, a classic subcommand handler, a command
exit or a security manager reports, has the condition raised when it returns:
the command is shown with its lines as the setting says, `RC` and `.RS` are
set, and then the SYNTAX error is raised. A handler written in Rexx that
raises any other condition, NOTREADY for one, has it raised as itself, and
`::OPTIONS` does not act on it.

```rexx
.traceoutput~destination(.output)
.commandhandler~register('REXXSIDE', .rexxside~new)
.commandhandler~register('QUIET', .quiet~new)
call send 'system', 'exit 3'
call send 'system', 'a4zq_none_cmd'
call send 'nosuchenv', 'echo x'
call send 'rexxside', 'y'
call send 'quiet', 'z'
exit
send: procedure
  signal on syntax
  trace e
  address value arg(1)
  (arg(2))
  trace n
  say 'went on' rc .rs
  return
syntax:
  trace n
  say condition('o')~code rc .rs
  return
::options error syntax failure syntax notready syntax
::class rexxside subclass commandhandler
::method command
  use arg command, context
  context~raiseFailure(9)
::class quiet subclass commandhandler
::method command
  use arg command, context
  return context~raise('NotReady', 4, '')
```

```output
98.970 98 .RS
98.971 98 .RS
    14 *-*   (arg(2))
       >>>     "echo x"
       +++     "RC(30)"
98.971 98 -1
    14 *-*   (arg(2))
       >>>     "y"
       +++     "RC(9)"
98.971 98 -1
went on 4 0
```

```rexx
.traceoutput~destination(.output)
source = .array~of("signal on syntax", "address foo 'hello'", "exit",,
  "syntax: say condition('o')~code rc .rs", "::options failure syntax")
r = .routine~new('inner', source)
r~setSecurityManager(.manager~new)
r~call
::class manager
::method unknown
  return 0
::method command
  use arg info
  info~rc = 5
  info~failure = .true
  return 1
```

```output
     2 *-* address foo 'hello'
       >>>   "hello"
       +++   "RC(5)"
98.971 98 -1
```

r[instr.trace.setting.labels]
`L` shows a label clause when control reaches it: by running into it, by a
CALL of the routine it names, or by a SIGNAL to it. It shows no other clause.

```rexx
.traceoutput~destination(.output)
trace l
x = 1
fall:
y = 2
call sub
signal there
z = 3
there:
exit
sub:
  return
```

```output
     4 *-* fall:
    11 *-*   sub:
     9 *-* there:
```

> **Note.** A method or routine that traces from its first clause also writes a
> line with the flag `>I>` when it is entered and `<I<` when it returns, and the
> text of those lines names the package. The book does not specify them. A
> method or routine also traces from its first clause when the TRACE function,
> rather than the instruction, turns it on there. A program that the `rexx`
> command or an embedding runs writes neither line, whether through
> `CallProgram` or through `RexxStart` as a command, a subroutine or a function,
> while a program called as a routine does.

## The tags

r[instr.trace.tags]
The flag of a value line says what produced the value. Under `R` the value
lines carry `>>>`, the final value of an expression, a value that a `PARSE`,
`ARG`, `PULL` or `USE` instruction took from its source, and the value that a
routine returns to its caller; a message instruction and a message assignment
write no value line. The flag `>K>` marks, under `R` and `I`, the value of a
keyword's expression in `DO`, `NUMERIC`, `PARSE`, `RAISE`, `FORWARD`, `GUARD`,
`SIGNAL VALUE` and `TRACE` with a value, and a redirection of an `ADDRESS`
command; it is shown as the keyword and its value. `ADDRESS VALUE` and
`OPTIONS` write only `>>>`. `>R>` is a variable reference that `USE ARG` took,
shown as `"V" => "W"`, and is written under `R` and `I`. The `+++` line of a
command is the other kind of line of this setting. The other flags belong to
`I` alone. `>L>` is a literal and `>V>` the value of a
variable, shown as `NAME => "value"`. `>C>` is a compound variable whose tail
was substituted, shown as the substituted name, as in `S.K => "S.1"`, `>E>` an
environment symbol, and `>N>` a symbol qualified by a namespace, shown as
`NS:C => "The C class"`. `>O>` is the result of a binary operator and `>P>`
that of a prefix operator, each shown as the operator and its result, `>F>`
the result of a function call and `>M>` that of a message, shown as the name
and the result, and `>A>` an argument of a call or of a message. `>=>` is an
assignment, shown as `NAME <= "value"`, and `>.>` a value that a placeholder
period of a template took. Names are shown in upper case.

```rexx
.traceoutput~destination(.output)
trace i
s.1 = 5
k = 1
y = s.k + -abs(-2)
a = .array~new
b = a~items
parse value 'p q' with . w
numeric digits 12
```

```output
     3 *-* s.1 = 5
       >L>   "5"
       >>>   "5"
       >C>   S.1 => "S.1"
       >=>   S.1 <= "5"
     4 *-* k = 1
       >L>   "1"
       >>>   "1"
       >=>   K <= "1"
     5 *-* y = s.k + -abs(-2)
       >C>   S.K => "S.1"
       >V>   S.K => "5"
       >L>   "2"
       >P>   "-" => "-2"
       >A>   "-2"
       >F>   ABS => "2"
       >P>   "-" => "-2"
       >O>   "+" => "3"
       >>>   "3"
       >=>   Y <= "3"
     6 *-* a = .array~new
       >E>   .ARRAY => "The Array class"
       >M>   "NEW" => "an Array"
       >>>   "an Array"
       >=>   A <= "an Array"
     7 *-* b = a~items
       >V>   A => "an Array"
       >M>   "ITEMS" => "0"
       >>>   "0"
       >=>   B <= "0"
     8 *-* parse value 'p q' with . w
       >L>   "p q"
       >K>   "VALUE" => "p q"
       >>>   "p q"
       >.>   "p"
       >=>   W <= "q"
     9 *-* numeric digits 12
       >L>   "12"
       >K>   "DIGITS" => "12"
```

```rexx
.traceoutput~destination(.output)
trace r
parse value 'a b c' with p . r
call sub 1, 2
exit
sub: use arg a, b
  return a + b
```

```output
     3 *-* parse value 'a b c' with p . r
       >K>   "VALUE" => "a b c"
       >>>   "a b c"
       >>>   "a"
       >>>   "c"
     4 *-* call sub 1, 2
     6 *-*   sub:
     6 *-*   use arg a, b
       >>>     "1"
       >>>     "2"
     7 *-*   return a + b
       >>>     "3"
       >>>   "3"
     5 *-* exit
```

```rexx
.traceoutput~destination(.output)
x = .array~new
v = 4
trace r
x~append(1)
x[1] = 2
call sub >v
signal on syntax name e
raise syntax 93.900 description 'd' additional 'ad'
e: exit
sub: use arg >w
  return
```

```output
     5 *-* x~append(1)
     6 *-* x[1] = 2
     7 *-* call sub >v
    11 *-*   sub:
    11 *-*   use arg >w
       >R>     "V" => "W"
    12 *-*   return
     8 *-* signal on syntax name e
     9 *-* raise syntax 93.900 description 'd' additional 'ad'
       >K>   "SYNTAX" => "93.900"
       >K>   "DESCRIPTION" => "d"
       >K>   "ADDITIONAL" => "ad"
    10 *-* e:
    10 *-* exit
```

```rexx
.traceoutput~destination(.output)
trace i
v = 1
call sub >v
trace n
exit
sub: use arg >w
  return
```

```output
     3 *-* v = 1
       >L>   "1"
       >>>   "1"
       >=>   V <= "1"
     4 *-* call sub >v
       >O>   ">" => "V"
       >A>   "1"
     7 *-*   sub:
     7 *-*   use arg >w
       >R>     "V" => "W"
     8 *-*   return
     5 *-* trace n
```

```rexx
.traceoutput~destination(.output)
trace i
trace value 'r'
trace ('n')
```

```output
     3 *-* trace value 'r'
       >L>   "r"
       >K>   "VALUE" => "r"
     4 *-* trace ('n')
       >K>   "VALUE" => "n"
```

```rexx
lib = 'spec-trace-lib.tmp'
use = 'spec-trace-use.tmp'
call sysfiledelete lib
call sysfiledelete use
call lineout lib, '::class c public'
call lineout lib, '::routine pub public'
call lineout lib, '  return 1'
call lineout lib
call lineout use, 'trace i'
call lineout use, 'x = ns:c~new'
call lineout use, 'y = ns:pub()'
call lineout use, 'trace n'
call lineout use, "::requires '"lib"' namespace ns"
call lineout use
.traceoutput~destination(.sink~new)
call (use)
call sysfiledelete lib
call sysfiledelete use
::class sink
::method lineout
  use arg line
  line = '' || line
  if line~pos('>N>') > 0 | line~pos('>F>') > 0 then .output~lineout(line)
  return 0
```

```output
       >N>   NS:C => "The C class"
       >F>   PUB => "1"
```

## Indentation

r[instr.trace.compound.raised]
A reference to a compound variable that raises `NOVALUE`, or `SYNTAX 98.986`
under `::OPTIONS NOVALUE SYNTAX`, writes no `>C>` line: the line is written
only once the reference has a value, from the variable or from `.local`'s
`NOVALUE` handler.

```rexx
.traceoutput~destination(.output)
trace i
signal on novalue
k = 1
x = s.k
exit
novalue:
trace n
say condition('d')
```

```output
     3 *-* signal on novalue
     4 *-* k = 1
       >L>   "1"
       >>>   "1"
       >=>   K <= "1"
     5 *-* x = s.k
     7 *-* novalue:
     8 *-* trace n
S.1
```

r[instr.trace.indent]
The text of a clause is indented by two blanks for each level of nesting. A
level is added inside a DO group or loop, after THEN or ELSE, after WHEN or
OTHERWISE, and for each active internal call. THEN, ELSE, WHEN and OTHERWISE
are shown on a line of their own, one level in from the IF or SELECT, and the
clause after them one level further. DO, SELECT and the IF clause stand at the
level of their surroundings, and the END that closes a DO or a SELECT stands
there too. The lines of values are indented by the level of their clause and
two blanks more. The label of an internal routine and the clauses of its body
are shown one level deeper than the CALL that started it.

```rexx
.traceoutput~destination(.output)
trace r
n = 2
do
  if n = 2 then do
    select
      when n = 1 then nop
      otherwise
        m = n
    end
  end
  call f
end
exit
f:
  i = 1
  return
```

```output
     3 *-* n = 2
       >>>   "2"
     4 *-* do
     5 *-*   if n = 2 
       >>>     "1"
     5 *-*     then
     5 *-*       do
     6 *-*         select
     7 *-*           when n = 1 
       >>>             "0"
     8 *-*           otherwise
     9 *-*             m = n
       >>>               "2"
    10 *-*         end
    11 *-*       end
    12 *-*   call f
    15 *-*     f:
    16 *-*     i = 1
       >>>       "1"
    17 *-*     return
    13 *-* end
    14 *-* exit
```

r[instr.trace.indent.signal]
A SIGNAL sets the level to zero, so the clauses after it are shown from the
left margin, also when the SIGNAL stood in a DO group or in a called routine.
A condition that [SIGNAL ON](r:cond.traps.signal) traps does the same.

```rexx
.traceoutput~destination(.output)
trace r
call f
c = 3
exit
f:
  do
    d = 4
    signal g
  end
g:
  e = 5
  return
```

```output
     3 *-* call f
     6 *-*   f:
     7 *-*   do
     8 *-*     d = 4
       >>>       "4"
     9 *-*     signal g
    11 *-* g:
    12 *-* e = 5
       >>>   "5"
    13 *-* return
     4 *-* c = 3
       >>>   "3"
     5 *-* exit
```

```rexx
.traceoutput~destination(.output)
trace r
signal on syntax name trap
call f
exit
f:
  do
    x = 1 / 0
  end
trap:
  z = 1
```

```output
     3 *-* signal on syntax name trap
     4 *-* call f
     6 *-*   f:
     7 *-*   do
     8 *-*     x = 1 / 0
    10 *-* trap:
    11 *-* z = 1
       >>>   "1"
```

r[instr.trace.indent.landing]
A SIGNAL or a CALL to a label inside a DO group, a loop, or an OTHERWISE,
CATCH or FINALLY body does not open the blocks the label stands in, so the
clauses after the label are shown without their indent. After a SIGNAL they
start from the left margin, and after a CALL one level in from the CALL, as for
any internal routine. A block that a later clause opens adds its level as
usual. A clause there that raises an error is shown at the same indent in the
condition's traceback and in the error report, as the third and fourth
examples show.

```rexx
.traceoutput~destination(.output)
trace r
signal on syntax
signal there
exit
do
  do
    if 0 then nop
    there: x = 1
    if x then do
      y = 2
    end
  end
end
syntax: say condition('o')~code
```

```output
     3 *-* signal on syntax
     4 *-* signal there
     9 *-* there:
     9 *-* x = 1
       >>>   "1"
    10 *-* if x 
       >>>   "1"
    10 *-*   then
    10 *-*     do
    11 *-*       y = 2
       >>>         "2"
    12 *-*     end
    13 *-* end
    15 *-* syntax:
    15 *-* say condition('o')~code
       >>>   "10.1"
10.1
```

```rexx
.traceoutput~destination(.output)
trace r
signal on syntax
call there
exit
do
  do
    if 0 then nop
    there: say 'called'
  end
end
syntax: say condition('o')~code
```

```output
     3 *-* signal on syntax
     4 *-* call there
     9 *-*   there:
     9 *-*   say 'called'
       >>>     "called"
called
    10 *-*   end
    12 *-* syntax:
    12 *-* say condition('o')~code
       >>>   "10.1"
10.1
```

```rexx
signal on syntax
signal there
exit
do
  do
    if 0 then nop
    there: x = 1
    y = 2 + 'a'
  end
end
syntax: say condition('o')~traceback~firstItem
```

```output
     8 *-* y = 2 + 'a'
```

```rexx
.traceoutput~destination(.echoes~new)
signal there
exit
do
  do
    if 0 then nop
    there: x = 1
    y = 2 + 'a'
  end
end
::class echoes
::method unknown
  use arg name, args
  if pos('*-*', args[1]) > 0 then .output~lineout(args[1])
```

```output rc=215
     8 *-* y = 2 + 'a'
```

## Concurrent activities

r[instr.trace.concurrent]
Each activity traces with its own setting and its own indentation, and the
lines of one activity reach the destination in the order that activity wrote
them. How the lines of two activities that trace at the same time are
interleaved is not specified, as Deviation 7 says.

```rexx
sink = .sink~new
.traceoutput~destination(sink)
m = .worker~new~start('run')
trace r
a1 = 1
a2 = 2
trace n
m~result
.traceoutput~destination(.output)
say 'main:'
do l over sink~lines
  if pos('*-* a', l) > 0 then say word(l, 1) word(l, 3)
end
say 'worker:'
do l over sink~lines
  if pos('*-* b', l) > 0 then say word(l, 1) word(l, 3)
end
::class sink
::method init
  expose lines
  lines = .array~new
::method lines
  expose lines
  return lines
::method lineout
  expose lines
  use arg l
  lines~append('' || l)
  return 0
::class worker
::method run
  trace r
  b1 = 1
  b2 = 2
  trace n
  return 1
```

```output
main:
5 a1
6 a2
worker:
33 b1
34 b2
```

## The activity that delivers a line

r[instr.trace.delivery.owner]
The destination's `LINEOUT` runs as part of the activity that wrote the line,
with everything that activity owns. A guarded message that the destination
sends to an object whose guard the traced code holds does not wait for it.

```rexx
.local~o = .obj~new
.local~n = 0
.traceoutput~destination(.sink~new)
.local~o~go
.traceoutput~destination(.output)
say 'done' .local~n
::class obj
::method go
  trace r
  x = 1
  trace off
::method poke
  .local~n = .local~n + 1
::class sink
::method lineout
  .local~o~poke
  return 0
```

```output
done 4
```

r[instr.trace.delivery.mutex]
A mutex semaphore that the traced code holds is acquired again by the
destination without waiting, and the traced code still owns it after the line.
In the example a second activity asks for the semaphore while the destination
holds it and while the traced code does. It gets it only when the traced code
lets go.

```rexx
.local~m = .mutexsemaphore~new
.traceoutput~destination(.sink~new)
c = .other~new~start('run')
.local~m~acquire
trace r
x = 1
trace off
say 'emitter after line'
call SysSleep 0.3
say 'emitter releasing'
.local~m~release
say 'c' c~result
.traceoutput~destination(.output)
::class other
::method run
  call SysSleep 0.1
  .local~m~acquire
  say 'C got mutex'
  .local~m~release
  return 'ok'
::class sink
::method lineout
  .local~m~acquire
  call SysSleep 0.2
  .local~m~release
  return 0
```

```output
emitter after line
emitter releasing
C got mutex
c ok
```

r[instr.trace.delivery.mutex.release]
A destination that releases such a semaphore without acquiring it releases one
level of the traced code's hold. When that was the last level, the traced code
no longer holds it: another activity can take it, and the traced code's end
does not release it again. In the first example A's destination releases the
semaphore, C acquires it, and A ends while C holds it. In the second A has
acquired it twice, so after the destination's release C cannot take it and A
can release it once more.

```rexx
.local~m = .mutexsemaphore~new
.local~traced = .eventsemaphore~new
.local~held = .eventsemaphore~new
.local~go = .eventsemaphore~new
a = .a~new~start('run')
.traced~wait
c = .c~new~start('run')
say 'a' a~result
say 'main acquire(0)' .m~acquire(0)
.go~post
say 'c' c~result
::class a
::method run
  .m~acquire
  .traceoutput~destination(.sink~new)
  trace r
  x = 1
  trace off
  .traceoutput~destination(.output)
  .traced~post
  .held~wait
  return 'ended'
::class c
::method run
  say 'c acquire' .m~acquire(0)
  .held~post
  .go~wait
  return 'release' .m~release
::class sink
::method lineout
  .m~release
  return 0
```

```output
c acquire 1
a ended
main acquire(0) 0
c release 1
```

```rexx
.local~m = .mutexsemaphore~new
.local~traced = .eventsemaphore~new
.local~go = .eventsemaphore~new
.local~lines = 0
a = .a~new~start('run')
.traced~wait
say 'c acquire(0)' .c~new~start('run')~result
.go~post
say 'a' a~result
::class a
::method run
  .m~acquire
  .m~acquire
  .traceoutput~destination(.sink~new)
  trace r
  x = 1
  trace off
  .traceoutput~destination(.output)
  .traced~post
  .go~wait
  return 'release' .m~release .m~release
::class c
::method run
  return .m~acquire(0)
::class sink
::method lineout
  .local~lines = .lines + 1
  if .lines = 1 then .m~release
  return 0
```

```output
c acquire(0) 0
a release 1 0
```

r[instr.trace.delivery.context]
While the destination runs, the code that wrote the line is still active. The
frames of `.CONTEXT~STACKFRAMES` in the destination are the destination's own
first, then the frames of the traced code, and so are the `STACKFRAMES` of a
condition raised in the destination. A context object that the traced code
kept reads that code's variables.

```rexx
.local~first = .true
.traceoutput~destination(.sink~new)
call outer
.traceoutput~destination(.output)
::routine outer
  call inner
::routine inner
  trace r
  x = 1
  trace off
::class sink
::method lineout
  if .local~first then do
    .local~first = .false
    do fr over .context~stackFrames
      if fr~type = 'METHOD' | fr~type = 'ROUTINE' then
        if fr~name \= 'UNKNOWN' then say fr~type fr~name
    end
  end
  return 0
```

```output
METHOD LINEOUT
ROUTINE INNER
ROUTINE OUTER
```

```rexx
.local~acc = .array~new
.traceoutput~destination(.sink~new)
call go
.traceoutput~destination(.output)
do l over .local~acc
  say l
end
::routine go
  y = 7
  .local~ctx = .context
  trace r
  x = 42
  trace off
::class sink
::method lineout
  if pos('x = 42', arg(1)) > 0 then do
    v = .local~ctx~variables
    .local~acc~append('Y' v~at('Y') 'items' v~items)
    .local~acc~append('name' .local~ctx~name)
  end
  return 0
```

```output
Y 7 items 1
name GO
```

```rexx
.local~done = .false
.traceoutput~destination(.sink~new)
call outer
.traceoutput~destination(.output)
::routine outer
  call inner
::routine inner
  trace r
  x = 1
  trace off
::class sink
::method lineout
  signal on syntax name e
  if \.local~done then do
    .local~done = .true
    y = 1/0
  end
  return 0
e:
  do fr over condition('O')~stackFrames
    if fr~type = 'METHOD' | fr~type = 'ROUTINE' then
      if fr~name \= 'UNKNOWN' then say fr~type fr~name
  end
  return 0
```

```output
METHOD LINEOUT
ROUTINE INNER
ROUTINE OUTER
```

r[instr.trace.delivery.thread]
Delivering a line takes no thread number (#1049). `.CONTEXT~THREAD` in the
destination answers the thread of the activity that wrote the line, and so
does the destination's context when another activity reads its `THREAD`. The
activities of the program are numbered as they would be if no line had been
delivered. In the second example the destination keeps its `.CONTEXT` and
waits, and a started activity reads that context's `THREAD` meanwhile.

```rexx
.local~seen = .array~new
.traceoutput~destination(.sink~new)
trace r
x = 1
trace off
o = .w~new
say 'started' o~start('t')~result
trace r
z = 3
trace off
say 'again' o~start('t')~result
.traceoutput~destination(.output)
do l over .local~seen
  say l
end
::class w
::method t
  trace r
  y = 2
  trace off
  return .context~thread
::class sink
::method lineout
  use arg v
  if pos('*-*', v~traceline) > 0 then
    .local~seen~append('line' v~thread 'destination' .context~thread)
  return 0
```

```output
started 2
again 2
line 1 destination 1
line 1 destination 1
line 2 destination 2
line 2 destination 2
line 1 destination 1
line 1 destination 1
line 2 destination 2
line 2 destination 2
```

```rexx
.environment~go = 0
.traceoutput~destination(.sink~new)
r = .reader~new~start('read')
trace r
x = 1
trace off
.traceoutput~destination(.output)
say 'reader' r~result
say 'next' .w~new~start('t')~result
::class reader
::method read
  do while .environment~go = 0
    call SysSleep 0.01
  end
  t = .local~ctx~thread
  .environment~go = 2
  return t
::class w
::method t
  return .context~thread
::class sink
::method lineout
  if .environment~go = 0 then do
    .local~ctx = .context
    .environment~go = 1
    do while .environment~go = 1
      call SysSleep 0.01
    end
  end
  return 0
```

```output
reader 1
next 2
```

r[instr.trace.delivery.wait]
An activity that waits while a line of its own is delivered is not out of the
program: a store that another activity makes to a variable a traced `GUARD WHEN`
waits on, while the line is delivered, is not lost, and the wait ends.

```rexx
o = .obj~new
.traceoutput~destination(.sink~new)
w = o~start('waiter')
call SysSleep 0.2
o~setflag
say 'waiter' w~result
.traceoutput~destination(.output)
::class obj
::method init
  expose flag
  flag = 0
::method setflag unguarded
  expose flag
  flag = 1
::method waiter
  expose flag
  trace r
  guard on when flag = 1
  trace off
  return 'ended'
::class sink
::method lineout
  call SysSleep 0.3
  return 0
```

```output
waiter ended
```

r[instr.trace.delivery.others]
The destination can wait for what another activity does, and the other
activities run while it waits, a guarded `LINEOUT` holding its guard included.
In the first example the destination's guarded `LINEOUT` loops until a started
activity sets a variable; in the second two activities trace into one guarded
destination that sleeps in each `LINEOUT`, and every line of both is
delivered. In what order the lines of the two activities reach the destination
is not specified.

```rexx
.environment~flag = 0
.traceoutput~destination(.sink~new)
m = .setter~new~start('go')
say 'start'
trace r
x = 1
trace off
.traceoutput~destination(.output)
say 'done' m~result
::class sink
::method lineout guarded
  do while .environment~flag \= 1; end
  return 0
::class setter
::method go
  call syssleep 0.2
  .environment~flag = 1
  return 'set'
```

```output
start
done set
```

```rexx
s = .sink~new
.traceoutput~destination(s)
a = .w~new~start('go', 'A')
b = .w~new~start('go', 'B')
say a~result b~result
.traceoutput~destination(.output)
say 'A' s~count('A') 'B' s~count('B')
::class w
::method go
  use arg n
  trace r
  x = n
  y = n
  trace off
  return n
::class sink
::method init
  expose lines
  lines = .array~new
::method lineout guarded
  expose lines
  call SysSleep 0.01
  lines~append(arg(1)~traceLine)
  return 0
::method count unguarded
  expose lines
  use arg n
  c = 0
  do l over lines
    if l~pos('"'n'"') > 0 then c += 1
  end
  return c
```

```output
A B
A 2 B 2
```

r[instr.trace.delivery.depth]
The destination runs on top of the activity's own nesting of calls, so a
destination that recurses reaches a smaller depth before the nesting limit
([`11.1`](r:expr.index.nesting)) when the code that wrote the line is itself nested
deeper. The example compares a line written at the top of the program with one
written 5000 calls down, and shows a loss of most of the 5000.

```rexx
.traceoutput~destination(.sink~new)
call nest 0
top = .local~dep
call nest 5000
deep = .local~dep
.traceoutput~destination(.output)
say (top - deep) > 3000
exit
nest: procedure
  parse arg n
  if n > 0 then do
    call nest n - 1
    return
  end
  trace r
  x = 1
  trace off
  return
::class sink
::method lineout
  signal on syntax name e
  if pos('x = 1', arg(1)) > 0 then do
    .local~dep = 0
    call dive 1000000
  end
  return 0
  e: return 0
::routine dive
  .local~dep = .local~dep + 1
  if arg(1) > 1 then call dive arg(1) - 1
```

```output
1
```

r[instr.trace.result.parse-value.refused]
A destination that refuses the `VALUE` keyword line of `PARSE VALUE` raises
the condition before the string conversion and template assignments.

```rexx
x = 'old'
.traceoutput~destination(.sink~new)
signal on syntax name e
trace o
trace r
parse value 'new' with x
exit
e: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code x
::class sink
::method init
  expose n
  n = 0
::method lineout
  expose n
  n = n + 1
  if n = 2 then raise syntax 93.900
  return 0
```

```output
       >K>   "VALUE" => "new"
caught 93.900 old
```

r[instr.trace.loop.header.refused]
If the destination refuses a keyword line while a loop header is being set
up, the condition is raised before that operand is checked or any later
header expression is evaluated. The loop does not start. In a [controlled
loop](r:instr.do.control), the interpreter does not perform the initial
assignment to the control variable. Effects that occurred before the
refusal are not undone: if the refused line announces the [COUNTER
reset](r:instr.do.counter), the counter is already zero.

```rexx
x = 40
.local~ran = 0
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
do x = 1 to x + 1 by mark()
  nop
end
exit
caught: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code x .local~ran
exit
mark: .local~ran = 1; return 1
::class sink
::method lineout
  use arg line
  if pos('>K>', line) > 0 & pos('"TO"', line) > 0 then raise syntax 93.900
  return 0
```

```output
       >K>   "TO" => "41"
caught 93.900 40 0
```

```rexx
x = 40
n = 99
.local~ran = 0
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
do counter n x = mark() to 2
  nop
end
exit
caught: trace o
.traceoutput~destination(.output)
say 'caught' condition('o')~code x n .local~ran
exit
mark: .local~ran = 1; return 1
::class sink
::method lineout
  use arg line
  if pos('>K>', line) > 0 & pos('"COUNTER"', line) > 0 then raise syntax 93.900
  return 0
```

```output
       >K>   "COUNTER" => "0"
caught 93.900 40 0 0
```

## Deviations

r[instr.trace.deviation.0]
correxxt indents by the block structure alone, as [the indentation
rule](r:instr.trace.indent) says, leaving out the blocks a SIGNAL or a CALL to
a label inside them did not open, as [the landing
rule](r:instr.trace.indent.landing) says. ooRexx drops one level too many when a loop
ends because its test failed, and the lines after the loop stand one level
short until a construct around it restores the level. The example shows the
correxxt output; ooRexx shows the clause `x = 1` at the left margin.

```rexx
.traceoutput~destination(.output)
trace r
do
  do i = 1 to 2
    nop
  end
  x = 1
end
y = 2
```

```output
     3 *-* do
     4 *-*   do i = 1 to 2
       >K>     "TO" => "2"
     5 *-*     nop
     6 *-*   end
     4 *-*   do i = 1 to 2
       >>>       "1"
       >>>       "2"
     5 *-*     nop
     6 *-*   end
     4 *-*   do i = 1 to 2
       >>>       "2"
       >>>       "3"
     7 *-*   x = 1
       >>>     "1"
     8 *-* end
     9 *-* y = 2
       >>>   "2"
```

r[instr.trace.deviation.7]
The order in which the lines of two activities that trace at once reach the
destination is not specified; correxxt gives one of the orders ooRexx can
give. [The rule above](r:instr.trace.concurrent) is what a program may rely
on, together with the count of the lines, which does not depend on the order.

```rexx
sink = .sink~new
.traceoutput~destination(sink)
m = .worker~new~start('run')
trace r
a1 = 1
trace n
m~result
.traceoutput~destination(.output)
n = 0
do l over sink~lines
  if pos('*-*', l) > 0 then n = n + 1
end
say n 'clause lines'
::class sink
::method init
  expose lines
  lines = .array~new
::method lines
  expose lines
  return lines
::method lineout
  expose lines
  use arg l
  lines~append('' || l)
  return 0
::class worker
::method run
  trace r
  b1 = 1
  trace n
  return 1
```

```output alike
4 clause lines
```

r[instr.trace.result.address-value.refused]
A destination that refuses the result line of `ADDRESS VALUE`, or of
`ADDRESS (expression)`, raises the condition before the active environment
changes: `ADDRESS()` still answers the environment the clause began with.

```rexx
x = 'oldx'
y = 'oldy'
address 'BAR'
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
address value 'FOO'
trace off
say 'uncaught' address() x y
exit
caught: trace off
.traceoutput~destination(.output)
say 'caught' condition('o')~code address() x y
exit
::class sink
::method lineout
 use arg line
 if pos('>>>', line) > 0 & pos('"FOO"', line) > 0 then raise syntax 93.900
 return 0
```

```output
       >>>   "FOO"
caught 93.900 BAR oldx oldy
```

r[instr.trace.result.parse.refused]
A destination that refuses a line `PARSE` traces while it assigns raises the
condition before the next target is assigned. A refused `VAR` keyword line
or line of the source string stops it before any target; a refused `>=>` or
`>>>` line of a target keeps that target's assignment; a refused `>.>` line
of a placeholder stops it before the next target; a refused line of a
pattern stops it before the targets to the pattern's left. This is separate
from refusal of the [`VALUE` keyword
line](r:instr.trace.result.parse-value.refused), which comes before the
string conversion.

```rexx
x = 'oldx'
y = 'oldy'
address 'BAR'
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
parse value 'a b' with x y
trace off
say 'uncaught' address() x y
exit
caught: trace off
.traceoutput~destination(.output)
say 'caught' condition('o')~code address() x y
exit
::class sink
::method lineout
 use arg line
 if pos('>>>', line) > 0 & pos('"a"', line) > 0 then raise syntax 93.900
 return 0
```

```output
       >>>   "a"
caught 93.900 BAR a oldy
```

```rexx
s = 'a b'
x = 'oldx'
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
parse var s x .
exit
caught: trace off
.traceoutput~destination(.output)
say 'caught' condition('o')~code x
exit
::class sink
::method lineout
 use arg line
 if pos('>>>', line) > 0 & pos('"a b"', line) > 0 then raise syntax 93.900
 return 0
```

```output
       >>>   "a b"
caught 93.900 oldx
```

```rexx
d = ','
x = 'oldx'
y = 'oldy'
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace r
parse value 'a,b' with x (d) y
exit
caught: trace off
.traceoutput~destination(.output)
say 'caught' condition('o')~code x y
exit
::class sink
::method lineout
 use arg line
 if pos('>>>', line) > 0 & pos('","', line) > 0 then raise syntax 93.900
 return 0
```

```output
       >>>   ","
caught 93.900 oldx oldy
```

```rexx
x = 'oldx'
z = 'oldz'
.traceoutput~destination(.sink~new)
signal on syntax name caught
trace i
parse value 'a b c' with x . z
exit
caught: trace off
.traceoutput~destination(.output)
say 'caught' condition('o')~code x z
exit
::class sink
::method lineout
 use arg line
 if pos('>.>', line) > 0 then raise syntax 93.900
 return 0
```

```output
       >.>   "b"
caught 93.900 a oldz
```

r[instr.trace.deviation.268]
The text of an IF or WHEN clause ends before THEN, as [the text
rule](r:instr.trace.text) says, also where a continuation puts THEN on the next
line (Deviation 268). ooRexx shows `if 1,then say 'x'` for the first clause of
the example, because its THEN is the first character of the line, and shows the
second as correxxt does.

```rexx
.traceoutput~destination(.output)
trace r
if 1,
then say 'x'
if 1,
  then nop
```

```output
     3 *-* if 1,
       >>>   "1"
     4 *-*   then
     4 *-*     say 'x'
       >>>       "x"
x
     5 *-* if 1,  
       >>>   "1"
     6 *-*   then
     6 *-*     nop
```

r[instr.trace.deviation.269]
A SIGNAL that runs in the text of an INTERPRET sets the level to zero as [any
other](r:instr.trace.indent.signal) does (Deviation 269). ooRexx keeps the level
of the INTERPRET clause, so it shows the clauses from the label on one level
further to the right in the example.

```rexx
.traceoutput~destination(.output)
trace r
do
  interpret 'signal here'
end
here: say 'a'
```

```output
     3 *-* do
     4 *-*   interpret 'signal here'
       >>>     "signal here"
     4 *-*   signal here
     6 *-* here:
     6 *-* say 'a'
       >>>   "a"
a
```
