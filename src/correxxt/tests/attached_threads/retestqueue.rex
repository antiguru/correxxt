/* pausestall.rex with the routine called back reading a line of the session queue, which is
   empty, so it waits. A thread of the extension attaches STEAL milliseconds after the wait
   begins and queues a line and reads it back at once, so the wait wakes, finds the queue empty
   and waits again; a second thread attaches GIVE milliseconds in and queues a line, which ends
   the wait. STEAL and GIVE are environment variables. The two messages are unguarded: where the
   waiting read takes the first line, as the oracle's may, the read that follows the queue waits
   for the second line instead.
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
::method steal unguarded
  queue 'fed'
  x = .rexxqueue~new~lineIn
::method give unguarded
  queue 'fed'
