/* pausestall.rex with the routine called back waiting, with no limit, on an event semaphore by
   its handle. A thread of the extension attaches STEAL milliseconds after the wait begins and
   posts the semaphore and resets it at once, so the wait wakes, finds nothing to take and waits
   again; a second thread attaches GIVE milliseconds in and posts it, which ends the wait. STEAL
   and GIVE are environment variables.
   spec: conc.locks.deviation.14 */
.environment~handle = SysCreateEventSem()
.environment~thief = .taker~new
.environment~done = 0
t = .waiter~new~start('go', value('STEAL', , 'ENVIRONMENT'), value('GIVE', , 'ENVIRONMENT'))
do until .environment~done = 1
end
say 'main saw done, result' t~result
do while AtDone() < 2
  call SysSleep 0.05
end
::requires 'attach' LIBRARY
::class waiter
::method go
  use arg steal, give
  r = .routine~new('r', "call AtSendAfter .thief, 'STEAL'," steal"; call AtSendAfter .thief,",
    "'GIVE'," give"; rc = SysWaitEventSem(.handle); .environment~done = 1; return 'posted' rc")
  return AtPauseCall(300, r)
::class taker
::method steal
  call SysPostEventSem .handle
  call SysResetEventSem .handle
::method give
  call SysPostEventSem .handle
