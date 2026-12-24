/* A callback waits for a lock whose holder is running clauses as the callback begins. */
o = .k~new; .local~shared = o
c = .caller~new~start('run')
say o~hold
say c~result
::requires 'attach' LIBRARY
::class k
::method hold
  call time 'R'
  do until time('E') > 0.3; nop; end
  return 'held'
::method quick
  return 'quick'
::class caller
::method run
  return AtPauseCall(100, .routines~asks)
::routine asks
  return .shared~quick
