/* An attached thread's message, unguarded, sends TICK to an object whose guarded method the main
   program runs, a method that started the thread.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
::routine body
  t = .ticks~new
  t~holdlater
  do while AtDone() < 1
    call SysSleep 0.05
  end
  say 'ticked' t~count
