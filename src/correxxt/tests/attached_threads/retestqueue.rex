/* pausestall.rex with the method reading a line of the session queue, which is empty, so it waits.
   A thread of the extension attaches STEAL milliseconds after the wait begins and queues a line and
   reads it back at once, so the wait wakes, finds the queue empty and waits again; a second thread
   attaches GIVE milliseconds in and queues a line, which ends the wait. STEAL and GIVE are
   environment variables. The two messages are unguarded: where the waiting read takes the first
   line, as the oracle's may, the read that follows the queue waits for the second line instead.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator, so the
   message stops it.
   spec: conc.locks.deviation.14 */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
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
  x = .rexxqueue~new~lineIn
  .environment~answer = 'read' x
  .environment~done = 1
::class taker
::method steal unguarded
  queue 'fed'
  x = .rexxqueue~new~lineIn
::method give unguarded
  queue 'fed'
