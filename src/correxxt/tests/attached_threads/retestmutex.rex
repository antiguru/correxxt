/* pausestall.rex with the routine called back acquiring, with no limit, a mutex semaphore that a
   started activity holds while it waits on an event semaphore. A thread of the extension
   attaches STEAL milliseconds after the wait begins and posts that event: the activity releases
   the mutex, which wakes the wait, and acquires it again before the wait runs, so the wait finds
   it held and waits again. A second thread attaches GIVE milliseconds in and posts a second
   event, after which the activity releases the mutex for good, which ends the wait. STEAL and
   GIVE are environment variables.
   spec: conc.locks.deviation.14 */
.environment~mutex = .mutexsemaphore~new
.environment~held = .eventsemaphore~new
.environment~stolen = .eventsemaphore~new
.environment~given = .eventsemaphore~new
.environment~done = 0
h = .holder~new~start('hold')
.held~wait
t = .waiter~new~start('go', value('STEAL', , 'ENVIRONMENT'), value('GIVE', , 'ENVIRONMENT'))
do until .environment~done = 1
end
say 'main saw done, result' t~result
say 'holder' h~result
do while AtDone() < 2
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
  use arg steal, give
  r = .routine~new('r', "call AtSendAfter .stolen, 'POST'," steal"; call AtSendAfter .given,",
    "'POST'," give"; .mutex~acquire; .mutex~release; .environment~done = 1; return 'acquired'")
  return AtPauseCall(300, r)
