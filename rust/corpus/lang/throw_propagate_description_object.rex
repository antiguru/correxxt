/* r[instr.throw.untrapped]: a description THROW PROPAGATE gives is converted at the clause, so an object whose string value is the null string leaves no description, and the report is 4.1. */
do
  throw user x description 'first'
catch user x
  throw propagate description (.array~new)
end
