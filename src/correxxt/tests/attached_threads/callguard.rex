/* An attached thread sends POKE, guarded, to an object whose guarded method the main program runs,
   while that method waits in a call into the extension. The thread is the program's second
   activity. POKE waits until the method has ended.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  o = .holder~new
  o~hold
  do while AtDone() < 1
    call SysSleep 0.05
  end
  say 'done'
::class holder
::attribute held
::method hold
  expose held
  held = 1
  call AtSend self, 'POKE'
  call AtPause 500
  held = 0
  say 'hold ends'
::method poke
  expose held
  say 'poke, held is' held
