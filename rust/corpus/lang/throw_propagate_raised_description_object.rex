/* r[instr.throw.untrapped]: THROW PROPAGATE of a condition raised, not thrown, with a description that is not a string. */
do
  call r
catch nomethod
  throw propagate
end
exit
::routine r
  raise nomethod description (.array~of(1))
