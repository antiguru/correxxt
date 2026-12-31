/* An attached thread's message waits for the result of the message whose send the main program
   runs, the send that started the thread.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
::routine body
  t = .ticks~new
  m = .message~new(t, 'SERVE')
  t~msg = m
  m~send
  do while AtDone() < 1
    call SysSleep 0.05
  end
  say 'done'
