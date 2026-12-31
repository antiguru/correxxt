/* An attached thread calls, through CallRoutine, a routine that says a line, then reads an
   attribute through its guarded getter, of an object whose guarded method the main program runs,
   the method that started the thread. The method runs until the routine is about to wait for the
   guard. The thread then sends TICK to a second object.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach */
call either .routines~body
::requires 'crowd.cls'
::requires 'ticks.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~waits = 0
  h = .holder~new
  t = .ticks~new
  h~holdcall(.context~package~findRoutine('READCOUNT'), t)
  do while AtDone() < 1
    call SysSleep 0.05
  end
  say 'ticked' t~count
::routine readcount
  use arg h
  say 'routine runs'
  .environment~waits = 1
  return h~count
::class holder
::attribute count
::method init
  expose count
  count = 0
::method holdcall
  use arg routine, other
  call AtCallTick routine, self, other
  do until .environment~waits = 1
  end
