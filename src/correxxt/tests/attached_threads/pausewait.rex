/* Two activities call the extension from inside an INTERPRET. Each call blocks long enough for the
   other activity to run meanwhile, then calls a routine that sleeps, and answers once the routine
   has ended. */
first = .message~new(.sleeper~new, 'RUN')
second = .message~new(.sleeper~new, 'RUN')
first~start
second~start
say first~result second~result
say 'done'
::requires 'attach' LIBRARY
::class sleeper
::method run
  interpret 'slept = AtPauseCall(100, .routines~nap)'
  return slept
::routine nap
  call SysSleep 0.1
  return 'slept'
