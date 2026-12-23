/* f07: r[instr.finally.information]. */
signal on syntax
do
 x = 1/0
finally
 say "fin" rc condition("C")
end
syntax: say "trap" rc sigl condition("C")
