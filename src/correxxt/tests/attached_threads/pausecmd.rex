/* pausestall.rex with the method running a command that waits until a file exists, which a process
   the main program starts creates twelve seconds in. Another process ends the command, so the wait
   goes on (Deviation 14): after five seconds stderr says that the callback waits while the main
   program it stopped makes no progress, and the file still ends the wait.
   No thread is left for a wait and the main program is in a comparator, so the message stops it.
   spec: conc.locks.deviation.14 */
call crowded .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  'rm -f outside.flag; (sleep 12; touch outside.flag) >/dev/null 2>&1 &'
  .environment~done = 0
  call AtSendAfter .waiter~new, 'GO', 300
  do until .environment~done = 1
  end
  say 'main saw done, result' .environment~answer
::class waiter
::method go
  'while [ ! -e outside.flag ]; do sleep 0.1; done'
  .environment~answer = 'ended'
  .environment~done = 1
