/* As handoffturn.rex, with a third activity that keeps calling a routine that pauses for longer
   than a scheduling slice, inside a comparator, so that another thread runs the two that take turns
   with the guard. POKE still gets its turn.
   With CROWD=1 no thread is left for a wait and the main program is in a comparator.
   spec: native.threads.attach, native.threads.blocking */
call either .routines~body
::requires 'crowd.cls'
::requires 'attach' LIBRARY
::routine body
  o = .contended~new
  call AtSendAfter o, 'POKE', 200
  a = o~start('SPIN')
  b = o~start('SPIN')
  p = o~start('PAUSE')
  say a~result
  say b~result
  say p~result
::class contended
::method init
  expose poked
  poked = 0
::method spin unguarded
  expose poked
  do 500 until poked
    self~step
    call SysSleep 0.003
  end
  if poked then return 'ended by poke'
  return 'not poked'
::method pause unguarded
  expose poked
  do 100 until poked
    .array~of(2, 1)~sortWith(.pausing~new)
  end
  if poked then return 'paused until poke'
  return 'not poked'
::method step
  call SysSleep 0.01
::method poke
  expose poked
  poked = 1
  say 'poke'
::class pausing
::method compare
  call AtPause 50
  return 0
