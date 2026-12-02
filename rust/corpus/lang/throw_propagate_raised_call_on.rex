/* r[instr.throw.untrapped]: THROW PROPAGATE in a CALL ON handler of a condition RAISE raised. */
call on user stop name h
call r
exit
h:
  say 'handler' condition('d')
  throw propagate
::routine r
  raise user stop description 'bad port'
