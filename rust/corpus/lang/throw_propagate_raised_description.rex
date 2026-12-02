/* r[instr.throw.untrapped]: THROW PROPAGATE of a condition RAISE raised with a string description. */
do
  call r
catch user stop
  say 'caught' condition('d')
  condition('o')~description = 'changed'
  throw propagate
end
exit
::routine r
  raise user stop description 'bad port'
