/* Two activities call the extension from inside a comparator. Each call blocks long enough for the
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
  pausing = .pausing~new
  .array~of(2, 1)~sortWith(pausing)
  return pausing~slept
::routine nap
  call SysSleep 0.1
  return 'slept'
::class pausing
::attribute slept
::method compare
  expose slept
  slept = AtPauseCall(100, .routines~nap)
  return 0
