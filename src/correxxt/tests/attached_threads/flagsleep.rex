/* An attached thread's message waits, with GUARD OFF WHEN, for a flag the main program sets once
   it wakes from a sleep of an hour. The message arrives during the sleep.
   No thread is left for a wait and the main program is in a comparator, so the message stops it.
   spec: conc.locks.deviation.14 */
call crowded .routines~body
::requires 'crowd.cls'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
::routine body
  t = .ticks~new
  t~flag = 0
  call AtSend t, 'AWAITFLAG'
  call SysSleep 3600
  t~flag = 1
  say 'done'
