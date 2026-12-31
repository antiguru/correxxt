/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* What a command and a stream answer on Windows. Each failed check ends the program with its
   number. */
/* spec: env.commands.windows.rc */
address cmd 'exit 127'
if rc <> 127 | .rs <> 1 then exit 1
address cmd 'exit 3'
if rc <> 3 | .rs <> 1 then exit 2
address path ''
if rc <> 1 | .rs <> -1 then exit 3
signal on failure name notStarted
address path 'correxxt-no-such-program-4711'
exit 4
notStarted:
if rc <> 1 | .rs <> -1 then exit 5
signal off failure
/* spec: bif.stream.windows.errors */
missing = 'correxxt-no-such-dir-4711\x.txt'
if stream(missing, 'c', 'open read') \== 'ERROR:2' then exit 6
call linein missing
if stream(missing, 'd') \== 'ERROR:2 No such file or directory' then exit 7
file = 'correxxt-host-smoke.txt'
call lineout file, 'x'
call lineout file
if stream(file, 'c', 'open read') \== 'READY:' then exit 8
call lineout file, 'y'
if stream(file, 'd') \== 'ERROR:13 Permission denied' then exit 9
call stream file, 'c', 'close'
call SysFileDelete file
held = value('REXX_TEST_HELD_FILE', , 'ENVIRONMENT')
if held == '' then exit 10
if stream(held, 'c', 'open read') \== 'ERROR:13' then exit 11
/* spec: bif.filespec.windows */
spec = 'C:\a\b.rex'
if filespec('d', spec) \== 'C:' | filespec('l', spec) \== 'C:\a\' then exit 12
if filespec('p', spec) \== '\a\' | filespec('n', spec) \== 'b.rex' then exit 13
if filespec('d', '\\?\C:\a') \== '\\?\C:' | filespec('n', 'C:\a\b.txt:s') \== 'b.txt:s' then exit 24
if filespec('d', '\\.\C:\a') \== '\\.\C:' | filespec('d', '//./C:/a') \== '//./C:' then exit 32
/* A name after \\?\ or \\.\ keeps its prefix in QUALIFY and .File, as on ooRexx for \\?\. */
do prefix over .array~of('\\?\', '\\.\')
  if qualify(prefix'C:\a\b.txt') \== prefix'C:\a\b.txt' then exit 33
  f = .File~new(prefix'C:\a\b.txt')
  if f~absolutePath \== prefix'C:\a\b.txt' | f~parent \== prefix'C:\a' | f~name \== 'b.txt' then exit 34
end
/* spec: bif.qualify.windows */
if qualify('//a/../b') \== '\\a\..\b' then exit 14
if qualify('~\x') \== directory() || '\~\x' then exit 31
/* A drive after \\?\ or \\.\ keeps its separator as a parent, as on ooRexx. */
do name over .array~of('\\?\C:\a', '\\.\C:\a', '//?/C:/a')
  prefix = name~left(4)~changeStr('/', '\')
  if .File~new(name)~parent \== prefix'C:\' then exit 35
end
/* spec: class.file.separators */
if .File~separator \== '\' | .File~pathSeparator \== ';' then exit 15
/* spec: bif.directory.windows */
here = directory()
call SysMkDir 'correxxt-host-dir'
call lineout 'correxxt-host-dir\one.txt', 'x'
call lineout 'correxxt-host-dir\one.txt'
'cd correxxt-host-dir'
if left(directory(), 4) == '\\?\' then exit 16
call directory here
if left(directory('correxxt-host-dir'), 4) == '\\?\' then exit 17
call directory here
if \.File~new('correxxt-host-dir/one.txt')~exists then exit 18
call SysFileDelete 'correxxt-host-dir\one.txt'
call SysRmDir 'correxxt-host-dir'
/* spec: env.objects.line-end.windows */
if c2x(.endOfLine) \== '0D0A' | .RexxInfo~endOfLine \== '0d0a'x then exit 19
if .array~of('a', 'b')~makeString \== 'a' || '0d0a'x || 'b' then exit 20
file = 'correxxt-host-lines.txt'
call lineout file, 'ab'
call lineout file
if charin(file, 1, 4) \== 'ab' || '0d0a'x then exit 21
/* spec: bif.qualify.windows, class.file.windows */
if filespec('n', qualify('CORREXXT-HOST-LINES.TXT')) \== file then exit 29
if .File~new('CORREXXT-HOST-LINES.TXT')~name \== file then exit 30
call stream file, 'c', 'close'
call SysFileDelete file
saved = .endOfLine
.environment~endOfLine = 'EOL'
.File~writeLines(file, .array~of('a', 'b'), 'R')
.environment~endOfLine = saved
if charin(file, 1, 10) \== 'a' || '0d0a'x || 'b' || '0d0a'x then exit 22
call stream file, 'c', 'close'
call SysFileDelete file
lines.0 = 2
lines.1 = 'a'
lines.2 = 'b'
/* A program file, since cmd takes the outer quotes off a command with two quoted parts. */
reader = 'correxxt-host-reader.rex'
call lineout reader, 'say c2x(charin(, , 6))'
call lineout reader
address system '"'.RexxInfo~executable'"' reader with input stem lines. output stem got.
call SysFileDelete reader
if got.1 \== '610D0A620D0A' then exit 23
/* spec: env.commands.windows.program */
/* A program that the command names gets the rest as it stands; cmd /c has cmd.exe read it. */
printer = 'correxxt-host-printer.rex'
call lineout printer, 'parse arg line; say line'
call lineout printer
address system '"'.RexxInfo~executable'"' printer '%OS% a^b' with output stem got.
if got.1 \== '%OS% a^b' then exit 36
address system 'cmd /c echo %OS%' with output stem got.
if got.1 \== 'Windows_NT' then exit 37
call SysFileDelete printer
/* spec: class.file.iscasesensitive */
parse source system .
if system \== 'WindowsNT' | .RexxInfo~platform \== 'WindowsNT' then exit 25
if .File~isCaseSensitive \== 0 | .RexxInfo~caseSensitiveFiles \== 0 then exit 26
if .File~new(here)~isCaseSensitive \== 0 then exit 27
/* spec: class.file.deviation.306 */
named = .Set~of(.File~new('correxxt-host-NONE.TXT'))
if \named~hasIndex(.File~new('correxxt-host-none.txt')) then exit 28
/* spec: env.commands.windows.inprocess, env.commands.windows.cd */
call SysMkDir 'correxxt host dir'
call SysMkDir 'correxxt host dir\in'
sub = here'\correxxt host dir'
address system
do command over .array~of('cd correxxt host dir', '@ CHDIR  "correxxt host dir"', 'cd "correxxt host dir\in"\..')
  command
  if rc \== 0 | directory() \== sub then exit 38
  call directory here
end
address system 'cd correxxt host dir' with output stem got.
if rc \== 0 | got.0 \== 0 | directory() \== sub then exit 39
/* The current drive stays where it is, and another one keeps the directory of its last `cd`. */
drive = here~left(2)
call directory sub
drive
if rc \== 0 | directory() \== sub then exit 40
call directory here
'cd correxxt host dir'
call directory here
other = translate(drive, 'CD', 'DC')
other
if rc \== 0 | directory()~left(3) \== other'\' then exit 41
if value('='drive, , 'ENVIRONMENT') \== sub then exit 55
drive
if rc \== 0 | directory() \== sub then exit 56
'cd 'here
do pair over .array~of('cd no-such/2', 'cd no-such\x/3', 'cd Cargo.toml/267', 'cd ""/123', 'cd /d C:\/123', '1:/15')
  at = pair~lastPos('/')
  command = pair~left(at - 1)
  command
  if rc \== pair~substr(at + 1) | directory() \== here then exit 42
end
/* These go to cmd.exe, whose directory ends with it. */
do command over .array~of('cd..', 'cd correxxt host dir & rem', 'CD')
  address system command with output stem got.
  if rc \== 0 | directory() \== here then exit 43
end
if got.1 \== here then exit 44
address path 'cd correxxt'
if rc \== 1 | directory() \== here then exit 45
/* spec: env.commands.windows.set */
env = 'ENVIRONMENT'
'set CORREXXT_Y=why'
do pair over .array~of('set CORREXXT_X=1/1', '@SET  CORREXXT_X= "a" /' '"a" ', 'set CORREXXT_X=%CORREXXT_Y%%/why%', -
                       'set CORREXXT_X=%NO%CORREXXT_Y%/%NOwhy', 'set correxxt_x=a^b/a^b', 'set CORREXXT_X=/')
  parse var pair command '/' expected
  command
  if rc \== 0 | value('CORREXXT_X', , env) \== expected then exit 46
end
'set CORREXXT_X =1'
if value('CORREXXT_X ', .nil, env) \== '1' then exit 47
/* spec: bif.value.os.windows */
if value('correxxt_y', 'z', env) \== 'why' | value('CORREXXT_Y', .nil, env) \== 'z' then exit 48
if value('Correxxt_y', , env) \== '' then exit 49
address
call SysRmDir 'correxxt host dir\in'
/* spec: class.file.renameto.windows */
one = .File~new('correxxt host dir\one')
call lineout one~path, 'x'
call lineout one~path
if one~renameTo(one) \== 1 | one~renameTo(.File~new('correxxt host dir\ONE')) \== 1 then exit 50
if .File~new('correxxt host dir')~list~makeString \== 'one' then exit 51
call SysMkDir 'correxxt host dir\empty'
two = .File~new('correxxt host dir\two')
call lineout two~path, 'x'
call lineout two~path
if two~renameTo(one) | two~renameTo(.File~new('correxxt host dir\empty')) then exit 52
empty = .File~new('correxxt host dir\empty')
if empty~renameTo(one) | .File~new('correxxt host dir')~renameTo(empty) then exit 53
if two~renameTo(.File~new('correxxt host dir\none\x')) | .File~new('correxxt-none')~renameTo(.File~new('x')) then exit 54
do name over .array~of('one', 'two')
  call SysFileDelete 'correxxt host dir\'name
end
call SysRmDir 'correxxt host dir\empty'
call SysRmDir 'correxxt host dir'
exit 0
