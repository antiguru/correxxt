/* The number and the text of a failure at opening a file, for the failures
   that each system gives its own way: a missing file, a missing directory, a
   directory opened for writing, a file used as a directory, a name with
   characters that a system may refuse, and a name too long for any system.
   On Windows the numbers are the C library's and not the system's own. */
d = 'sofn.d'
call SysMkDir d
call lineout d'/file.txt', 'x'
call lineout d'/file.txt'
long = d'/' || copies('n', 300) || '.txt'
names = .array~of(d'/missing.txt', d'/nodir/x.txt', d, d'/file.txt/x.txt', d'/a<b>c|d.txt', long)
labels = .array~of('missing file', 'missing dir', 'dir to write', 'file as dir', 'odd name', 'long name')
do i = 1 to names~items
  s = .Stream~new(names[i])
  answer = s~open('write')
  say left(labels[i], 13) '[' || answer || '] [' || s~description || ']'
  s~close
  call SysFileDelete names[i]
end
s = .Stream~new(d'/missing.txt')
say left('read missing', 13) '[' || s~open('read') || '] [' || s~description || ']'
call SysFileDelete d'/file.txt'
call SysRmDir d
