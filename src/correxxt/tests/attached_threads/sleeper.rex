/* Counts how often another activity wakes while a callback's own library call blocks. */
.local~woken = 0; .local~stop = 0
.sleeper~new~start('run')
call AtPauseCall 100, .routines~blocks
say 'woke while the callback blocked:' .during
.local~stop = 1
::requires 'attach' LIBRARY
::routine blocks
  before = .woken
  call AtPause 400
  .local~during = .woken - before > 1
::class sleeper
::method run
  do until .stop
    call SysSleep 0.02
    .local~woken += 1
  end
