/* handoff.rex where the attached thread's unguarded LATER says a line and then sends POKE from
   inside its own method. POKE's wait comes after the message has begun, so where the message
   stopped the main program and the release grants that the guard, the wait is refused as an
   inverted wait.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  o = .handoff~new
  o~start('HOLD')
  call SysSleep 0.1
  call AtSendAfter o, 'LATER', 300
  o~g
  do while AtDone() < 1
    call SysSleep 0.05
  end
::class handoff
::method hold
  call SysSleep 1
  say 'hold'
::method g
  say 'g'
::method later unguarded
  say 'later'
  self~poke
::method poke
  say 'poke'
