/* pausestall.rex with the routine called back running a command that waits until a file exists,
   which a process the main program starts creates twelve seconds in. Another process ends the
   command, so the wait goes on (Deviation 14): after five seconds stderr says that the callback
   waits while the main program it stopped makes no progress, and the file still ends the wait.
   spec: conc.locks.deviation.14 */
'rm -f outside.flag; (sleep 12; touch outside.flag) >/dev/null 2>&1 &'
.environment~done = 0
t = .waiter~new~start('go')
do until .environment~done = 1
end
say 'main saw done, result' t~result
::requires 'attach' LIBRARY
::class waiter
::method go
  r = .routine~new('r', "'while [ ! -e outside.flag ]; do sleep 0.1; done'; .environment~done = 1;",
    "return 'ended'")
  return AtPauseCall(300, r)
