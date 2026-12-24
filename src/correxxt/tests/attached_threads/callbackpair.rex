/* Two callbacks call a guarded method of one object, which calls the library. */
.local~shared = .k~new
a = .caller~new~start('run'); call SysSleep 0.03
b = .caller~new~start('run')
say a~result b~result
::requires 'attach' LIBRARY
::class k
::method slow
  call AtPause 80
  return 'done'
::class caller
::method run
  return AtPauseCall(20, .routines~asks)
::routine asks
  return .shared~slow
