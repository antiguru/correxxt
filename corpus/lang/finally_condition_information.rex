/* f37: r[instr.finally.information]. */
do
 x = 1/0
catch syntax
 say "catch" condition("C")
finally
 say "fin" condition("C") rc
end
