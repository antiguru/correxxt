/* An attached thread's unguarded message says a line, then reads an attribute through its guarded
   getter, of an object whose guarded method the main program runs, the method that started the
   thread. The method runs until the message is about to wait for the guard.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~waits = 0
  g = .holder~new
  g~holdget
  do while AtDone() < 1
    call SysSleep 0.05
  end
  say 'done'
::class holder
::attribute count
::method init
  expose count
  count = 0
::method holdget
  call AtSend self, 'GETLATER'
  do until .environment~waits = 1
  end
::method getlater unguarded
  say 'getlater runs'
  .environment~waits = 1
  return self~count
