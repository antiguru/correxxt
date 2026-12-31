/* pausecall.rex with the post fifteen seconds after the wait begins: the inverted wait goes on
   past the five seconds after which stderr says that it waits while the main program makes no
   progress, and the post still ends it.
   No thread is left for a wait and the main program is in a comparator, so the message stops it.
   spec: conc.locks.deviation.14 */
call crowded .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~sem = .eventsemaphore~new
  .environment~done = 0
  call AtSendAfter .waiter~new, 'GO', 300
  do until .environment~done = 1
  end
  say 'main saw done, result' .environment~answer
::class waiter
::method go
  call AtSendAfter .sem, 'POST', 15000
  .sem~wait
  .environment~answer = 'posted'
  .environment~done = 1
