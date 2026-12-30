/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* What correxxt keeps on Windows where ooRexx answers otherwise. The arguments are a directory to
   work in and the name u-umlaut CJK "middle" as Windows gives it; REXX_TEST_NAME holds that name too.
   The exit status is the number of checks that failed. */
parse arg root name
.local~failed = 0
dir = root || '\deviations-smoke'
call SysMkDir dir

/* spec: util.syseventsem.deviation.300 */
event = SysCreateEventSem()
call check 'a wait that ran out', SysWaitEventSem(event, 20), 121
call check 'a wait below 0', SysWaitEventSem(event, -1), 0
call check 'posts are counted', SysPostEventSem(event) SysPostEventSem(event) SysWaitEventSem(event, 20) SysWaitEventSem(event, 20) SysWaitEventSem(event, 20), '0 0 0 0 121'
call check 'a null name', SysCreateEventSem(''), ''
call check 'a closed handle', SysCloseEventSem(event) SysCloseEventSem(event) SysPostEventSem(event), '0 6 6'
call check 'no pulse', rxfuncquery('SysPulseEventSem'), 1
/* spec: util.sysmutexsem.deviation.300 */
mutex = SysCreateMutexSem('')
call check 'a lock is taken once', SysRequestMutexSem(mutex, 20) SysRequestMutexSem(mutex, 20), '0 121'
call check 'a wait below 0 for the lock', SysRequestMutexSem(mutex, -1), 0
call check 'another activity frees it', .other~new~start('release', mutex)~result SysRequestMutexSem(mutex, 20), '0 0'
call SysCloseMutexSem mutex

/* spec: bif.setlocal.deviation.301 */
here = directory()
call value 'REXX_TEST_LOCAL', 'before', 'ENVIRONMENT'
call check 'SETLOCAL', setlocal(), 1
call value 'REXX_TEST_LOCAL', 'after', 'ENVIRONMENT'
call directory dir
call check 'ENDLOCAL', endlocal() endlocal() value('REXX_TEST_LOCAL', , 'ENVIRONMENT') (directory() == here), '1 0 before 1'
call change dir
call check 'the end of a routine', value('REXX_TEST_LOCAL', , 'ENVIRONMENT') (directory() == here), 'before 1'
call directory here

/* spec: bif.stream.deviation.302 */
file = dir || '\shared.txt'
call lineout file, 'one'
call lineout file
call check 'the first stream', linein(file), 'one'
second = .stream~new(file)
call check 'a second stream', second~linein second~open('both') second~close, 'one READY: READY:'
call check 'the file is deleted', SysFileDelete(file) SysFileExists(file), '0 0'
call lineout file

/* spec: env.search.caller.deviation.303 */
call lineout dir || '\beside.rex', "return 'beside'"
call lineout dir || '\beside.rex'
call lineout dir || '\called.rex', 'return beside()'
call lineout dir || '\called.rex'
slashed = translate(dir, '/', '\') || '/called.rex'
called = .routine~newFile(slashed)
call check 'the program beside', called~call called~package~findProgram('beside')~isNil, 'beside 0'
call SysFileDelete dir || '\beside.rex'
call SysFileDelete dir || '\called.rex'

/* spec: util.systempfilename.deviation.304 */
do character over .array~of('?', '*', '<', '>', '|', '"')
  call check 'a temporary name with' character, SysTempFileName(dir || '\x' || character, 'x'), ''
end

/* spec: class.file.parent.deviation.321 */
do device over .array~of('COM1', 'com9', 'LPT1', 'CONIN$', 'NUL')
  file = .File~new(device)
  call check 'the parent of' device, file~absolutePath (file~parent == .nil) (file~parentFile == .nil), device 1 1
end
/* spec: util.sysgeterrortext.deviation.322 */
do number over .array~of(34, 106, 129)
  call check 'the placeholder of' number, pos('%1', SysGetErrorText(number)) > 0, 1
end
call check 'no description', SysGetErrorText(-3), ''

/* spec: conv.string.deviation.305 */
utf8 = 'C3BCE4B8AD'
call check 'the argument', c2x(name), utf8
call check 'the environment', c2x(value('REXX_TEST_NAME', , 'ENVIRONMENT')), utf8
call lineout dir || '\' || name || '.txt', 'by its name'
call lineout dir || '\' || name || '.txt'
call SysFileTree dir || '\*.txt', 'found.', 'FO'
call check 'the files', found.0 c2x(right(found.1, length(name) + 4)), 1 c2x(name || '.txt')
call check 'the file by its listed name', linein(found.1), 'by its name'
call lineout found.1
call check 'the end', SysFileDelete(found.1) SysRmDir(dir), '0 0'
exit .failed

check: procedure
  parse arg what, got, expected
  if got == expected then return
  say what': expected "'expected'", got "'got'"'
  .local~failed += 1
  return

::routine change
  call setlocal
  call value 'REXX_TEST_LOCAL', 'inside', 'ENVIRONMENT'
  call directory arg(1)

::class other
::method release
  return SysReleaseMutexSem(arg(1))
