/* c03: r[instr.catch.trapped]. */
numeric digits 5
do
 say 1234567 + 1
catch lostdigits
 say "ld" condition("D")
end
