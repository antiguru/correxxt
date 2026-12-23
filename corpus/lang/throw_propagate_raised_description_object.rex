/* r[instr.throw.untrapped]: THROW PROPAGATE of a condition raised, not thrown, whose description is an Array of one item, which is not a String: the RAISE converts it to its string value 1, and the report is 4.901. */
do
  call r
catch nomethod
  throw propagate
end
exit
::routine r
  raise nomethod description (.array~of(1))
