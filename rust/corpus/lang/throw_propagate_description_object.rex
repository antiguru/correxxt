/* r[instr.throw.untrapped]: a description THROW PROPAGATE gives that is not a string. */
do
  throw user x description 'first'
catch user x
  throw propagate description (.object~new)
end
