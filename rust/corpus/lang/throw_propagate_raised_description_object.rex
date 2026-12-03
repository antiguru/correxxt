/* r[instr.throw.untrapped]: THROW PROPAGATE of a condition raised, not thrown, whose description is an object with the null string as its string value (the RAISE converts it), and the report is 4.1. */
do
  call r
catch nomethod
  throw propagate
end
exit
::routine r
  raise nomethod description (.array~new)
