/* Two calls into the extension each call a routine that waits for the same semaphore, which another
   activity posts once both wait. The first routine starts an activity that ends at once, so that
   the second runs on another thread. */
.local~gate = .EventSemaphore~new
.message~new(.caller~new, 'POST')~start
first = .message~new(.caller~new, 'RUN', 'I', 50, .routines~leads)
second = .message~new(.caller~new, 'RUN', 'I', 200, .routines~follows)
first~start
second~start
say first~result second~result
say 'done'
::requires 'attach' LIBRARY
::class caller
::method run
  use arg pause, routine
  return AtPauseCall(pause, routine)
::method post
  call SysSleep 0.5
  .gate~post
::method ends
::routine leads
  .message~new(.caller~new, 'ENDS')~start
  .gate~wait
  return 'both'
::routine follows
  .gate~wait
  return 'released'
