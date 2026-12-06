/* r[instr.catch.conditions]: CATCH ANY takes a LOSTDIGITS condition. */
numeric digits 5
do
  x = 1234567 + 1
  say "no lostdigits" x
catch any
  say "any" condition('C')
end
