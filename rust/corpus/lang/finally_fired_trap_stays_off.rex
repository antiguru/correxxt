/* f35: r[instr.finally.replace]. */
signal on syntax
do
 x = 1/0
finally
 y = "a" + 1
end
exit
syntax: say "trap" condition("O")~code sigl
