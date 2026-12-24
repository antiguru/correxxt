/* A thread of the extension attaches and sends a message once the main program has begun to run
   Rexx clauses until a flag is set. The method waits on an event semaphore that a thread of the extension attaches and posts a second later.
   The main program, interrupted below the callback, cannot run, so the wait is inverted, but the
   extension may still end it: the wait goes on, the post ends it, and the method sets the flag.
   spec: conc.locks.deviation.14 */
.environment~sem = .eventsemaphore~new
.environment~done = 0
call AtSendAfter .waiter~new, 'GO', 300
do until .environment~done = 1
end
say 'main saw done, result' .environment~answer
::requires 'attach' LIBRARY
::class waiter
::method go
  call AtSendAfter .sem, 'POST', 1000
  .sem~wait
  .environment~answer = 'posted'
  .environment~done = 1
