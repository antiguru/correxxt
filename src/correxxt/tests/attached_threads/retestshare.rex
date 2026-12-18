/* retestqueue.rex where the thread that attaches STEAL milliseconds after the wait begins runs
   a command instead, which makes the session queue reachable from the command: the queue moves
   to the API service, which wakes the wait, and the wait finds no line there and waits again,
   now for the service. The second thread's line, GIVE milliseconds in, goes to the service and
   ends the wait. STEAL and GIVE are environment variables.
   spec: conc.locks.deviation.14 */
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
    "'GIVE'," give"; x = .rexxqueue~new~lineIn; .environment~done = 1; return 'read' x")
  return AtPauseCall(300, r)
::class taker
::method steal
  'true'
::method give
  queue 'fed'
