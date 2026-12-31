/* A started activity holds the guard of G. An attached thread's POKE needs it, and then that of P.
   Another's OUTER, which holds the guard of P, runs Rexx code for a second, and the started
   activity gives up the guard of G meanwhile.
   With CROWD=1 no thread is left for a wait: POKE stops the started activity in a comparator, and is
   sent again once it has the guard.
   spec: native.threads.attach, conc.locks.deviation.14 */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  .environment~p = .outer~new
  .environment~g = .holder~new
  .environment~runs = 0
  .g~start('HOLD')
  call AtSendAfter .g, 'POKE', 400
  call AtSendAfter .p, 'OUTER', 1500
  call SysSleep 2
  do while AtDone() < 2
    call SysSleep 0.05
  end
  say 'done'
::class holder
::method hold
  .array~of(2, 1)~sortWith(.slow~new)
  do until .runs
  end
::method poke
  .p~visit
  say 'poke ends'
::class slow
::method compare
  call time 'R'
  do until time('E') > 1
  end
  return 0
::class outer
::method outer
  .environment~runs = 1
  call time 'R'
  do until time('E') > 1
  end
  say 'outer ends'
::method visit
  say 'visit'
