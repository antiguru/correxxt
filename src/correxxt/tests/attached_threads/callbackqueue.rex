/* Two callbacks wait for one lock, whose holder sleeps meanwhile. */
o = .k~new; .local~shared = o
h = o~start('hold')
a = .caller~new~start('run', 60, 'first')
b = .caller~new~start('run', 140, 'second')
say h~result a~result b~result
::requires 'attach' LIBRARY
::class k
::method hold
  call SysSleep 0.3
  return 'held'
::method quick
  use arg who
  return who
::class caller
::method run
  use arg pause, who
  return AtPauseCall(pause, .routines[who~upper])
::routine first
  return .shared~quick('first')
::routine second
  return .shared~quick('second')
