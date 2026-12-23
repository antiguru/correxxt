/* BEEP, DIRECTORY and FILESPEC are builtins, and the REXX package keeps its
   own Beep, Directory and Filespec routines. The same bad arguments raise an
   error of the 40.xxx family from the builtin and one of the 88.9xx family
   from the package routine, whether a ::ROUTINE directive or
   .Routine~loadExternalRoutine binds it. The last call is left untrapped, so
   the package FILESPEC's argument error is pinned as a report: the calling
   line, then 88.901 with the program's name and line. */

fs = .Routine~loadExternalRoutine('fs', 'LIBRARY REXX Filespec')
dr = .Routine~loadExternalRoutine('dr', 'LIBRARY REXX Directory')
bp = .Routine~loadExternalRoutine('bp', 'LIBRARY REXX Beep')

call try "filespec('D')"
call try "pfs('D')"
call try "fs~call('D')"
call try "filespec('N', 'a', 'b')"
call try "pfs('N', 'a', 'b')"
call try "fs~call('N', 'a', 'b')"

call try "directory(1, 2)"
call try "pdir(1, 2)"
call try "dr~call(1, 2)"

call try "beep(100, 'x')"
call try "pbeep(100, 'x')"
call try "bp~call(100, 'x')"
call try "beep(100, 5, 6)"
call try "pbeep(100, 5, 6)"
call try "bp~call(100, 5, 6)"

say fs~call('D')
exit

try:
  signal on syntax
  interpret 'r =' arg(1)
  say arg(1) '->' r
  return
syntax:
  say arg(1) '->' condition('o')~code
  return

::routine pfs external "LIBRARY REXX Filespec"
::routine pdir external "LIBRARY REXX Directory"
::routine pbeep external "LIBRARY REXX Beep"
