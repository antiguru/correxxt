/* r[instr.throw.untrapped]: a description THROW PROPAGATE gives is converted to its string value at the clause, so an Array of one item, which is not a String, leaves the description 1, and the report is 4.901. */
do
  throw user x description 'first'
catch user x
  throw propagate description (.array~of(1))
end
