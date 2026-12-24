/* pausestall.rex with the method acquiring, with no limit, a mutex semaphore that a started
   activity holds while it waits on an event semaphore. A thread of the extension attaches STEAL
   milliseconds after the wait begins and posts that event: the activity releases the mutex, which
   wakes the wait, and acquires it again before the wait runs, so the wait finds it held and waits
   again. A second thread attaches GIVE milliseconds in and posts a second event, after which the
   activity releases the mutex for good, which ends the wait. STEAL and GIVE are environment
   variables.
   spec: conc.locks.deviation.14 */
.environment~mutex = .mutexsemaphore~new
.environment~held = .eventsemaphore~new
.environment~stolen = .eventsemaphore~new
.environment~given = .eventsemaphore~new
.environment~done = 0
h = .holder~new~start('hold')
.held~wait
call AtSendAfter .waiter~new, 'GO', 300
do until .environment~done = 1
end
say 'main saw done, result' .environment~answer
say 'holder' h~result
do while AtDone() < 3
  call SysSleep 0.05
end
::requires 'attach' LIBRARY
::class holder
::method hold
  .mutex~acquire
  .held~post
  .stolen~wait
  .mutex~release
  .mutex~acquire
  .given~wait
  .mutex~release
  return 'released'
::class waiter
::method go
  call AtSendAfter .stolen, 'POST', value('STEAL', , 'ENVIRONMENT')
  call AtSendAfter .given, 'POST', value('GIVE', , 'ENVIRONMENT')
  .mutex~acquire
  .mutex~release
  .environment~answer = 'acquired'
  .environment~done = 1
