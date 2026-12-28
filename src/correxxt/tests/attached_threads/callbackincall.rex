/* A callback waits for a lock whose holder is in a library call, while every other activity is in one too. */
o = .k~new; .local~shared = o
c = .caller~new~start('run')
h = o~start('hold')
.array~of(2, 1)~sortWith(.pausing~new(500))
say h~result c~result
::requires 'attach' LIBRARY
::class k
::method hold
  call SysSleep 0.08
  .array~of(2, 1)~sortWith(.pausing~new(300))
  return 'held'
::method quick
  return 'quick'
::class caller
::method run
  return AtPauseCall(200, .routines~asks)
::routine asks
  return .shared~quick
::class pausing
::method init
  expose time
  use arg time
::method compare
  expose time
  call AtPause time
  return 0
