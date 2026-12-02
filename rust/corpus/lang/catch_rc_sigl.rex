/* c24: r[instr.catch.information]. */
rc = "old"
do
 nop
 x = 1/0
catch syntax
 say rc sigl condition("C") condition("I") condition("S")
end
say condition("C") condition("I")
