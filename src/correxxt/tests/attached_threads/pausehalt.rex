/* A thread of the extension attaches and sends a message, whose method waits on an event semaphore
   nothing posts, while the main program runs Rexx clauses for ever. The wait is inverted and goes
   on. Fifteen seconds later another thread of the extension attaches and sends STOP, whose method
   calls Halt through the instance: the HALT ends the wait, which the method traps, and the main
   program traps its own HALT.
   No thread is left for a wait and the main program is in a comparator, so the message stops it.
   spec: conc.locks.deviation.14, conc.halt.signal */
call crowded .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~stopper = .halter~new
  call AtSendAfter .waiter~new, 'GO', 300
  signal on halt
  do forever
  end
  halt:
  say 'main halted'
  say 'waiter' .environment~answer
::class waiter
::method go
  call AtSendAfter .stopper, 'STOP', 15000
  signal on halt
  .eventsemaphore~new~wait
  .environment~answer = 'not halted'
  return
halt:
  .environment~answer = 'halted'
::class halter
::method stop
  call AtHalt 0
