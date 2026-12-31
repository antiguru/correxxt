/* A second attached thread's LATER arrives while the first thread's message runs Rexx code in a
   guarded method of an object, and LATER sends TICK to that object from inside its own method.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
::routine body
  t = .ticks~new
  call AtSend t, 'BUSY'
  call AtSendAfter t, 'LATER', 200
  do while AtDone() < 2
    call SysSleep 0.05
  end
  say 'ticked' t~count
