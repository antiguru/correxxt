/* An activity ends in a refusal while a callback's own library call blocks, and the main program
   waits for its result. */
.caller~new~start('run')
m = .refused~new~start('run')
say 'result' m~result
::requires 'attach' LIBRARY
::class caller
::method run
  return AtPauseCall(100, .routines~blocks)
::routine blocks
  call AtPause 600
::class refused
::method run
  call SysSleep 0.3
  x = 'ZZZ'~sendWith('OBJECTNAME=', .array~of('n'))
