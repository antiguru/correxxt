/* What FILESPEC, QUALIFY and .File answer on Windows, against the answers of
   ooRexx r14327 there (engine-comparison/windows-paths-probe.md). Each row of
   the comment at the end is S, the name, and its drive, path, name, location
   and extension, or C or D, the name, and its name, parent, path, absolute
   path, extension and QUALIFY, with the current directory on drive C or on
   the drive the program starts on. "" is the null string. CWD and TMP stand
   for the current directory and for its parent's parent, and each row ends
   with a bar. Where the answers
   differ on purpose, the row holds ours: FILESPEC has no drive where the text
   before the first colon is longer than one character, and the parent of
   COM1 is .nil, where ooRexx answers COM. The program ends with the number of
   answers that differ. */
/* spec: bif.filespec.windows */
/* spec: bif.qualify.windows */
/* spec: class.file.windows */
start = directory()
temp = value('TEMP', , 'ENVIRONMENT')
if left(temp, 2) \== 'C:' then do
  say 'TEMP is not on drive C:' temp
  exit 1
end
base = temp'\correxxt-paths'
call SysMkDir base
call SysMkDir base'\one'
call SysMkDir base'\one\two'
differ = 0
do part over .array~of('S', 'C', 'D')
  if part == 'D' then call directory start
  else call directory base'\one\two'
  cwd = directory()
  tmp = left(cwd, lastPos('\', left(cwd, lastPos('\', cwd) - 1)) - 1)
  do line = 1 to sourceline()
    parse value sourceline(line) with tag '|' rest
    if tag \== part then iterate
    parse var rest name '|' rest
    name = unquote(name)
    if part == 'S' then
      have = .array~of(filespec('d', name), filespec('p', name), filespec('n', name), -
          filespec('l', name), filespec('e', name))
    else do
      f = .File~new(name)
      have = .array~of(f~name, shown(f~parent), f~path, f~absolutePath, f~extension, qualify(name))
    end
    do i = 1 to have~items
      parse var rest want '|' rest
      want = unquote(want)~changeStr('CWD', cwd)~changeStr('TMP', tmp)
      if have[i] \== want then do
        differ += 1
        say part '['name'] answer' i 'is ['have[i]'], ooRexx gives ['want']'
      end
    end
  end
end
call directory start
call SysRmDir base'\one\two'
call SysRmDir base'\one'
call SysRmDir base
say differ 'answers differ'
exit differ

unquote: procedure
  if arg(1) == '""' then return ''
  return arg(1)

shown: procedure
  if arg(1) == .nil then return '.nil'
  return arg(1)

/*
S|C:/a/b.txt|C:|/a/|b.txt|C:/a/|txt|
S|C:\a/b.txt|C:|\a/|b.txt|C:\a/|txt|
S|C:\a\b.txt|C:|\a\|b.txt|C:\a\|txt|
S|C:b.txt|C:|""|b.txt|C:|txt|
S|a/b|""|a/|b|a/|""|
S|a\b|""|a\|b|a\|""|
S|\a\b|""|\a\|b|\a\|""|
S|/a/b|""|/a/|b|/a/|""|
S|\\server\share\d\f.txt|""|\\server\share\d\|f.txt|\\server\share\d\|txt|
S|//server/share/f.txt|""|//server/share/|f.txt|//server/share/|txt|
S|\\server\share|""|\\server\|share|\\server\|""|
S|\\?\C:\a\b.txt|\\?\C:|\a\|b.txt|\\?\C:\a\|txt|
S|\\.\NUL|""|\\.\|NUL|\\.\|""|
S|C:\|C:|\|""|C:\|""|
S|C:/|C:|/|""|C:/|""|
S|C:|C:|""|""|C:|""|
S|C:\a\|C:|\a\|""|C:\a\|""|
S|C:/a/|C:|/a/|""|C:/a/|""|
S|C:\a\\b.txt|C:|\a\\|b.txt|C:\a\\|txt|
S|C:\a\..\b.txt|C:|\a\..\|b.txt|C:\a\..\|txt|
S|C:/a/./b.txt|C:|/a/./|b.txt|C:/a/./|txt|
S|../b|""|../|b|../|""|
S|..\..\b|""|..\..\|b|..\..\|""|
S|.|""|""|.|""|""|
S|..|""|""|..|""|""|
S|""|""|""|""|""|""|
S|\|""|\|""|\|""|
S|/|""|/|""|/|""|
S|C:\a.b\c.tar.gz|C:|\a.b\|c.tar.gz|C:\a.b\|gz|
S|C:\a.b\c|C:|\a.b\|c|C:\a.b\|""|
S|C:/a.b/c|C:|/a.b/|c|C:/a.b/|""|
S|.config|""|""|.config|""|config|
S|c.|""|""|c.|""|""|
S|c:\x\y.z|c:|\x\|y.z|c:\x\|z|
S|NUL|""|""|NUL|""|""|
S|1:\a|1:|\|a|1:\|""|
S|ab:\c|""|ab:\|c|ab:\|""|
S|C:\a\b.txt |C:|\a\|b.txt |C:\a\|txt |
S|C:\a\b.txt.|C:|\a\|b.txt.|C:\a\|""|
S|C:\a\b.txt:s|C:|\a\|b.txt:s|C:\a\|txt:s|
S|C:/a/b.txt:s:$DATA|C:|/a/|b.txt:s:$DATA|C:/a/|txt:s:$DATA|
S|a\b:c|""|a\|b:c|a\|""|
S|a/b:c|""|a/|b:c|a/|""|
S|a:b:c|a:|""|b:c|a:|""|
S|b.txt:s|""|""|b.txt:s|""|txt:s|
S|:|:|""|""|:|""|
S|:b|:|""|b|:|""|
S|:\b|:|\|b|:\|""|
S|C::b|C:|""|:b|C:|""|
S|C:\a.b\|C:|\a.b\|""|C:\a.b\|""|
S|a.b/|""|a.b/|""|a.b/|""|
S|\\?\UNC\server\share\f.txt|""|\\?\UNC\server\share\|f.txt|\\?\UNC\server\share\|txt|
S|//?/C:/a/b.txt|//?/C:|/a/|b.txt|//?/C:/a/|txt|
S|\\server|""|\\|server|\\|""|
S|\\server\|""|\\server\|""|\\server\|""|
S|\\server\share\|""|\\server\share\|""|\\server\share\|""|
S|\\|""|\\|""|\\|""|
S|//|""|//|""|//|""|
S|C:\\|C:|\\|""|C:\\|""|
S|C:\\a|C:|\\|a|C:\\|""|
S|a\\|""|a\\|""|a\\|""|
S|a//b//|""|a//b//|""|a//b//|""|
S|..\|""|..\|""|..\|""|
S|./|""|./|""|./|""|
S|C:..|C:|""|..|C:|""|
S|C:.|C:|""|.|C:|""|
S|C:\..\a|C:|\..\|a|C:\..\|""|
S|\\server\share\..\..\f|""|\\server\share\..\..\|f|\\server\share\..\..\|""|
S|C:\a\...|C:|\a\|...|C:\a\|""|
S|...|""|""|...|""|""|
S|.a.b|""|""|.a.b|""|b|
S|a..b|""|""|a..b|""|b|
S|a.|""|""|a.|""|""|
S|a b\c d.e f|""|a b\|c d.e f|a b\|e f|
S|COM1|""|""|COM1|""|""|
S|nul.txt|""|""|nul.txt|""|txt|
S|C:\a\NUL|C:|\a\|NUL|C:\a\|""|
S|z:b|z:|""|b|z:|""|
S|Z:\q|Z:|\|q|Z:\|""|
S|C:\a\ |C:|\a\| |C:\a\|""|
S|C:\ a|C:|\| a|C:\|""|
C|C:/a/b.txt|b.txt|C:\a|C:\a\b.txt|C:\a\b.txt|txt|C:\a\b.txt|
C|C:\a/b.txt|b.txt|C:\a|C:\a\b.txt|C:\a\b.txt|txt|C:\a\b.txt|
C|C:\a\b.txt|b.txt|C:\a|C:\a\b.txt|C:\a\b.txt|txt|C:\a\b.txt|
C|C:b.txt|b.txt|CWD|C:b.txt|CWD\b.txt|txt|CWD\b.txt|
C|a/b|b|CWD\a|a\b|CWD\a\b|""|CWD\a\b|
C|a\b|b|CWD\a|a\b|CWD\a\b|""|CWD\a\b|
C|\a\b|b|C:\a|\a\b|C:\a\b|""|C:\a\b|
C|/a/b|b|C:\a|\a\b|C:\a\b|""|C:\a\b|
C|\\server\share\d\f.txt|f.txt|\\server\share\d|\\server\share\d\f.txt|\\server\share\d\f.txt|txt|\\server\share\d\f.txt|
C|//server/share/f.txt|f.txt|\\server\share|\\server\share\f.txt|\\server\share\f.txt|txt|\\server\share\f.txt|
C|\\server\share|share|.nil|\\server\share|\\server\share|""|\\server\share|
C|\\?\C:\a\b.txt|b.txt|\\?\C:\a|\\?\C:\a\b.txt|\\?\C:\a\b.txt|txt|\\?\C:\a\b.txt|
C|\\.\NUL|NUL|\\.\|\\.\NUL|\\.\NUL|""|\\.\NUL|
C|C:\|""|.nil|C:\|C:\|""|C:\|
C|C:/|""|.nil|C:\|C:\|""|C:\|
C|C:|two|TMP\one|C:|CWD|""|CWD|
C|C:\a\|a|C:\|C:\a|C:\a|""|C:\a\|
C|C:/a/|a|C:\|C:\a|C:\a|""|C:\a\|
C|C:\a\\b.txt|b.txt|C:\a|C:\a\\b.txt|C:\a\b.txt|txt|C:\a\b.txt|
C|C:\a\..\b.txt|b.txt|C:\|C:\a\..\b.txt|C:\b.txt|txt|C:\b.txt|
C|C:/a/./b.txt|b.txt|C:\a|C:\a\.\b.txt|C:\a\b.txt|txt|C:\a\b.txt|
C|../b|b|TMP\one|..\b|TMP\one\b|""|TMP\one\b|
C|..\..\b|b|TMP|..\..\b|TMP\b|""|TMP\b|
C|.|two|TMP\one|.|CWD|""|CWD|
C|..|one|TMP|..|TMP\one|""|TMP\one|
C|""|""|.nil|""|""|""|""|
C|\|""|.nil|\|C:\|""|C:\|
C|/|""|.nil|\|C:\|""|C:\|
C|C:\a.b\c.tar.gz|c.tar.gz|C:\a.b|C:\a.b\c.tar.gz|C:\a.b\c.tar.gz|gz|C:\a.b\c.tar.gz|
C|C:\a.b\c|c|C:\a.b|C:\a.b\c|C:\a.b\c|""|C:\a.b\c|
C|C:/a.b/c|c|C:\a.b|C:\a.b\c|C:\a.b\c|""|C:\a.b\c|
C|.config|.config|CWD|.config|CWD\.config|""|CWD\.config|
C|c.|c|CWD|c.|CWD\c|""|CWD\c|
C|c:\x\y.z|y.z|C:\x|c:\x\y.z|C:\x\y.z|z|C:\x\y.z|
C|NUL|NUL|.nil|NUL|NUL|""|NUL|
C|1:\a|a|1:\|1:\a|1:\a|""|1:\a|
C|ab:\c|c|CWD\ab:|ab:\c|CWD\ab:\c|""|CWD\ab:\c|
C|C:\a\b.txt |b.txt|C:\a|C:\a\b.txt |C:\a\b.txt|txt|C:\a\b.txt|
C|C:\a\b.txt.|b.txt|C:\a|C:\a\b.txt.|C:\a\b.txt|txt|C:\a\b.txt|
C|C:\a\b.txt:s|b.txt:s|C:\a|C:\a\b.txt:s|C:\a\b.txt:s|txt:s|C:\a\b.txt:s|
C|C:/a/b.txt:s:$DATA|b.txt:s:$DATA|C:\a|C:\a\b.txt:s:$DATA|C:\a\b.txt:s:$DATA|txt:s:$DATA|C:\a\b.txt:s:$DATA|
C|a\b:c|b:c|CWD\a|a\b:c|CWD\a\b:c|""|CWD\a\b:c|
C|a/b:c|b:c|CWD\a|a\b:c|CWD\a\b:c|""|CWD\a\b:c|
C|a:b:c|b:c|A:\|a:b:c|A:\b:c|""|A:\b:c|
C|b.txt:s|b.txt:s|CWD|b.txt:s|CWD\b.txt:s|txt:s|CWD\b.txt:s|
C|:|:|CWD|:|CWD\:|""|CWD\:|
C|:b|:b|CWD|:b|CWD\:b|""|CWD\:b|
C|:\b|b|CWD\:|:\b|CWD\:\b|""|CWD\:\b|
C|C::b|:b|CWD|C::b|CWD\:b|""|CWD\:b|
C|C:\a.b\|a.b|C:\|C:\a.b|C:\a.b|b|C:\a.b\|
C|a.b/|a.b|CWD|a.b|CWD\a.b|b|CWD\a.b\|
C|\\?\UNC\server\share\f.txt|f.txt|\\?\UNC\server\share|\\?\UNC\server\share\f.txt|\\?\UNC\server\share\f.txt|txt|\\?\UNC\server\share\f.txt|
C|//?/C:/a/b.txt|b.txt|\\?\C:\a|\\?\C:\a\b.txt|\\?\C:\a\b.txt|txt|\\?\C:\a\b.txt|
C|\\server|server|.nil|\\server|\\server|""|\\server|
C|\\server\|server|.nil|\\server|\\server|""|\\server\|
C|\\server\share\|share|.nil|\\server\share|\\server\share|""|\\server\share\|
C|\\|""|.nil|\|C:\|""|\\|
C|//|""|.nil|\|C:\|""|\\|
C|C:\\|""|.nil|C:\|C:\|""|C:\|
C|C:\\a|a|C:\|C:\\a|C:\a|""|C:\a|
C|a\\|a|CWD|a|CWD\a|""|CWD\a\|
C|a//b//|b|CWD\a|a\\b|CWD\a\b|""|CWD\a\b\|
C|..\|one|TMP|..|TMP\one|""|TMP\one\|
C|./|two|TMP\one|.|CWD|""|CWD\|
C|C:..|one|TMP|C:..|TMP\one|""|TMP\one|
C|C:.|two|TMP\one|C:.|CWD|""|CWD|
C|C:\..\a|a|C:\|C:\..\a|C:\a|""|C:\a|
C|\\server\share\..\..\f|f|\\server\share|\\server\share\..\..\f|\\server\share\f|""|\\server\share\f|
C|C:\a\...|""|C:\a|C:\a\...|C:\a\|""|C:\a\|
C|...|""|CWD|...|CWD\|""|CWD\|
C|.a.b|.a.b|CWD|.a.b|CWD\.a.b|b|CWD\.a.b|
C|a..b|a..b|CWD|a..b|CWD\a..b|b|CWD\a..b|
C|a.|a|CWD|a.|CWD\a|""|CWD\a|
C|a b\c d.e f|c d.e f|CWD\a b|a b\c d.e f|CWD\a b\c d.e f|e f|CWD\a b\c d.e f|
C|COM1|COM1|.nil|COM1|COM1|""|COM1|
C|nul.txt|nul.txt|CWD|nul.txt|CWD\nul.txt|txt|CWD\nul.txt|
C|C:\a\NUL|NUL|.nil|C:\a\NUL|NUL|""|NUL|
C|z:b|b|Z:\|z:b|Z:\b|""|Z:\b|
C|Z:\q|q|Z:\|Z:\q|Z:\q|""|Z:\q|
C|C:\a\ |""|C:\a|C:\a\ |C:\a\|""|C:\a\|
C|C:\ a| a|C:\|C:\ a|C:\ a|""|C:\ a|
D|C:b.txt|b.txt|C:\|C:b.txt|C:\b.txt|txt|C:\b.txt|
D|C:|""|.nil|C:|C:\|""|C:\|
D|D:b.txt|b.txt|CWD|D:b.txt|CWD\b.txt|txt|CWD\b.txt|
D|\a\b|b|D:\a|\a\b|D:\a\b|""|D:\a\b|
D|b|b|CWD|b|CWD\b|""|CWD\b|
*/
