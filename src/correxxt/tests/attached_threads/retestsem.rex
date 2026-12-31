/* pausestall.rex with the method waiting, with no limit, on an event semaphore by its handle. A
   thread of the extension attaches STEAL milliseconds after the wait begins and posts the semaphore
   and resets it at once, so the wait wakes, finds nothing to take and waits again; a second thread
   attaches GIVE milliseconds in and posts it, which ends the wait. STEAL and GIVE are environment
   variables.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator, so the
   message stops it.
   spec: conc.locks.deviation.14 */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~handle = SysCreateEventSem()
  .environment~thief = .taker~new
  .environment~done = 0
  call AtSendAfter .waiter~new, 'GO', 300
  do until .environment~done = 1
  end
  say 'main saw done, result' .environment~answer
  do while AtDone() < 3
    call SysSleep 0.05
  end
::class waiter
::method go
  call AtSendAfter .thief, 'STEAL', value('STEAL', , 'ENVIRONMENT')
  call AtSendAfter .thief, 'GIVE', value('GIVE', , 'ENVIRONMENT')
  rc = SysWaitEventSem(.handle)
  .environment~answer = 'posted' rc
  .environment~done = 1
::class taker
::method steal
  call SysPostEventSem .handle
  call SysResetEventSem .handle
::method give
  call SysPostEventSem .handle
