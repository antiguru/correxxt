/* A callback comes together with others, those of a call that the holder of the lock makes. */
do i = 1 to 40
  o = .k~new; .local~shared = o
  h = o~start('hold')
  c = .caller~new~start('run', i // 16 + 1)
  if h~result c~result \= 'held quick' then say 'round' i
end
say 'done'
::requires 'attach' LIBRARY
::class k
::method hold
  do 12
    call AtPauseCall 1, .routines~nothing
  end
  return 'held'
::method quick
  return 'quick'
::class caller
::method run
  use arg pause
  return AtPauseCall(pause, .routines~asks)
::routine asks
  return .shared~quick
::routine nothing
  return 0
