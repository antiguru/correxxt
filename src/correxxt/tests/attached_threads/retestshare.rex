/* retestqueue.rex where the thread that attaches STEAL milliseconds after the wait begins runs
   a command instead, which makes the session queue reachable from the command: the queue moves
   to the API service, which wakes the wait, and the wait finds no line there and waits again,
   now for the service. The second thread's line, GIVE milliseconds in, goes to the service and
   ends the wait. STEAL and GIVE are environment variables.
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
::method steal
  'true'
::method give
  queue 'fed'
